use graft_core::error::GraftError;
use graft_core::facts::DiskFacts;
use graft_core::journal::Journal;
use graft_core::manifest::Manifest;
use graft_core::verdict::{RunOutcome, Verdict};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

pub fn run_id_at(unix_seconds: u64, process_id: u32) -> String {
    let (year, month, day) = utc_date(unix_seconds / 86_400);
    let second = unix_seconds % 86_400;
    format!(
        "run-{year:04}{month:02}{day:02}T{:02}{:02}{:02}Z-{process_id}",
        second / 3600,
        second / 60 % 60,
        second % 60
    )
}

fn utc_date(days_since_epoch: u64) -> (u64, u64, u64) {
    let shifted = days_since_epoch + 719_468;
    let era = shifted / 146_097;
    let day_of_era = shifted % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let march_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * march_month + 2) / 5 + 1;
    let month = if march_month < 10 {
        march_month + 3
    } else {
        march_month - 9
    };
    let year = era * 400 + year_of_era + u64::from(month <= 2);
    (year, month, day)
}

#[derive(Debug, Clone)]
pub struct Evidence {
    root: PathBuf,
    run_id: String,
    identity: String,
    note: String,
}

impl Evidence {
    pub fn create(root: &Path, run_id: &str) -> Result<Evidence, GraftError> {
        let directory = root.join(run_id);
        fs::create_dir_all(&directory)
            .map_err(|error| GraftError::Io(format!("evidence dir: {error}")))?;
        Ok(Evidence {
            root: directory,
            run_id: run_id.to_string(),
            identity: String::new(),
            note: String::new(),
        })
    }

    pub fn create_new(root: &Path, run_id: &str) -> Result<Evidence, GraftError> {
        let failed = |error: std::io::Error| GraftError::Io(format!("evidence dir: {error}"));
        fs::create_dir_all(root).map_err(failed)?;
        for attempt in 1..1000u32 {
            let id = match attempt {
                1 => run_id.to_string(),
                _ => format!("{run_id}-{attempt}"),
            };
            let directory = root.join(&id);
            match fs::create_dir(&directory) {
                Ok(()) => {
                    return Ok(Evidence {
                        root: directory,
                        run_id: id,
                        identity: String::new(),
                        note: String::new(),
                    })
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(failed(error)),
            }
        }
        Err(GraftError::Io(format!(
            "evidence dir: no free name for {run_id}"
        )))
    }

    pub fn describing(&self, identity: &str) -> Evidence {
        Evidence {
            identity: identity.to_string(),
            ..self.clone()
        }
    }

    pub fn noting(&self, line: &str) -> Evidence {
        Evidence {
            note: format!("{line}\n"),
            ..self.clone()
        }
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
        if let Err(error) = rename_with_retry(&temporary, &path) {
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
        let text = format!(
            "{}\n\n{}{}",
            verdict.as_str(),
            outcome_text(verdict, outcome),
            self.identity
        );
        self.write_synced("verdict.txt", &text)
    }

    pub fn write_failed_verdict(
        &self,
        verdict: Verdict,
        outcome: &RunOutcome,
        error: &str,
    ) -> Result<(), GraftError> {
        let line = error.replace(['\r', '\n'], " ");
        let text = format!(
            "{}\n{}\n\n{}{}",
            verdict.as_str(),
            line,
            outcome_text(verdict, outcome),
            self.identity
        );
        self.write_synced("verdict.txt", &text)
    }

    pub fn write_log(&self, text: &str) -> Result<(), GraftError> {
        self.write_synced("log.txt", &format!("{}{text}", self.note))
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

const RENAME_ATTEMPTS: u32 = 40;
const RENAME_DELAY: std::time::Duration = std::time::Duration::from_millis(25);

fn retry_permission_denied(
    attempts: u32,
    delay: std::time::Duration,
    operation: &mut dyn FnMut() -> std::io::Result<()>,
) -> std::io::Result<()> {
    let mut attempt = 1;
    loop {
        match operation() {
            Ok(()) => return Ok(()),
            Err(error)
                if error.kind() == std::io::ErrorKind::PermissionDenied && attempt < attempts =>
            {
                attempt += 1;
                std::thread::sleep(delay);
            }
            Err(error) => return Err(error),
        }
    }
}

fn rename_with_retry(from: &Path, to: &Path) -> std::io::Result<()> {
    retry_permission_denied(RENAME_ATTEMPTS, RENAME_DELAY, &mut || fs::rename(from, to))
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

fn disk_holding(path: &Path, disks: &[DiskFacts]) -> Option<u32> {
    let target = normalize_path(&path.to_string_lossy());
    disks
        .iter()
        .flat_map(|disk| disk.volumes.iter().map(move |volume| (disk.index, volume)))
        .flat_map(|(index, volume)| {
            [
                volume.mount_point.as_deref(),
                Some(volume.guid_path.as_str()),
            ]
            .into_iter()
            .flatten()
            .map(move |root| (index, normalize_path(root)))
        })
        .filter(|(_, root)| {
            !root.is_empty() && (target == *root || target.starts_with(&format!("{root}\\")))
        })
        .max_by_key(|(_, root)| root.len())
        .map(|(index, _)| index)
}

pub fn refuse_evidence_off_list(
    typed: &Path,
    canonical: &Path,
    disks: &[DiskFacts],
    source: u32,
    destination: u32,
) -> Result<(), GraftError> {
    let refused = |why: &str| {
        Err(GraftError::Refused(vec![format!(
            "R17 evidence directory {} {why}",
            typed.display()
        )]))
    };
    let unknown = "is not under a mount point of a local disk";
    if disk_holding(typed, disks).is_none() {
        return refused(unknown);
    }
    match disk_holding(canonical, disks) {
        None => refused(unknown),
        Some(index) if index == source => refused("is on the source disk"),
        Some(index) if index == destination => refused("is on the destination disk"),
        Some(_) => Ok(()),
    }
}

pub fn outcome_text(verdict: Verdict, outcome: &RunOutcome) -> String {
    let body = outcome.render_text();
    let rest = body.split_once('\n').map_or("", |(_, rest)| rest);
    format!("verdict                {}\n{rest}", verdict.as_str())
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

#[cfg(test)]
mod tests {
    use super::retry_permission_denied;
    use std::io::{Error, ErrorKind};
    use std::time::Duration;

    #[test]
    fn u_evid_retry_succeeds_after_transient_permission_denied() {
        let mut calls = 0;
        let result = retry_permission_denied(40, Duration::ZERO, &mut || {
            calls += 1;
            if calls <= 3 {
                Err(Error::from(ErrorKind::PermissionDenied))
            } else {
                Ok(())
            }
        });
        assert!(result.is_ok());
        assert_eq!(calls, 4);
    }

    #[test]
    fn u_evid_retry_gives_up_after_forty_permission_denied() {
        let mut calls = 0;
        let result = retry_permission_denied(40, Duration::ZERO, &mut || {
            calls += 1;
            Err(Error::from(ErrorKind::PermissionDenied))
        });
        assert_eq!(result.unwrap_err().kind(), ErrorKind::PermissionDenied);
        assert_eq!(calls, 40);
    }

    #[test]
    fn u_evid_retry_does_not_retry_other_errors() {
        for kind in [
            ErrorKind::NotFound,
            ErrorKind::AlreadyExists,
            ErrorKind::InvalidInput,
            ErrorKind::InvalidData,
            ErrorKind::Other,
            ErrorKind::TimedOut,
            ErrorKind::Interrupted,
            ErrorKind::WouldBlock,
        ] {
            let mut calls = 0;
            let result = retry_permission_denied(40, Duration::ZERO, &mut || {
                calls += 1;
                Err(Error::from(kind))
            });
            assert_eq!(result.unwrap_err().kind(), kind);
            assert_eq!(calls, 1, "{kind:?}");
        }
    }

    #[test]
    fn u_evid_retry_budget_is_forty_attempts_of_25_ms() {
        assert_eq!(super::RENAME_ATTEMPTS, 40);
        assert_eq!(super::RENAME_DELAY, Duration::from_millis(25));
    }

    #[test]
    fn u_evid_retry_sleeps_between_attempts() {
        let start = std::time::Instant::now();
        let mut calls = 0;
        let _ = retry_permission_denied(3, Duration::from_millis(20), &mut || {
            calls += 1;
            Err(Error::from(ErrorKind::PermissionDenied))
        });
        assert_eq!(calls, 3);
        assert!(start.elapsed() >= Duration::from_millis(40));
    }
}
