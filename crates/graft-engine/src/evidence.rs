use graft_core::error::GraftError;
use graft_core::facts::DiskFacts;
use graft_core::journal::Journal;
use graft_core::manifest::Manifest;
use graft_core::verdict::{RunOutcome, Verdict};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct Evidence {
    root: PathBuf,
    run_id: String,
}

impl Evidence {
    pub fn create(root: &Path, run_id: &str) -> Result<Evidence, GraftError> {
        let directory = root.join(run_id);
        fs::create_dir_all(&directory)
            .map_err(|error| GraftError::Io(format!("evidence dir: {error}")))?;
        Ok(Evidence {
            root: directory,
            run_id: run_id.to_string(),
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn run_id(&self) -> &str {
        &self.run_id
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    fn write_synced(&self, name: &str, contents: &str) -> Result<(), GraftError> {
        let path = self.path(name);
        let temporary = self.path(&format!("{name}.tmp"));
        let written = (|| -> Result<(), GraftError> {
            let mut file = OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(&temporary)
                .map_err(|error| {
                    GraftError::Io(format!("open {}: {error}", temporary.display()))
                })?;
            file.write_all(contents.as_bytes()).map_err(|error| {
                GraftError::Io(format!("write {}: {error}", temporary.display()))
            })?;
            file.sync_all()
                .map_err(|error| GraftError::Io(format!("sync {}: {error}", temporary.display())))
        })();
        if let Err(error) = written {
            let _ = fs::remove_file(&temporary);
            return Err(error);
        }
        if let Err(error) = fs::rename(&temporary, &path) {
            let _ = fs::remove_file(&temporary);
            return Err(GraftError::Io(format!(
                "rename {} to {}: {error}",
                temporary.display(),
                path.display()
            )));
        }
        #[cfg(unix)]
        {
            let directory = File::open(&self.root).map_err(|error| {
                GraftError::Io(format!("open {}: {error}", self.root.display()))
            })?;
            directory.sync_all().map_err(|error| {
                GraftError::Io(format!("sync {}: {error}", self.root.display()))
            })?;
        }
        Ok(())
    }

    pub fn append_line(&self, name: &str, line: &str) -> Result<(), GraftError> {
        let path = self.path(name);
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(|error| GraftError::Io(format!("open {}: {error}", path.display())))?;
        file.write_all(line.as_bytes())
            .map_err(|error| GraftError::Io(format!("append {}: {error}", path.display())))?;
        file.write_all(b"\n").map_err(|error| {
            GraftError::Io(format!("append newline {}: {error}", path.display()))
        })?;
        file.sync_all()
            .map_err(|error| GraftError::Io(format!("sync {}: {error}", path.display())))?;
        Ok(())
    }

    pub fn write_plan_text(&self, text: &str) -> Result<(), GraftError> {
        self.write_synced("plan.txt", text)
    }

    pub fn write_plan_json(&self, text: &str) -> Result<(), GraftError> {
        self.write_synced("plan.json", text)
    }

    pub fn write_environment(&self, text: &str) -> Result<(), GraftError> {
        self.write_synced("environment.txt", text)
    }

    pub fn write_journal(&self, journal: &Journal) -> Result<(), GraftError> {
        self.write_synced("journal.tsv", &journal.render())
    }

    pub fn write_manifest(&self, manifest: &Manifest) -> Result<(), GraftError> {
        self.write_synced("manifest.tsv", &manifest.render())
    }

    pub fn write_verdict(&self, verdict: Verdict, outcome: &RunOutcome) -> Result<(), GraftError> {
        let text = format!("{}\n\n{}", verdict.as_str(), outcome.render_text());
        self.write_synced("verdict.txt", &text)
    }

    pub fn write_log(&self, text: &str) -> Result<(), GraftError> {
        self.write_synced("log.txt", text)
    }

    pub fn read(&self, name: &str) -> Result<String, GraftError> {
        let path = self.path(name);
        fs::read_to_string(&path)
            .map_err(|error| GraftError::Io(format!("read {}: {error}", path.display())))
    }

    pub fn exists(&self, name: &str) -> bool {
        self.path(name).exists()
    }

    pub fn ensure_writable(&self) -> Result<(), GraftError> {
        let probe = self.path(".probe");
        let mut file = File::create(&probe)
            .map_err(|error| GraftError::Io(format!("evidence not writable: {error}")))?;
        file.write_all(b"graft")
            .map_err(|error| GraftError::Io(format!("evidence not writable: {error}")))?;
        file.sync_all()
            .map_err(|error| GraftError::Io(format!("evidence not writable: {error}")))?;
        drop(file);
        fs::remove_file(&probe)
            .map_err(|error| GraftError::Io(format!("evidence cleanup: {error}")))?;
        Ok(())
    }
}

pub const REQUIRED_FILES: [&str; 7] = [
    "plan.txt",
    "plan.json",
    "environment.txt",
    "journal.tsv",
    "manifest.tsv",
    "verdict.txt",
    "log.txt",
];

pub fn verdict_token(verdict: Verdict) -> &'static str {
    match verdict {
        Verdict::Pass => "PASS",
        Verdict::Fail => "FAIL",
        Verdict::Aborted => "ABORTED",
        Verdict::Refused => "REFUSED",
        Verdict::Incomplete => "INCOMPLETE",
    }
}

fn normalize_path(path: &str) -> String {
    let swapped = path.replace('/', "\\");
    let stripped = swapped.strip_prefix("\\\\?\\").unwrap_or(&swapped);
    let mut parts: Vec<&str> = Vec::new();
    for part in stripped.split('\\') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.len() > 1 {
                    parts.pop();
                }
            }
            other => parts.push(other),
        }
    }
    parts.join("\\").to_ascii_lowercase()
}

pub fn path_is_on_disk(path: &Path, disk: &DiskFacts) -> bool {
    let target = normalize_path(&path.to_string_lossy());
    disk.volumes.iter().any(|volume| {
        [
            volume.mount_point.as_deref(),
            Some(volume.guid_path.as_str()),
        ]
        .into_iter()
        .flatten()
        .any(|root| {
            let root = normalize_path(root);
            !root.is_empty() && (target == root || target.starts_with(&format!("{root}\\")))
        })
    })
}

pub fn refuse_evidence_on_target(
    path: &Path,
    source: &DiskFacts,
    destination: &DiskFacts,
) -> Result<(), GraftError> {
    for (role, disk) in [("source", source), ("destination", destination)] {
        if path_is_on_disk(path, disk) {
            return Err(GraftError::Refused(vec![format!(
                "R17 evidence directory {} is on the {role} disk",
                path.display()
            )]));
        }
    }
    Ok(())
}
