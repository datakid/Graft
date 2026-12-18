use std::fs;
use std::path::{Path, PathBuf};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("repo root")
        .join("fixtures")
        .join(name)
}

struct Vector {
    kind: String,
    label: String,
    provenance: String,
    sha256: String,
}

fn load() -> Vec<Vector> {
    let text =
        fs::read_to_string(fixture("reference-vectors.tsv")).expect("reference vector fixture");
    let mut lines = text.lines();
    let header = lines.next().expect("header line");
    let columns: Vec<&str> = header.split('\t').collect();
    assert_eq!(
        columns,
        vec!["kind", "label", "provenance", "sha256"],
        "fixture header changed"
    );
    let mut vectors = Vec::new();
    for line in lines {
        if line.trim().is_empty() {
            continue;
        }
        let fields: Vec<&str> = line.split('\t').collect();
        assert_eq!(fields.len(), 4, "row `{}` does not have four columns", line);
        vectors.push(Vector {
            kind: fields[0].to_string(),
            label: fields[1].to_string(),
            provenance: fields[2].to_string(),
            sha256: fields[3].to_string(),
        });
    }
    vectors
}

#[test]
fn vector_gate_structure() {
    let vectors = load();
    assert!(
        vectors.len() >= 8,
        "expected at least 8 vector rows, found {}",
        vectors.len()
    );
    let mut kinds: Vec<&str> = vectors.iter().map(|vector| vector.kind.as_str()).collect();
    kinds.sort_unstable();
    let before = kinds.len();
    kinds.dedup();
    assert_eq!(before, kinds.len(), "vector kinds must be unique");
    for vector in &vectors {
        assert!(
            !vector.kind.trim().is_empty(),
            "a vector row has an empty kind"
        );
        assert!(
            !vector.label.trim().is_empty(),
            "{} has an empty label",
            vector.kind
        );
        assert!(
            !vector.provenance.trim().is_empty(),
            "{} has empty provenance",
            vector.kind
        );
        assert!(
            !vector.sha256.trim().is_empty(),
            "{} has empty sha256",
            vector.kind
        );
    }
    let meta = fs::read_to_string(fixture("reference-vectors.meta")).expect("vector meta file");
    assert!(
        meta.contains("pending_expected"),
        "meta must record the expected pending count"
    );
    assert!(
        meta.contains("vectors_locked"),
        "meta must record the lock state"
    );
}

#[test]
fn vector_gate_complete() {
    let vectors = load();
    let pending: Vec<&Vector> = vectors
        .iter()
        .filter(|vector| vector.provenance == "PENDING")
        .collect();
    let labels: Vec<&str> = pending.iter().map(|vector| vector.kind.as_str()).collect();
    assert!(
        pending.is_empty(),
        "{} of {} reference vectors are still uncaptured: {:?}. Capture each one from a real disk with the tool named in docs/CONTINUATION-GUIDE.md Phase 3, then record the tool and version in the provenance column. Do not hand-construct these bytes.",
        pending.len(),
        vectors.len(),
        labels
    );
    let meta = fs::read_to_string(fixture("reference-vectors.meta")).expect("vector meta file");
    assert!(
        meta.contains("vectors_locked\tyes"),
        "meta must record that vectors are locked before this gate opens"
    );
    for vector in &vectors {
        let digest = vector.sha256.trim();
        assert_eq!(
            digest.len(),
            64,
            "{} does not hold a sha256 digest",
            vector.kind
        );
        assert!(
            digest
                .chars()
                .all(|character| character.is_ascii_hexdigit()),
            "{} digest is not hexadecimal",
            vector.kind
        );
        assert_ne!(
            vector.provenance.trim(),
            "PENDING",
            "{} provenance is still pending",
            vector.kind
        );
    }
}
