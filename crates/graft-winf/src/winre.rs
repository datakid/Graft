use graft_core::facts::PartitionKind;
use graft_core::guid::Guid;
use graft_core::layout::{LayoutPlan, TargetPartition};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recovery {
    pub loader: Guid,
    pub disk: Guid,
    pub offset_bytes: u64,
    pub directory: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryEntries {
    pub options: Guid,
    pub loader: Guid,
    pub volume: String,
    pub directory: String,
    pub locale: Option<String>,
    pub resume: Option<String>,
}

fn element<'a>(xml: &'a str, name: &str) -> Option<(usize, &'a str)> {
    let start = xml.find(&format!("<{name} "))?;
    let end = start + xml[start..].find('>')?;
    Some((start, &xml[start..=end]))
}

fn attribute_span(tag: &str, name: &str) -> Option<(usize, usize)> {
    let key = format!(" {name}=\"");
    let start = tag.find(&key)? + key.len();
    let length = tag[start..].find('"')?;
    Some((start, start + length))
}

fn value<'a>(xml: &'a str, name: &str, attribute: &str) -> Result<&'a str, String> {
    element(xml, name)
        .and_then(|(_, tag)| attribute_span(tag, attribute).map(|(from, to)| &tag[from..to]))
        .ok_or_else(|| format!("ReAgent.xml has no {name} {attribute}"))
}

fn guid(xml: &str, name: &str, attribute: &str) -> Result<Guid, String> {
    let text = value(xml, name, attribute)?;
    Guid::parse(text).map_err(|_| format!("ReAgent.xml {name} {attribute} {text:?} is not a GUID"))
}

pub fn configured_recovery(xml: &str) -> Result<Option<Recovery>, String> {
    if value(xml, "InstallState", "state")? != "1" {
        return Ok(None);
    }
    let directory = value(xml, "WinreLocation", "path")?;
    let disk = guid(xml, "WinreLocation", "guid")?;
    if directory.is_empty() || disk == Guid::ZERO {
        return Ok(None);
    }
    if !directory.starts_with('\\') {
        return Err(format!("ReAgent.xml path {directory:?} is not from a root"));
    }
    let offset = value(xml, "WinreLocation", "offset")?;
    let offset_bytes = offset
        .parse()
        .map_err(|_| format!("ReAgent.xml offset {offset:?} is not a number"))?;
    let loader = guid(xml, "WinreBCD", "id")?;
    if loader == Guid::ZERO {
        return Err("ReAgent.xml is enabled and names no boot entry".to_string());
    }
    Ok(Some(Recovery {
        loader,
        disk,
        offset_bytes,
        directory: directory.trim_end_matches('\\').to_string(),
    }))
}

pub fn copied_partition<'a>(
    recovery: &Recovery,
    plan: &'a LayoutPlan,
    source_disk: Guid,
) -> Option<&'a TargetPartition> {
    let sector = u64::from(plan.sector_size);
    let from_source = recovery.disk == source_disk;
    if !from_source && recovery.disk != plan.disk_guid {
        return None;
    }
    plan.partitions.iter().find(|partition| {
        let first = if from_source {
            partition.source_first_lba
        } else {
            partition.first_lba
        };
        matches!(
            partition.kind,
            PartitionKind::WinRe | PartitionKind::Windows
        ) && partition.copy_bytes > 0
            && first.checked_mul(sector) == Some(recovery.offset_bytes)
    })
}

pub fn relocated(xml: &str, disk: Guid, offset_bytes: u64) -> Result<String, String> {
    let (at, tag) = element(xml, "WinreLocation")
        .ok_or_else(|| "ReAgent.xml has no WinreLocation".to_string())?;
    let mut moved = tag.to_string();
    let guid = format!("{{{}}}", disk.to_upper_string().to_ascii_lowercase());
    for (name, text) in [("offset", offset_bytes.to_string()), ("guid", guid)] {
        let (from, to) = attribute_span(&moved, name)
            .ok_or_else(|| format!("ReAgent.xml has no WinreLocation {name}"))?;
        moved.replace_range(from..to, &text);
    }
    let mut result = xml.to_string();
    result.replace_range(at..at + tag.len(), &moved);
    Ok(result)
}

pub fn entry_guid(mut random: [u8; 16]) -> Guid {
    random[6] = (random[6] & 0x0F) | 0x40;
    random[8] = (random[8] & 0x3F) | 0x80;
    Guid::from_canonical(random)
}

pub fn recovery_commands(store: &str, entries: &RecoveryEntries) -> Vec<Vec<String>> {
    let options = entries.options.to_braced_string();
    let loader = entries.loader.to_braced_string();
    let volume = &entries.volume;
    let directory = &entries.directory;
    let partition = format!("partition={volume}");
    let image = format!("ramdisk=[{volume}]{directory}\\Winre.wim,{options}");
    let mut commands: Vec<Vec<&str>> = vec![
        vec!["/create", &options, "/d", "Windows Recovery", "/device"],
        vec!["/set", &options, "ramdisksdidevice", &partition],
    ];
    let sdi = format!("{directory}\\boot.sdi");
    commands.push(vec!["/set", &options, "ramdisksdipath", &sdi]);
    commands.push(vec![
        "/create",
        &loader,
        "/d",
        "Windows Recovery Environment",
        "/application",
        "osloader",
    ]);
    for (element, text) in [
        ("device", image.as_str()),
        ("path", r"\windows\system32\winload.efi"),
        ("inherit", "{bootloadersettings}"),
        ("displaymessage", "Recovery"),
        ("osdevice", image.as_str()),
        ("systemroot", r"\windows"),
        ("nx", "OptIn"),
        ("bootmenupolicy", "Standard"),
        ("winpe", "yes"),
        ("custom:46000010", "yes"),
    ] {
        commands.push(vec!["/set", &loader, element, text]);
    }
    if let Some(locale) = &entries.locale {
        commands.push(vec!["/set", &loader, "locale", locale]);
    }
    commands.push(vec!["/set", "{default}", "recoverysequence", &loader]);
    commands.push(vec!["/set", "{default}", "recoveryenabled", "yes"]);
    commands.push(vec![
        "/set",
        "{default}",
        "displaymessageoverride",
        "Recovery",
    ]);
    if let Some(resume) = &entries.resume {
        commands.push(vec!["/set", resume, "recoverysequence", &loader]);
        commands.push(vec!["/set", resume, "recoveryenabled", "yes"]);
    }
    commands
        .into_iter()
        .map(|command| {
            ["/store", store]
                .into_iter()
                .chain(command)
                .map(str::to_string)
                .collect()
        })
        .collect()
}
