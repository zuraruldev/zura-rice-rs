use iced::{
    futures::{SinkExt, Stream},
    stream,
};
use std::{collections::HashMap, time::Duration};
use system_tray::{
    client::Client,
    menu::{MenuItem, MenuType, ToggleState, ToggleType},
};
use tokio::time::{sleep, timeout};
use zbus::{
    Connection, Proxy,
    zvariant::{OwnedObjectPath, OwnedValue, Value},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
type Layout = (u32, (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>));
const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const MENU: &str = "com.canonical.dbusmenu";
const ITEM: &str = "org.kde.StatusNotifierItem";
const DEADLINE: Duration = Duration::from_secs(2);
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: i32,
    pub label: String,
    pub enabled: bool,
    pub separator: bool,
    pub checked: bool,
    pub submenu: bool,
    pub children: Vec<Entry>,
}
impl From<MenuItem> for Entry {
    fn from(m: MenuItem) -> Self {
        Self {
            id: m.id,
            label: m.label.unwrap_or_default().chars().take(96).collect(),
            enabled: m.enabled,
            separator: m.menu_type == MenuType::Separator,
            checked: m.toggle_type != ToggleType::CannotBeToggled
                && m.toggle_state == ToggleState::On,
            submenu: m.children_display.as_deref() == Some("submenu") || !m.submenu.is_empty(),
            children: entries(m.submenu),
        }
    }
}
fn entries(items: Vec<MenuItem>) -> Vec<Entry> {
    items
        .into_iter()
        .filter(|m| m.visible)
        .take(128)
        .map(Into::into)
        .collect()
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub registration: String,
    pub owner: String,
    pub path: String,
    pub menu: Option<String>,
    pub revision: u32,
    pub entries: Vec<Entry>,
}
#[derive(Debug, Clone)]
pub struct Item {
    pub target: Target,
    pub name: String,
    pub icon: Option<iced::widget::image::Handle>,
    pub only_menu: bool,
}
#[derive(Debug, Clone)]
pub enum Action {
    Primary,
    Show(i32),
    Click(i32),
}
pub fn icon(width: i32, height: i32, data: Vec<u8>) -> Option<iced::widget::image::Handle> {
    if !(1..=512).contains(&width)
        || !(1..=512).contains(&height)
        || data.len() != (width * height * 4) as usize
    {
        return None;
    }
    let rgba: Vec<_> = data
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|px| [px[1], px[2], px[3], px[0]])
        .collect();
    Some(iced::widget::image::Handle::from_rgba(
        width as u32,
        height as u32,
        rgba,
    ))
}
async fn registered(bus: &Connection) -> Result<Vec<String>> {
    let watcher = Proxy::new(bus, WATCHER, "/StatusNotifierWatcher", WATCHER).await?;
    Ok(watcher
        .get_property("RegisteredStatusNotifierItems")
        .await?)
}
fn check_tree(value: &Value<'_>, depth: usize, left: &mut usize) -> Result<()> {
    if depth > 8 || *left == 0 {
        return Err("tray menu too large".into());
    }
    *left -= 1;
    let row = value.downcast_ref::<&zbus::zvariant::Structure>()?;
    if let Some(Value::Array(children)) = row.fields().get(2) {
        for child in children.iter() {
            check_tree(child, depth + 1, left)?;
        }
    }
    Ok(())
}
async fn layout(proxy: &Proxy<'_>) -> Result<(u32, Vec<Entry>)> {
    let (rev, (_, _, raw)): Layout = proxy
        .call("GetLayout", &(0i32, 8i32, Vec::<String>::new()))
        .await?;
    let mut budget = 512;
    for node in &raw {
        check_tree(node, 1, &mut budget)?;
    }
    let items = raw
        .iter()
        .take(128)
        .map(MenuItem::try_from)
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok((rev, entries(items)))
}
async fn read_item(bus: &Connection, address: &str) -> Result<Item> {
    let (name, path) = address
        .split_once('/')
        .unwrap_or((address, "StatusNotifierItem"));
    let path = format!("/{path}");
    let dbus = zbus::fdo::DBusProxy::new(bus).await?;
    let owner = dbus.get_name_owner(name.try_into()?).await?.to_string();
    let item = Proxy::new(bus, owner.as_str(), path.as_str(), ITEM).await?;
    let title: String = item.get_property("Id").await?;
    let images: Vec<(i32, i32, Vec<u8>)> =
        item.get_property("IconPixmap").await.unwrap_or_default();
    let icon = images
        .into_iter()
        .find_map(|(w, h, bytes)| icon(w, h, bytes));
    let menu = item
        .get_property::<OwnedObjectPath>("Menu")
        .await
        .ok()
        .map(|p| p.to_string())
        .filter(|p| p != "/NO_DBUSMENU");
    let only_menu = item.get_property("ItemIsMenu").await.unwrap_or(false);
    let (revision, entries) = if let Some(m) = menu.as_ref() {
        let proxy = Proxy::new(bus, owner.as_str(), m.as_str(), MENU).await?;
        layout(&proxy).await.unwrap_or_else(|err| {
            eprintln!("tray menu: {err}");
            (0, vec![])
        })
    } else {
        (0, vec![])
    };
    drop(item);
    Ok(Item {
        target: Target {
            registration: address.into(),
            owner,
            path,
            menu,
            revision,
            entries,
        },
        name: title,
        icon,
        only_menu,
    })
}
async fn snapshot(bus: &Connection) -> Result<Vec<Item>> {
    let mut items = Vec::new();
    for addr in timeout(DEADLINE, registered(bus))
        .await??
        .into_iter()
        .take(32)
    {
        match timeout(DEADLINE, read_item(bus, &addr)).await {
            Ok(Ok(i)) => items.push(i),
            Ok(Err(e)) => eprintln!("tray item: {e}"),
            Err(_) => eprintln!("tray item timeout"),
        }
    }
    items.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(items)
}
pub fn events() -> impl Stream<Item = Vec<Item>> {
    stream::channel(4, |mut out| async move {
        let mut delay = 1;
        loop {
            match listen(&mut out, &mut delay).await {
                Ok(()) => break,
                Err(err) => eprintln!("tray unavailable: {err}"),
            }
            if out.send(Vec::new()).await.is_err() {
                break;
            }
            sleep(Duration::from_secs(delay)).await;
            delay = (delay * 2).min(30);
        }
    })
}
async fn listen(
    out: &mut iced::futures::channel::mpsc::Sender<Vec<Item>>,
    retry: &mut u64,
) -> Result<()> {
    let client = Client::new().await?;
    let bus = Connection::session().await?;
    let mut events = client.subscribe();
    loop {
        let items = snapshot(&bus).await?;
        *retry = 1;
        if out.send(items).await.is_err() {
            return Ok(());
        }
        match events.recv().await {
            Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
            Err(err) => return Err(err.into()),
        }
    }
}
pub type Refresh = Option<Box<(Target, Target)>>;
async fn dispatch(target: Target, action: Action) -> Result<Refresh> {
    let bus = Connection::session().await?;
    let name = target
        .registration
        .split('/')
        .next()
        .ok_or("missing registration")?;
    let dbus = zbus::fdo::DBusProxy::new(&bus).await?;
    if !registered(&bus).await?.contains(&target.registration)
        || dbus.get_name_owner(name.try_into()?).await?.as_str() != target.owner
    {
        return Err("tray item removed".into());
    }
    if matches!(action, Action::Primary) {
        let item = Proxy::new(&bus, target.owner.as_str(), target.path.as_str(), ITEM).await?;
        item.call::<_, _, ()>("Activate", &(0i32, 0i32)).await?;
        return Ok(None);
    }
    let menu = target.menu.as_deref().ok_or("no menu")?;
    let proxy = Proxy::new(&bus, target.owner.as_str(), menu, MENU).await?;
    match action {
        Action::Show(id) => {
            if proxy.call::<_, _, bool>("AboutToShow", &(id,)).await? {
                let refreshed = read_item(&bus, &target.registration).await?.target;
                drop(proxy);
                if refreshed.owner == target.owner && refreshed.menu == target.menu {
                    return Ok(Some(Box::new((target, refreshed))));
                }
            }
        }
        Action::Click(id) => {
            let (rev, entries) = layout(&proxy).await?;
            if rev != target.revision || entries != target.entries || !selectable(&entries, id) {
                return Err("stale menu selection".into());
            }
            let timestamp = chrono::Utc::now().timestamp_millis() as u32;
            proxy
                .call::<_, _, ()>("Event", &(id, "clicked", Value::I32(0), timestamp))
                .await?;
        }
        Action::Primary => return Err("unexpected menu action".into()),
    }
    Ok(None)
}
pub fn selectable(entries: &[Entry], id: i32) -> bool {
    entries.iter().any(|e| {
        e.enabled
            && !e.separator
            && ((e.id == id && !e.submenu && e.children.is_empty()) || selectable(&e.children, id))
    })
}
pub async fn activate(target: Target, action: Action) -> std::result::Result<Refresh, String> {
    timeout(DEADLINE, dispatch(target, action))
        .await
        .map_err(|_| "tray request timed out".to_string())?
        .map_err(|e| e.to_string())
}
