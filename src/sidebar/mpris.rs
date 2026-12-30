use iced::futures::future::join_all;
use std::{collections::HashMap, sync::OnceLock, time::Duration};
use tokio::{sync::Mutex, time::timeout};
use zbus::{
    Connection,
    fdo::{DBusProxy, PropertiesProxy},
    names::{BusName, InterfaceName, WellKnownName},
    zvariant::{OwnedValue, Value},
};

const MPRIS_PREFIX: &str = "org.mpris.MediaPlayer2.";
const MPRIS_PATH: &str = "/org/mpris/MediaPlayer2";
const MPRIS_ROOT_IFACE: &str = "org.mpris.MediaPlayer2";
const MPRIS_PLAYER_IFACE: &str = "org.mpris.MediaPlayer2.Player";
const MPRIS_TIMEOUT: Duration = Duration::from_millis(1500);
pub const MAX_PLAYERS: usize = 8;
pub const MAX_META_CHARS: usize = 128;

static MPRIS_CONN: OnceLock<Mutex<Option<Connection>>> = OnceLock::new();

async fn session_connection() -> Result<Connection, String> {
    let lock = MPRIS_CONN.get_or_init(|| Mutex::new(None));
    let mut slot = lock.lock().await;
    if let Some(conn) = slot.as_ref() {
        return Ok(conn.clone());
    }
    let conn = timeout(MPRIS_TIMEOUT, Connection::session())
        .await
        .map_err(|_| "mpris connect timed out")?
        .map_err(|_| "mpris session bus unavailable")?;
    *slot = Some(conn.clone());
    Ok(conn)
}

async fn reset_session_connection() {
    if let Some(lock) = MPRIS_CONN.get() {
        let mut slot = lock.lock().await;
        *slot = None;
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackStatus {
    Playing,
    Paused,
    #[default]
    Stopped,
}

impl PlaybackStatus {
    pub fn parse(raw: &str) -> Self {
        match raw.trim() {
            "Playing" => Self::Playing,
            "Paused" => Self::Paused,
            _ => Self::Stopped,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Playing => "Playing",
            Self::Paused => "Paused",
            Self::Stopped => "Stopped",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaAction {
    Previous,
    PlayPause,
    Next,
}

impl MediaAction {
    fn dbus_method(self) -> &'static str {
        match self {
            Self::Previous => "Previous",
            Self::PlayPause => "PlayPause",
            Self::Next => "Next",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaPlayer {
    pub bus_name: String,
    pub identity: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub status: PlaybackStatus,
    pub position_us: i64,
    pub length_us: i64,
}

impl MediaPlayer {
    pub fn progress(&self) -> f32 {
        if self.length_us <= 0 {
            return 0.0;
        }
        let clamped = self.position_us.clamp(0, self.length_us);
        (clamped as f64 / self.length_us as f64) as f32
    }

    pub fn summary_line(&self) -> String {
        let title = if self.title.is_empty() {
            "Unknown track"
        } else {
            self.title.as_str()
        };
        if self.artist.is_empty() {
            title.to_string()
        } else {
            format!("{title} · {}", self.artist)
        }
    }
}

pub fn is_mpris_bus_name(name: &str) -> bool {
    name.starts_with(MPRIS_PREFIX)
        && name.len() > MPRIS_PREFIX.len()
        && name.len() <= 200
        && WellKnownName::try_from(name).is_ok()
}

pub fn format_duration(us: i64) -> String {
    let total_secs = if us <= 0 {
        0u64
    } else {
        (us / 1_000_000) as u64
    };
    let hours = total_secs / 3600;
    let mins = (total_secs % 3600) / 60;
    let secs = total_secs % 60;
    if hours > 0 {
        format!("{hours}:{mins:02}:{secs:02}")
    } else {
        format!("{mins}:{secs:02}")
    }
}

fn is_bidi_or_control(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
        )
}

pub fn sanitize_display_text(raw: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut count = 0usize;
    for ch in raw.trim_start().chars() {
        if count >= max_chars {
            break;
        }
        let mapped = match ch {
            '\r' | '\n' | '\t' => ' ',
            c if is_bidi_or_control(c) => continue,
            c => c,
        };
        out.push(mapped);
        count += 1;
    }
    out.trim_end().to_string()
}

fn clamp_meta(raw: &str) -> String {
    sanitize_display_text(raw, MAX_META_CHARS)
}

fn value_as_str<'a>(value: &'a Value<'_>) -> Option<&'a str> {
    match value {
        Value::Str(s) => Some(s.as_str()),
        _ => None,
    }
}

pub fn parse_mpris_metadata(
    metadata: &HashMap<String, OwnedValue>,
) -> (String, String, String, i64) {
    let title = metadata
        .get("xesam:title")
        .and_then(|v| value_as_str(v))
        .map(clamp_meta)
        .unwrap_or_default();
    let artist = metadata
        .get("xesam:artist")
        .and_then(extract_artist)
        .unwrap_or_default();
    let album = metadata
        .get("xesam:album")
        .and_then(|v| value_as_str(v))
        .map(clamp_meta)
        .unwrap_or_default();
    let length_us = metadata
        .get("mpris:length")
        .and_then(extract_i64)
        .filter(|&v| v > 0)
        .unwrap_or(0);
    (title, artist, album, length_us)
}

fn extract_artist(value: &OwnedValue) -> Option<String> {
    let raw: &Value<'_> = value;
    if let Some(s) = value_as_str(raw) {
        let cleaned = clamp_meta(s);
        return (!cleaned.is_empty()).then_some(cleaned);
    }
    if let Value::Array(arr) = raw {
        let mut out = String::new();
        let mut added = 0usize;
        for item in arr.inner() {
            if added >= 4 || out.chars().count() >= MAX_META_CHARS {
                break;
            }
            let Some(s) = value_as_str(item) else {
                continue;
            };
            let cleaned = clamp_meta(s);
            if cleaned.is_empty() {
                continue;
            }
            if !out.is_empty() {
                out.push_str(", ");
            }
            out.push_str(&cleaned);
            added += 1;
        }
        let final_str = clamp_meta(&out);
        if !final_str.is_empty() {
            return Some(final_str);
        }
    }
    None
}

fn extract_i64(value: &OwnedValue) -> Option<i64> {
    if let Ok(v) = i64::try_from(value) {
        return Some(v);
    }
    if let Ok(v) = u64::try_from(value) {
        return i64::try_from(v).ok();
    }
    if let Ok(v) = i32::try_from(value) {
        return Some(i64::from(v));
    }
    if let Ok(v) = u32::try_from(value) {
        return Some(i64::from(v));
    }
    None
}

pub async fn discover_players() -> Vec<MediaPlayer> {
    let Ok(conn) = session_connection().await else {
        return Vec::new();
    };
    let Ok(Ok(dbus)) = timeout(MPRIS_TIMEOUT, DBusProxy::new(&conn)).await else {
        reset_session_connection().await;
        return Vec::new();
    };
    let Ok(Ok(names)) = timeout(MPRIS_TIMEOUT, dbus.list_names()).await else {
        reset_session_connection().await;
        return Vec::new();
    };
    let mpris_names: Vec<String> = names
        .into_iter()
        .map(|n| n.to_string())
        .filter(|n| is_mpris_bus_name(n))
        .take(MAX_PLAYERS)
        .collect();

    let futures = mpris_names.into_iter().map(|bus_name| {
        let c = conn.clone();
        async move {
            timeout(MPRIS_TIMEOUT, inspect_player(&c, &bus_name))
                .await
                .ok()
                .flatten()
        }
    });
    let mut players: Vec<MediaPlayer> = join_all(futures).await.into_iter().flatten().collect();
    players.sort_by_key(|p| match p.status {
        PlaybackStatus::Playing => 0,
        PlaybackStatus::Paused => 1,
        PlaybackStatus::Stopped => 2,
    });
    players
}

async fn inspect_player(conn: &Connection, bus_name: &str) -> Option<MediaPlayer> {
    let dest = BusName::try_from(bus_name.to_string()).ok()?;
    let props = PropertiesProxy::builder(conn)
        .destination(dest)
        .ok()?
        .path(MPRIS_PATH)
        .ok()?
        .build()
        .await
        .ok()?;
    let root_iface = InterfaceName::from_static_str(MPRIS_ROOT_IFACE).ok()?;
    let player_iface = InterfaceName::from_static_str(MPRIS_PLAYER_IFACE).ok()?;

    let fallback_name = bus_name
        .strip_prefix(MPRIS_PREFIX)
        .unwrap_or(bus_name)
        .split('.')
        .next()
        .unwrap_or("Player");
    let identity = props
        .get(root_iface, "Identity")
        .await
        .ok()
        .and_then(|v| value_as_str(&v).map(clamp_meta))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| clamp_meta(fallback_name));

    let status = props
        .get(player_iface.clone(), "PlaybackStatus")
        .await
        .ok()
        .and_then(|v| value_as_str(&v).map(PlaybackStatus::parse))
        .unwrap_or_default();

    let metadata: HashMap<String, OwnedValue> = props
        .get(player_iface.clone(), "Metadata")
        .await
        .ok()
        .and_then(|v| HashMap::<String, OwnedValue>::try_from(v).ok())
        .unwrap_or_default();
    let (title, artist, album, length_us) = parse_mpris_metadata(&metadata);

    let position_us = props
        .get(player_iface, "Position")
        .await
        .ok()
        .and_then(|v| extract_i64(&v))
        .filter(|&v| v >= 0)
        .unwrap_or(0);

    Some(MediaPlayer {
        bus_name: bus_name.to_string(),
        identity,
        title,
        artist,
        album,
        status,
        position_us,
        length_us,
    })
}

pub async fn send_action(bus_name: String, action: MediaAction) -> Result<(), String> {
    if !is_mpris_bus_name(&bus_name) {
        return Err("invalid mpris bus name".into());
    }
    let conn = session_connection().await?;
    let dest = BusName::try_from(bus_name).map_err(|_| "invalid mpris destination")?;
    let call = timeout(
        MPRIS_TIMEOUT,
        conn.call_method(
            Some(dest),
            MPRIS_PATH,
            Some(MPRIS_PLAYER_IFACE),
            action.dbus_method(),
            &(),
        ),
    )
    .await;
    match call {
        Ok(Ok(_)) => Ok(()),
        Ok(Err(_)) => Err("mpris action rejected by player".into()),
        Err(_) => {
            reset_session_connection().await;
            Err("mpris action timed out".into())
        }
    }
}
