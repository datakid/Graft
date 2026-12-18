use std::fs;
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("repo root")
        .to_path_buf()
}

fn collect_rust_files(root: &Path, out: &mut Vec<PathBuf>) {
    let entries = match fs::read_dir(root) {
        Ok(value) => value,
        Err(_) => return,
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rust_files(&path, out);
        } else if path.extension().and_then(|value| value.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

fn strip_literals(source: &str) -> String {
    let chars: Vec<char> = source.chars().collect();
    let mut out = String::with_capacity(source.len());
    let mut index = 0usize;
    while index < chars.len() {
        let current = chars[index];
        if current == 'r'
            && index + 1 < chars.len()
            && (chars[index + 1] == '"' || chars[index + 1] == '#')
        {
            let mut hash_count = 0usize;
            let mut cursor = index + 1;
            while cursor < chars.len() && chars[cursor] == '#' {
                hash_count += 1;
                cursor += 1;
            }
            if cursor < chars.len() && chars[cursor] == '"' {
                cursor += 1;
                out.push(' ');
                while cursor < chars.len() {
                    if chars[cursor] == '"' {
                        let mut close = 0usize;
                        while close < hash_count
                            && cursor + 1 + close < chars.len()
                            && chars[cursor + 1 + close] == '#'
                        {
                            close += 1;
                        }
                        if close == hash_count {
                            cursor += 1 + hash_count;
                            break;
                        }
                    }
                    cursor += 1;
                }
                index = cursor;
                continue;
            }
        }
        if current == '"' {
            out.push(' ');
            index += 1;
            while index < chars.len() {
                let inner = chars[index];
                if inner == '\\' {
                    index += 2;
                    continue;
                }
                if inner == '"' {
                    index += 1;
                    break;
                }
                index += 1;
            }
            continue;
        }
        if current == '\'' {
            if index + 1 < chars.len() && chars[index + 1] == '\\' {
                out.push(' ');
                index += 2;
                while index < chars.len() {
                    if chars[index] == '\'' {
                        index += 1;
                        break;
                    }
                    index += 1;
                }
                continue;
            }
            if index + 2 < chars.len() && chars[index + 2] == '\'' {
                out.push(' ');
                index += 3;
                continue;
            }
            out.push(current);
            index += 1;
            continue;
        }
        out.push(current);
        index += 1;
    }
    out
}

fn test_bodies(source: &str) -> Vec<String> {
    let chars: Vec<char> = source.chars().collect();
    let mut bodies = Vec::new();
    let mut index = 0usize;
    let needle: Vec<char> = "#[test]".chars().collect();
    while index + needle.len() <= chars.len() {
        let window = &chars[index..index + needle.len()];
        if window == needle.as_slice() {
            let mut cursor = index + needle.len();
            while cursor < chars.len() && chars[cursor] != '{' {
                cursor += 1;
            }
            if cursor >= chars.len() {
                break;
            }
            let mut depth = 0usize;
            let start = cursor;
            let mut end = cursor;
            while end < chars.len() {
                if chars[end] == '{' {
                    depth += 1;
                } else if chars[end] == '}' {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                end += 1;
            }
            bodies.push(chars[start..end.min(chars.len())].iter().collect());
            index = end;
            continue;
        }
        index += 1;
    }
    bodies
}

fn read_text(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok()
}

#[test]
fn audit_01_no_code_comments_in_sources() {
    let mut files = Vec::new();
    collect_rust_files(&repo_root().join("crates"), &mut files);
    assert!(
        files.len() >= 12,
        "only found {} rust files, the scan is not working",
        files.len()
    );
    let mut offenders = Vec::new();
    for file in &files {
        let text = match read_text(file) {
            Some(value) => value,
            None => continue,
        };
        let stripped = strip_literals(&text);
        for (number, line) in stripped.lines().enumerate() {
            if line.contains("//") || line.contains("/*") {
                offenders.push(format!("{}:{}", file.display(), number + 1));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "code comments found in {} place(s): {:?}",
        offenders.len(),
        offenders
    );
}

#[test]
fn audit_02_no_ignored_tests() {
    let mut files = Vec::new();
    collect_rust_files(&repo_root().join("crates"), &mut files);
    let mut offenders = Vec::new();
    for file in &files {
        let text = match read_text(file) {
            Some(value) => value,
            None => continue,
        };
        let stripped = strip_literals(&text);
        if stripped.contains("#[ignore") {
            offenders.push(file.display().to_string());
        }
    }
    assert!(
        offenders.is_empty(),
        "ignored tests found in {:?}",
        offenders
    );
}

#[test]
fn audit_03_no_unimplemented_markers_in_production_code() {
    let mut files = Vec::new();
    collect_rust_files(&repo_root().join("crates"), &mut files);
    let mut offenders = Vec::new();
    for file in &files {
        let text = match read_text(file) {
            Some(value) => value,
            None => continue,
        };
        let stripped = strip_literals(&text);
        for marker in ["todo!(", "unimplemented!(", "unreachable!("] {
            if stripped.contains(marker) {
                offenders.push(format!("{} contains {}", file.display(), marker));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "incomplete markers found: {:?}",
        offenders
    );
}

#[test]
fn audit_04_every_test_asserts_something() {
    let mut files = Vec::new();
    collect_rust_files(&repo_root().join("crates"), &mut files);
    let mut checked = 0usize;
    let mut offenders = Vec::new();
    for file in &files {
        let name = file.display().to_string();
        if !name.contains("tests") {
            continue;
        }
        let text = match read_text(file) {
            Some(value) => value,
            None => continue,
        };
        let stripped = strip_literals(&text);
        for body in test_bodies(&stripped) {
            checked += 1;
            let asserts = body.contains("assert") || body.contains("panic!");
            if !asserts {
                let head: String = body.chars().take(60).collect();
                offenders.push(format!(
                    "{} near `{}`",
                    file.display(),
                    head.replace('\n', " ")
                ));
            }
        }
    }
    assert!(
        checked >= 70,
        "only {} test bodies inspected, expected at least 70",
        checked
    );
    assert!(
        offenders.is_empty(),
        "tests without an assertion: {:?}",
        offenders
    );
}

#[test]
fn audit_05_test_count_floor() {
    let baseline = read_text(&repo_root().join("fixtures/suite-baseline.tsv"))
        .expect("suite baseline fixture");
    let mut floor = 0usize;
    for line in baseline.lines().skip(1) {
        let fields: Vec<&str> = line.split('\t').collect();
        if fields.len() >= 2 && fields[0] == "total_floor" {
            floor = fields[1].parse().expect("total_floor parses");
        }
    }
    assert!(
        floor >= 70,
        "baseline floor is {}, it must not be lowered below 70",
        floor
    );
    let mut files = Vec::new();
    collect_rust_files(&repo_root().join("crates"), &mut files);
    let mut total = 0usize;
    for file in &files {
        let text = match read_text(file) {
            Some(value) => value,
            None => continue,
        };
        let stripped = strip_literals(&text);
        total += stripped.matches("#[test]").count();
    }
    assert!(
        total >= floor,
        "only {} tests present, baseline floor is {}",
        total,
        floor
    );
}

#[test]
fn audit_06_register_parity_across_code_docs_and_site() {
    let root = repo_root();
    let refusals = read_text(&root.join("docs/REFUSALS.md")).expect("refusal register");
    let site = read_text(&root.join("index.html")).expect("site entry point");
    let policy = read_text(&root.join("crates/graft-core/src/policy.rs")).expect("policy source");
    let mut codes = Vec::new();
    for index in 1..=20 {
        codes.push(format!("R{:02}", index));
    }
    for index in 1..=9 {
        codes.push(format!("W{:02}", index));
    }
    for code in &codes {
        assert!(
            refusals.contains(code.as_str()),
            "{} missing from docs/REFUSALS.md",
            code
        );
        assert!(
            site.contains(code.as_str()),
            "{} missing from index.html",
            code
        );
        assert!(
            policy.contains(code.as_str()),
            "{} missing from policy source",
            code
        );
    }
    assert_eq!(
        codes.len(),
        29,
        "register must hold 20 refusals and 9 warnings"
    );
}

#[test]
fn audit_07_no_override_flags_exist() {
    let mut files = Vec::new();
    collect_rust_files(&repo_root().join("crates"), &mut files);
    let banned: Vec<String> = [
        "force",
        "yes",
        "ignore-verification",
        "no-verify",
        "trust-me",
    ]
    .iter()
    .map(|name| format!("--{name}"))
    .collect();
    let mut offenders = Vec::new();
    for file in &files {
        let text = match read_text(file) {
            Some(value) => value,
            None => continue,
        };
        for needle in &banned {
            if text.contains(needle.as_str()) {
                offenders.push(format!("{} mentions {}", file.display(), needle));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "override flags must not exist: {:?}",
        offenders
    );
}

#[test]
fn audit_08_refusal_severity_partition_is_exact() {
    let policy =
        read_text(&repo_root().join("crates/graft-core/src/policy.rs")).expect("policy source");
    let start = policy.find("pub fn severity").expect("severity function");
    let body = &policy[start..];
    let arrow = body.find("=> Severity::Refusal").expect("refusal arm");
    let refusal_arm = &body[..arrow];
    for number in 1..=20 {
        let code = format!("Code::R{number:02}");
        assert!(refusal_arm.contains(&code), "{code} must map to a refusal");
    }
    assert_eq!(
        refusal_arm.matches("Code::R").count(),
        20,
        "exactly 20 refusal codes must map to a refusal"
    );
    assert_eq!(
        refusal_arm.matches("Code::W").count(),
        0,
        "no warning code may map to a refusal"
    );
    assert!(
        body.contains("_ => Severity::Warning"),
        "every remaining code must map to a warning"
    );
}

#[test]
fn audit_09_unsafe_blocks_are_inventoried() {
    let root = repo_root();
    let safety = read_text(&root.join("docs/SAFETY.md")).expect("safety document");
    assert!(
        safety.contains("Unsafe inventory"),
        "the unsafe inventory heading is missing"
    );
    let mut files = Vec::new();
    collect_rust_files(&root.join("crates"), &mut files);
    let mut offenders = Vec::new();
    for file in &files {
        let text = match read_text(file) {
            Some(value) => value,
            None => continue,
        };
        let stripped = strip_literals(&text);
        let blocks = stripped.matches("unsafe {").count() + stripped.matches("unsafe fn").count();
        if blocks > 0 {
            let short = file
                .file_name()
                .and_then(|value| value.to_str())
                .unwrap_or("unknown");
            if !safety.contains(short) {
                offenders.push(format!(
                    "{} has {} unsafe block(s) with no inventory row",
                    short, blocks
                ));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "undocumented unsafe code: {:?}",
        offenders
    );
}

#[test]
fn audit_10_vector_gate_test_still_exists() {
    let vectors = read_text(&repo_root().join("crates/graft-core/tests/reference_vectors.rs"))
        .expect("reference vector gate must exist");
    assert!(
        vectors.contains("fn vector_gate_complete"),
        "the completeness gate was removed"
    );
    assert!(
        vectors.contains("reference-vectors.tsv"),
        "the completeness gate no longer reads the fixture"
    );
    assert!(
        !vectors.contains("#[ignore"),
        "the completeness gate was disabled"
    );
}

#[test]
fn audit_11_specification_documents_present() {
    let root = repo_root();
    for name in [
        "SPEC.md",
        "DEFINITION-OF-DONE.md",
        "TEST-PLAN.md",
        "REFUSALS.md",
        "SAFETY.md",
        "ARCHITECTURE.md",
        "ENVIRONMENT.md",
        "LIMITS.md",
        "WINF-CONTRACT.md",
        "STATUS.md",
        "CONTINUATION-GUIDE.md",
    ] {
        let path = root.join("docs").join(name);
        assert!(path.exists(), "docs/{} is missing", name);
        let text = read_text(&path).unwrap_or_default();
        assert!(!text.trim().is_empty(), "docs/{} is empty", name);
    }
}

#[test]
fn audit_12_licence_is_mit() {
    let licence = read_text(&repo_root().join("LICENSE")).expect("license file");
    assert!(
        licence.contains("MIT License"),
        "LICENSE must be the MIT text"
    );
    let manifest = read_text(&repo_root().join("Cargo.toml")).expect("workspace manifest");
    assert!(
        manifest.contains("license = \"MIT\""),
        "workspace must declare the MIT license"
    );
}

#[test]
fn audit_13_no_network_crates_in_manifest() {
    let root = repo_root();
    let banned = [
        "reqwest",
        "hyper",
        "tokio-tungstenite",
        "tungstenite",
        "ureq",
        "curl",
        "isahc",
        "surf",
        "attohttpc",
        "openssl",
        "openssl-sys",
        "native-tls",
    ];
    let mut manifests = vec![root.join("Cargo.toml")];
    if let Ok(entries) = fs::read_dir(root.join("crates")) {
        for entry in entries.flatten() {
            let candidate = entry.path().join("Cargo.toml");
            if candidate.exists() {
                manifests.push(candidate);
            }
        }
    }
    assert!(
        manifests.len() >= 4,
        "only {} manifests found, the scan is not working",
        manifests.len()
    );
    let mut offenders = Vec::new();
    for manifest in &manifests {
        let text = match read_text(manifest) {
            Some(value) => value,
            None => continue,
        };
        let label = manifest
            .strip_prefix(&root)
            .unwrap_or(manifest)
            .display()
            .to_string();
        for name in manifest_dependency_names(&text) {
            if banned.contains(&name.as_str()) {
                offenders.push(format!("{label} lists {name}"));
            }
        }
        if text.contains("Win32_Networking") {
            offenders.push(format!("{label} enables a Win32 networking feature"));
        }
    }
    assert!(
        offenders.is_empty(),
        "network crates are forbidden: {:?}",
        offenders
    );
}

fn manifest_dependency_names(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut in_dependencies = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            let header = trimmed.trim_matches(|c| c == '[' || c == ']').trim();
            if let Some(index) = header.rfind("dependencies.") {
                names.push(header[index + "dependencies.".len()..].trim().to_string());
                in_dependencies = false;
            } else {
                in_dependencies = header.ends_with("dependencies");
            }
            continue;
        }
        if in_dependencies && !trimmed.is_empty() {
            let key = trimmed.split('=').next().unwrap_or("");
            let key = key.split('.').next().unwrap_or("").trim();
            if !key.is_empty() {
                names.push(key.to_string());
            }
        }
    }
    names
}

#[test]
fn audit_14_status_report_does_not_claim_working_software() {
    let status = read_text(&repo_root().join("docs/STATUS.md")).expect("status document");
    assert!(
        status.contains("does not work"),
        "STATUS must state the product does not work yet"
    );
    let gates = read_text(&repo_root().join("docs/DEFINITION-OF-DONE.md")).expect("gate register");
    let closed = gates.matches("- [x]").count();
    if closed == 0 {
        assert!(
            status.contains("Gates closed: 0 of 15") || status.contains("0 of 15"),
            "STATUS must report zero closed gates while the gate register shows none closed"
        );
    }
}
