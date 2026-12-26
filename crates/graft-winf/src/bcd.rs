use crate::vss_abi::snapshot_volume_root;
use graft_core::facts::VolumeFacts;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BcdEntry {
    pub title: String,
    pub fields: Vec<(String, String)>,
}

impl BcdEntry {
    pub fn value(&self, key: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.as_str())
    }

    pub fn is_windows_loader(&self) -> bool {
        self.value("osdevice")
            .is_some_and(|device| !device.starts_with("ramdisk="))
    }
}

fn is_underline(line: &str) -> bool {
    line.len() >= 3 && line.bytes().all(|byte| byte == b'-')
}

pub fn parse_enum_all(text: &str) -> Vec<BcdEntry> {
    let lines: Vec<&str> = text
        .split('\n')
        .map(|line| line.trim_end_matches('\r'))
        .collect();
    let mut entries: Vec<BcdEntry> = Vec::new();
    let mut index = 0;
    while index < lines.len() {
        let is_header = !lines[index].trim().is_empty()
            && !lines[index].starts_with(char::is_whitespace)
            && lines.get(index + 1).is_some_and(|next| is_underline(next));
        if !is_header {
            index += 1;
            continue;
        }
        let mut entry = BcdEntry {
            title: lines[index].trim().to_string(),
            fields: Vec::new(),
        };
        index += 2;
        while index < lines.len() && !lines[index].trim().is_empty() {
            let line = lines[index];
            if line.starts_with(char::is_whitespace) {
                if let Some((_, value)) = entry.fields.last_mut() {
                    value.push(' ');
                    value.push_str(line.trim());
                }
            } else {
                let (key, value) = match line.split_once(char::is_whitespace) {
                    Some((key, value)) => (key, value.trim()),
                    None => (line, ""),
                };
                entry.fields.push((key.to_string(), value.to_string()));
            }
            index += 1;
        }
        entries.push(entry);
    }
    entries
}

pub fn windows_loaders(entries: &[BcdEntry]) -> Vec<&BcdEntry> {
    entries
        .iter()
        .filter(|entry| entry.is_windows_loader())
        .collect()
}

pub fn device_drive_letter(value: &str) -> Option<char> {
    let letter = value.trim().strip_prefix("partition=")?;
    let bytes = letter.as_bytes();
    if bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        Some((bytes[0] as char).to_ascii_uppercase())
    } else {
        None
    }
}

pub fn bcdboot_arguments(windows_root: &str, esp_root: &str) -> Option<Vec<String>> {
    let windows = snapshot_volume_root(windows_root)?;
    let esp = snapshot_volume_root(esp_root)?;
    Some(vec![
        format!("{windows}Windows"),
        "/s".to_string(),
        esp[..2].to_string(),
        "/f".to_string(),
        "UEFI".to_string(),
    ])
}

pub fn bcdedit_arguments(store: &str) -> Vec<String> {
    vec![
        "/store".to_string(),
        store.to_string(),
        "/enum".to_string(),
        "all".to_string(),
        "/v".to_string(),
    ]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FallbackAction {
    ManagerMissing,
    ManagerEmpty,
    Copy,
    Equal,
    Differs,
}

pub fn fallback_action(manager: Option<&[u8]>, fallback: Option<&[u8]>) -> FallbackAction {
    match (manager, fallback) {
        (None, _) => FallbackAction::ManagerMissing,
        (Some([]), _) => FallbackAction::ManagerEmpty,
        (Some(_), None) => FallbackAction::Copy,
        (Some(manager), Some(fallback)) if manager == fallback => FallbackAction::Equal,
        (Some(_), Some(_)) => FallbackAction::Differs,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocateError {
    NotMounted(char),
    Spanned(char),
}

impl std::fmt::Display for LocateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LocateError::NotMounted(letter) => write!(f, "no volume is mounted at {letter}:"),
            LocateError::Spanned(letter) => {
                write!(f, "the volume at {letter}: spans more than one extent")
            }
        }
    }
}

pub fn locate_letter(
    letter: char,
    volumes: &[(u32, VolumeFacts)],
) -> Result<(u32, u64), LocateError> {
    let wanted = format!("{letter}:\\");
    let mut found = volumes.iter().filter(|(_, volume)| {
        volume
            .mount_point
            .as_deref()
            .is_some_and(|mount| mount.eq_ignore_ascii_case(&wanted))
    });
    let Some((disk, volume)) = found.next() else {
        return Err(LocateError::NotMounted(letter));
    };
    if found.next().is_some() {
        return Err(LocateError::Spanned(letter));
    }
    Ok((*disk, volume.offset_bytes))
}
