use crate::notifications::model::{
    CloseReason, IncomingNotification, MAX_ACTIONS, MAX_APP_CHARS, MAX_BODY_CHARS,
    MAX_RAW_IMAGE_BYTES, MAX_SUMMARY_CHARS, Urgency, decode_hint_image, truncate_bounded,
    validate_image_layout,
};
use iced::{
    futures::{SinkExt, Stream, StreamExt},
    stream,
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    sync::{Semaphore, oneshot},
    time::timeout,
};
use zbus::{
    Connection,
    fdo::{DBusProxy, RequestNameFlags, RequestNameReply},
    interface,
    message::Header,
    object_server::SignalEmitter,
    zvariant::{OwnedValue, Structure, Value},
};

const BUS_NAME: &str = "org.freedesktop.Notifications";
const OBJECT_PATH: &str = "/org/freedesktop/Notifications";
const REPLY_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_IN_FLIGHT_CALLS: usize = 8;

#[derive(Clone)]
pub struct IdReply(Arc<Mutex<Option<oneshot::Sender<u32>>>>);

impl std::fmt::Debug for IdReply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("IdReply")
    }
}

impl IdReply {
    pub fn send(&self, id: u32) {
        if let Ok(mut slot) = self.0.lock()
            && let Some(tx) = slot.take()
        {
            let _ = tx.send(id);
        }
    }
}

#[derive(Clone)]
pub struct SignalHandle {
    conn: Connection,
}

impl std::fmt::Debug for SignalHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SignalHandle")
    }
}

impl SignalHandle {
    pub async fn emit_closed(&self, id: u32, reason: CloseReason) {
        let res = timeout(REPLY_TIMEOUT, async {
            let iface = self
                .conn
                .object_server()
                .interface::<_, NotificationsService>(OBJECT_PATH)
                .await?;
            NotificationsService::notification_closed(iface.signal_emitter(), id, reason as u32)
                .await
        })
        .await;
        if let Ok(Err(err)) = res {
            eprintln!("notifications closed signal: {err}");
        }
    }

    pub async fn emit_action_and_closed(&self, id: u32, action_key: String, reason: CloseReason) {
        let res = timeout(REPLY_TIMEOUT, async {
            let iface = self
                .conn
                .object_server()
                .interface::<_, NotificationsService>(OBJECT_PATH)
                .await?;
            NotificationsService::action_invoked(iface.signal_emitter(), id, &action_key).await?;
            NotificationsService::notification_closed(iface.signal_emitter(), id, reason as u32)
                .await
        })
        .await;
        if let Ok(Err(err)) = res {
            eprintln!("notifications action signal: {err}");
        }
    }
}

#[derive(Debug, Clone)]
pub enum NotificationEvent {
    Ready(SignalHandle),
    Incoming {
        notification: IncomingNotification,
        reply: IdReply,
    },
    CloseRequested {
        id: u32,
        sender: Option<String>,
    },
    Unavailable(String),
}

struct NotificationsService {
    tx: iced::futures::channel::mpsc::Sender<NotificationEvent>,
    permits: Arc<Semaphore>,
}

#[interface(name = "org.freedesktop.Notifications")]
impl NotificationsService {
    fn get_capabilities(&self) -> Vec<String> {
        vec![
            "body".into(),
            "actions".into(),
            "icon-static".into(),
            "persistence".into(),
        ]
    }

    fn get_server_information(&self) -> (String, String, String, String) {
        (
            "zura-rice-rs".into(),
            "zura-rice-rs".into(),
            env!("CARGO_PKG_VERSION").into(),
            "1.2".into(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    async fn notify(
        &self,
        #[zbus(header)] header: Header<'_>,
        app_name: String,
        replaces_id: u32,
        _app_icon: String,
        summary: String,
        body: String,
        actions: Vec<String>,
        hints: HashMap<String, OwnedValue>,
        expire_timeout: i32,
    ) -> u32 {
        let Ok(_permit) = self.permits.clone().try_acquire_owned() else {
            return 0;
        };
        let urgency = hints
            .get("urgency")
            .and_then(|v| u8::try_from(v).ok())
            .map(Urgency::from_byte)
            .unwrap_or_default();
        let icon = hints
            .get("image-data")
            .and_then(parse_image_hint)
            .or_else(|| hints.get("icon_data").and_then(parse_image_hint));
        let pairs: Vec<(String, String)> = actions
            .as_chunks::<2>()
            .0
            .iter()
            .take(MAX_ACTIONS)
            .map(|pair| {
                (
                    truncate_bounded(&pair[0], 64),
                    truncate_bounded(&pair[1], 48),
                )
            })
            .collect();
        let incoming = IncomingNotification {
            sender: header.sender().map(|s| s.to_string()),
            app_name: truncate_bounded(&app_name, MAX_APP_CHARS),
            replaces_id,
            summary: truncate_bounded(&summary, MAX_SUMMARY_CHARS),
            body: truncate_bounded(&body, MAX_BODY_CHARS),
            actions: pairs,
            urgency,
            expire_timeout_ms: expire_timeout,
            icon,
        };
        let (reply_tx, reply_rx) = oneshot::channel();
        let mut sender = self.tx.clone();
        let sent = timeout(
            REPLY_TIMEOUT,
            sender.send(NotificationEvent::Incoming {
                notification: incoming,
                reply: IdReply(Arc::new(Mutex::new(Some(reply_tx)))),
            }),
        )
        .await;
        if !matches!(sent, Ok(Ok(()))) {
            return 0;
        }
        timeout(REPLY_TIMEOUT, reply_rx)
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or(0)
    }

    async fn close_notification(&self, #[zbus(header)] header: Header<'_>, id: u32) {
        if id == 0 {
            return;
        }
        let Ok(_permit) = self.permits.clone().try_acquire_owned() else {
            return;
        };
        let mut sender = self.tx.clone();
        let _ = timeout(
            REPLY_TIMEOUT,
            sender.send(NotificationEvent::CloseRequested {
                id,
                sender: header.sender().map(|s| s.to_string()),
            }),
        )
        .await;
    }

    #[zbus(signal)]
    async fn notification_closed(
        signal_emitter: &SignalEmitter<'_>,
        id: u32,
        reason: u32,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn action_invoked(
        signal_emitter: &SignalEmitter<'_>,
        id: u32,
        action_key: &str,
    ) -> zbus::Result<()>;
}

pub fn parse_image_hint(value: &OwnedValue) -> Option<iced::widget::image::Handle> {
    let raw: &Value<'_> = value;
    let structure = raw.downcast_ref::<&Structure<'_>>().ok()?;
    let fields = structure.fields();
    if fields.len() != 7 {
        return None;
    }
    let width = i32::try_from(&fields[0]).ok()?;
    let height = i32::try_from(&fields[1]).ok()?;
    let rowstride = i32::try_from(&fields[2]).ok()?;
    let has_alpha = bool::try_from(&fields[3]).ok()?;
    let bits_per_sample = i32::try_from(&fields[4]).ok()?;
    let channels = i32::try_from(&fields[5]).ok()?;
    let (_, _, _, _, required) = validate_image_layout(
        width,
        height,
        rowstride,
        has_alpha,
        bits_per_sample,
        channels,
    )?;
    let Value::Array(arr) = &fields[6] else {
        return None;
    };
    if arr.len() < required || arr.len() > MAX_RAW_IMAGE_BYTES {
        return None;
    }
    let bytes: Vec<u8> = arr
        .inner()
        .iter()
        .take(required)
        .map(|v| u8::try_from(v).ok())
        .collect::<Option<Vec<u8>>>()?;
    decode_hint_image(
        width,
        height,
        rowstride,
        has_alpha,
        bits_per_sample,
        channels,
        &bytes,
    )
}

pub fn serve() -> impl Stream<Item = NotificationEvent> {
    stream::channel(16, async |mut out| {
        let conn = match Connection::session().await {
            Ok(conn) => conn,
            Err(err) => {
                let _ = out
                    .send(NotificationEvent::Unavailable(format!(
                        "session bus: {err}"
                    )))
                    .await;
                return;
            }
        };
        let service = NotificationsService {
            tx: out.clone(),
            permits: Arc::new(Semaphore::new(MAX_IN_FLIGHT_CALLS)),
        };
        if let Err(err) = conn.object_server().at(OBJECT_PATH, service).await {
            let _ = out
                .send(NotificationEvent::Unavailable(format!(
                    "object server: {err}"
                )))
                .await;
            return;
        }
        let flags = RequestNameFlags::DoNotQueue;
        match conn.request_name_with_flags(BUS_NAME, flags.into()).await {
            Ok(RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner) => {
                let _ = out
                    .send(NotificationEvent::Ready(SignalHandle {
                        conn: conn.clone(),
                    }))
                    .await;
                if let Ok(proxy) = DBusProxy::new(&conn).await
                    && let Ok(mut lost) = proxy.receive_name_lost().await
                {
                    while let Some(sig) = lost.next().await {
                        if let Ok(args) = sig.args()
                            && args.name() == BUS_NAME
                        {
                            break;
                        }
                    }
                }
                let _ = out
                    .send(NotificationEvent::Unavailable(
                        "notification bus disconnected or name lost".into(),
                    ))
                    .await;
                drop(conn);
            }
            Ok(reply) => {
                let _ = out
                    .send(NotificationEvent::Unavailable(format!(
                        "name claim rejected: {reply:?}"
                    )))
                    .await;
            }
            Err(err) => {
                let _ = out
                    .send(NotificationEvent::Unavailable(format!("name claim: {err}")))
                    .await;
            }
        }
    })
}
