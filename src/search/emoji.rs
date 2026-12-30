use crate::actions::copy_to_clipboard;
use crate::search::model::EmojiEntry;
use std::{fs, io::Read, os::unix::fs::OpenOptionsExt, path::Path};

const MAX_EMOJI_FILE_BYTES: u64 = 512 * 1024;
const MAX_EMOJI_ENTRIES: usize = 4096;
const MAX_GLYPH_BYTES: usize = 64;
const DATA_MARKER: &str = "### DATA ###";

const BUILTIN_DATA: &[(&str, &str)] = &[
    ("😀", "grinning face smile happy joy"),
    ("😃", "grinning face big eyes happy laugh"),
    ("😄", "grinning face smiling eyes joy"),
    ("😁", "beaming face smiling eyes grin"),
    ("😆", "grinning squinting face lol haha"),
    ("😅", "grinning face sweat relief nervous"),
    ("🤣", "rolling on the floor laughing rofl"),
    ("😂", "face tears of joy cry laugh"),
    ("🙂", "slightly smiling face smile"),
    ("🙃", "upside down face silly"),
    ("😉", "winking face wink"),
    ("😊", "smiling face blushing warm"),
    ("😇", "smiling face halo angel"),
    ("🥰", "smiling face hearts love adore"),
    ("😍", "heart eyes love crush"),
    ("🤩", "star struck excited wow"),
    ("😘", "blowing kiss love"),
    ("😋", "face savoring food yummy delicious"),
    ("😛", "face tongue playful"),
    ("😜", "winking face tongue silly"),
    ("🤪", "zany face goofy crazy"),
    ("🤗", "hugging face hug warm"),
    ("🤭", "hand over mouth oops giggle"),
    ("🤫", "shushing face quiet secret"),
    ("🤔", "thinking face hmm wonder"),
    ("🤐", "zipper mouth secret quiet"),
    ("🤨", "raised eyebrow skeptical"),
    ("😐", "neutral face meh"),
    ("😑", "expressionless deadpan"),
    ("😶", "face without mouth silent"),
    ("😏", "smirking face smug"),
    ("😒", "unamused face annoyed"),
    ("🙄", "rolling eyes whatever"),
    ("😬", "grimacing face awkward"),
    ("😌", "relieved face calm"),
    ("😔", "pensive face sad"),
    ("😴", "sleeping face tired zzz"),
    ("😷", "face medical mask sick"),
    ("🤒", "face thermometer fever sick"),
    ("🤢", "nauseated face sick"),
    ("🥵", "hot face heat"),
    ("🥶", "cold face freezing"),
    ("🤯", "exploding head mind blown"),
    ("🥳", "partying face celebrate"),
    ("😎", "smiling face sunglasses cool"),
    ("🤓", "nerd face glasses geek"),
    ("😕", "confused face unsure"),
    ("😟", "worried face anxious"),
    ("😮", "open mouth surprised"),
    ("😲", "astonished face shocked"),
    ("😳", "flushed face embarrassed"),
    ("🥺", "pleading face puppy eyes"),
    ("😢", "crying face sad tear"),
    ("😭", "loudly crying face sob"),
    ("😱", "screaming fear omg"),
    ("😤", "steam from nose frustrated"),
    ("😡", "pouting face angry mad"),
    ("🤬", "cursing face angry swear"),
    ("💀", "skull dead rip"),
    ("👻", "ghost spooky boo"),
    ("🤖", "robot bot ai"),
    ("👋", "waving hand hello bye"),
    ("🤚", "raised back of hand stop"),
    ("👌", "ok hand perfect"),
    ("✌️", "victory hand peace"),
    ("🤞", "crossed fingers luck hope"),
    ("👍", "thumbs up yes good approve"),
    ("👎", "thumbs down no bad"),
    ("👏", "clapping hands bravo applause"),
    ("🙌", "raising hands hooray celebrate"),
    ("🤝", "handshake deal agree"),
    ("🙏", "folded hands please thanks pray"),
    ("💪", "flexed biceps strong muscle"),
    ("👀", "eyes look watch see"),
    ("🧠", "brain smart think"),
    ("❤️", "red heart love"),
    ("🧡", "orange heart"),
    ("💛", "yellow heart"),
    ("💚", "green heart"),
    ("💙", "blue heart"),
    ("💜", "purple heart"),
    ("🖤", "black heart dark oled"),
    ("🤍", "white heart"),
    ("💔", "broken heart sad"),
    ("✨", "sparkles magic shine"),
    ("🔥", "fire hot lit flame"),
    ("💥", "collision boom bang"),
    ("💯", "hundred points 100 perfect"),
    ("⚡", "high voltage lightning fast zap"),
    ("🌟", "glowing star"),
    ("🌙", "crescent moon night"),
    ("☀️", "sun bright day"),
    ("🌧️", "cloud rain weather"),
    ("❄️", "snowflake cold winter"),
    ("🌈", "rainbow color"),
    ("🎉", "party popper celebrate tada"),
    ("🎊", "confetti ball celebrate"),
    ("🎁", "wrapped gift present"),
    ("🎵", "musical note music song"),
    ("🎧", "headphone audio music"),
    ("🎮", "video game controller gaming"),
    ("💻", "laptop computer code dev"),
    ("🖥️", "desktop monitor screen"),
    ("⌨️", "keyboard typing"),
    ("🖱️", "computer mouse"),
    ("📱", "mobile phone"),
    ("📷", "camera photo screenshot"),
    ("🔍", "magnifying glass search find"),
    ("🔒", "locked security lock"),
    ("🔓", "unlocked open"),
    ("🔑", "key password secret"),
    ("🛠️", "hammer wrench tools fix"),
    ("⚙️", "gear settings config"),
    ("📦", "package box cargo crate"),
    ("📁", "file folder directory"),
    ("📝", "memo note write"),
    ("📌", "pushpin pin"),
    ("🔗", "link url chain"),
    ("🚀", "rocket launch fast ship"),
    ("🦀", "crab rust ferris"),
    ("🐧", "penguin linux arch"),
    ("☕", "hot beverage coffee"),
    ("🍕", "pizza food"),
    ("🍜", "ramen noodles"),
    ("✅", "check mark button done yes"),
    ("❌", "cross mark no error fail"),
    ("⚠️", "warning alert caution"),
    ("ℹ️", "information info"),
    ("❓", "question mark help"),
    ("➡️", "right arrow next"),
    ("⬅️", "left arrow back"),
    ("⬆️", "up arrow"),
    ("⬇️", "down arrow"),
];

pub fn builtin_emojis() -> Vec<EmojiEntry> {
    BUILTIN_DATA
        .iter()
        .map(|(glyph, desc)| EmojiEntry {
            glyph: glyph.trim().to_string(),
            description: (*desc).to_string(),
        })
        .collect()
}

pub fn parse_emoji_text(content: &str) -> Vec<EmojiEntry> {
    let body = content
        .split_once(DATA_MARKER)
        .map(|(_, after)| after)
        .unwrap_or(content);
    body.lines()
        .filter_map(|raw| {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                return None;
            }
            let (glyph, desc) = line.split_once(char::is_whitespace)?;
            let desc = desc.trim();
            if glyph.is_empty() || glyph.len() > MAX_GLYPH_BYTES || desc.is_empty() {
                return None;
            }
            Some(EmojiEntry {
                glyph: glyph.to_string(),
                description: desc.chars().take(128).collect(),
            })
        })
        .take(MAX_EMOJI_ENTRIES)
        .collect()
}

pub fn load_emojis(custom: Option<&Path>) -> Vec<EmojiEntry> {
    if let Some(path) = custom {
        let loaded = fs::OpenOptions::new()
            .read(true)
            .custom_flags(rustix::fs::OFlags::NONBLOCK.bits() as i32)
            .open(path)
            .and_then(|file| {
                let meta = file.metadata()?;
                if !meta.is_file() || meta.len() > MAX_EMOJI_FILE_BYTES {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        "must be a regular file up to 512 KiB",
                    ));
                }
                let mut buf = String::new();
                file.take(MAX_EMOJI_FILE_BYTES + 1)
                    .read_to_string(&mut buf)?;
                if buf.len() as u64 > MAX_EMOJI_FILE_BYTES {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        "exceeded 512 KiB",
                    ));
                }
                Ok(buf)
            });
        match loaded {
            Ok(buf) => {
                let parsed = parse_emoji_text(&buf);
                if !parsed.is_empty() {
                    return parsed;
                }
                eprintln!("emoji_file: no valid entries found; using built-in catalog");
            }
            Err(err) => {
                eprintln!("emoji_file: {err}; using built-in catalog");
            }
        }
    }
    builtin_emojis()
}

pub async fn copy_emoji(glyph: String) -> Result<(), String> {
    copy_to_clipboard(glyph.into_bytes(), Some("text/plain;charset=utf-8")).await
}
