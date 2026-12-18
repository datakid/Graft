use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

const PORTABLE: [&str; 8] = ["gpt", "plan", "pol", "res", "copy", "verify", "evid", "cli"];

fn repo_root() -> PathBuf {
    let joined = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    fs::canonicalize(&joined).unwrap_or(joined)
}

fn plan_ids(text: &str) -> BTreeSet<String> {
    let bytes = text.as_bytes();
    let mut ids = BTreeSet::new();
    let mut i = 0;
    while i + 3 < bytes.len() {
        let boundary = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
        if boundary && bytes[i] == b'T' && bytes[i + 1] == b'-' {
            let mut j = i + 2;
            while j < bytes.len() && bytes[j].is_ascii_uppercase() {
                j += 1;
            }
            if j > i + 2 && j < bytes.len() && bytes[j] == b'-' {
                let group = text[i + 2..j].to_ascii_lowercase();
                let start = j + 1;
                let mut k = start;
                while k < bytes.len() && bytes[k].is_ascii_digit() {
                    k += 1;
                }
                if k > start {
                    if let Ok(number) = text[start..k].parse::<u32>() {
                        ids.insert(format!("{group}-{number}"));
                    }
                    i = k;
                    continue;
                }
            }
        }
        i += 1;
    }
    ids
}

fn collect_sources(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries = match fs::read_dir(dir) {
        Ok(value) => value,
        Err(_) => return,
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
            if matches!(name.as_deref(), Some("target") | Some("data")) {
                continue;
            }
            collect_sources(&path, out);
        } else if path.extension().map_or(false, |e| e == "rs") {
            out.push(path);
        }
    }
}

fn function_names(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim_start();
        let trimmed = trimmed.strip_prefix("pub ").unwrap_or(trimmed);
        if let Some(rest) = trimmed.strip_prefix("fn ") {
            let name: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if !name.is_empty() {
                names.push(name);
            }
        }
    }
    names
}

fn parse_name(name: &str) -> Option<(char, String, u32)> {
    let mut parts = name.split('_');
    let kind = parts.next()?;
    if kind != "t" && kind != "m" {
        return None;
    }
    let group = parts.next()?;
    let number = parts.next()?;
    let digits: String = number.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        return None;
    }
    Some((
        kind.chars().next()?,
        group.to_string(),
        digits.parse().ok()?,
    ))
}

#[test]
fn trace_gate_complete() {
    let root = repo_root();
    let plan = fs::read_to_string(root.join("docs").join("TEST-PLAN.md")).expect("TEST-PLAN.md");
    let ids = plan_ids(&plan);
    assert!(
        ids.len() >= 100,
        "only {} plan ids parsed, the parser is broken",
        ids.len()
    );

    let mut sources = Vec::new();
    collect_sources(&root.join("crates"), &mut sources);
    assert!(sources.len() >= 10, "only {} sources found", sources.len());

    let mut violations: Vec<String> = Vec::new();
    let mut implemented: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

    for source in &sources {
        let text = match fs::read_to_string(source) {
            Ok(value) => value,
            Err(_) => continue,
        };
        let label = source
            .strip_prefix(&root)
            .unwrap_or(source)
            .display()
            .to_string()
            .replace('\\', "/");
        for name in function_names(&text) {
            let (kind, group, number) = match parse_name(&name) {
                Some(value) => value,
                None => continue,
            };
            let id = format!("{group}-{number}");
            let portable = PORTABLE.contains(&group.as_str());
            if kind == 't' {
                if !portable {
                    violations.push(format!(
                        "RENAME {label} {name}: group {group} is not portable, use m_ for a mock of a live id or u_ for an extra test"
                    ));
                } else if !ids.contains(&id) {
                    violations.push(format!(
                        "RENAME {label} {name}: {id} is not in TEST-PLAN, use u_{group}_<slug>"
                    ));
                } else {
                    implemented.entry(id).or_default().insert(label.clone());
                }
            } else if portable {
                violations.push(format!(
                    "RENAME {label} {name}: {group} is portable, use t_"
                ));
            } else if !ids.contains(&id) {
                violations.push(format!(
                    "RENAME {label} {name}: {id} is not in TEST-PLAN, use u_{group}_<slug>"
                ));
            }
        }
    }

    for id in &ids {
        let group = id.split('-').next().unwrap_or("");
        if !PORTABLE.contains(&group) {
            continue;
        }
        match implemented.get(id) {
            None => violations.push(format!("MISSING T-{} has no t_ test", id.to_uppercase())),
            Some(files) if files.len() > 1 => violations.push(format!(
                "SPLIT T-{} is implemented in {} files: {}",
                id.to_uppercase(),
                files.len(),
                files.iter().cloned().collect::<Vec<_>>().join(", ")
            )),
            Some(_) => {}
        }
    }

    violations.sort();
    let rename = violations
        .iter()
        .filter(|v| v.starts_with("RENAME"))
        .count();
    let missing = violations
        .iter()
        .filter(|v| v.starts_with("MISSING"))
        .count();
    let split = violations.iter().filter(|v| v.starts_with("SPLIT")).count();
    assert!(
        violations.is_empty(),
        "traceability: {rename} rename, {missing} missing, {split} split\n{}",
        violations.join("\n")
    );
}
