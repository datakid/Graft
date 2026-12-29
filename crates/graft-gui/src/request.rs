use std::fmt::Display;
use std::path::Path;

use graft_cli::{
    automount_notice, check, run_seed, seed_from, source_report, Options, Stop, Transferred,
};
use graft_core::facts::{DiskFacts, PartitionStyle, SourceFacts, VolumeFacts};
use graft_engine::evidence::Evidence;
use graft_engine::runner::{write_full_environment, RunReport};

use crate::state::{Candidate, Choice, Confirmation, Finished, Listing, Survey};

fn options(command: &str, source: Option<u32>, choice: &Choice, seed: &str) -> Options {
    Options {
        command: command.to_string(),
        source,
        destination: Some(choice.destination),
        confirm_serial: None,
        confirm_destroy: None,
        evidence: choice.evidence.clone(),
        journal: None,
        seed: Some(seed.to_string()),
        accept_warnings: None,
    }
}

pub fn survey_options(source: Option<u32>, choice: &Choice, seed: &str) -> Options {
    options("plan", source, choice, seed)
}

pub fn run_options(source: Option<u32>, confirmation: &Confirmation) -> Options {
    Options {
        confirm_serial: Some(confirmation.serial.clone()),
        confirm_destroy: Some(confirmation.destroy.clone()),
        accept_warnings: confirmation.accepted_warnings.clone(),
        ..options("run", source, &confirmation.choice, &confirmation.seed)
    }
}

pub fn new_seed() -> Result<String, Stop> {
    let unseeded = Options {
        command: "plan".to_string(),
        source: None,
        destination: None,
        confirm_serial: None,
        confirm_destroy: None,
        evidence: None,
        journal: None,
        seed: None,
        accept_warnings: None,
    };
    let bytes = run_seed(&unseeded)
        .map_err(|error| Stop::refused(format!("refused: no random seed: {error}")))?;
    Ok(hex(&bytes))
}

fn hex(bytes: &[u8; 32]) -> String {
    let mut text = String::with_capacity(64);
    for byte in bytes {
        for nibble in [byte >> 4, byte & 0x0f] {
            text.push(char::from_digit(u32::from(nibble), 16).unwrap_or('0'));
        }
    }
    text
}

pub fn source_disk(requested: Option<u32>, disks: &[DiskFacts]) -> Result<u32, Stop> {
    requested
        .or_else(|| {
            disks
                .iter()
                .find(|disk| disk.system_flag)
                .map(|disk| disk.index)
        })
        .ok_or_else(|| Stop::refused("refused: no system disk found"))
}

pub fn listing(source: &SourceFacts, disks: &[DiskFacts]) -> Listing {
    Listing {
        source: source_report(source)
            .trim_start_matches("GRAFT probe\n\n")
            .to_string(),
        disks: disks
            .iter()
            .filter(|disk| disk.index != source.disk.index)
            .map(|disk| Candidate {
                index: disk.index,
                text: disk.describe(),
                contents: contents(disk),
            })
            .collect(),
    }
}

const NO_VOLUMES: &str = "no volumes Windows can see; it may still hold data";
const NO_TABLE: &str = "blank, no partition table";

fn contents(disk: &DiskFacts) -> Vec<String> {
    let mut volumes: Vec<&VolumeFacts> = disk.volumes.iter().collect();
    if volumes.is_empty() {
        let line = match disk.partition_style {
            PartitionStyle::Unknown => NO_TABLE,
            PartitionStyle::Gpt | PartitionStyle::Mbr => NO_VOLUMES,
        };
        return vec![line.to_string()];
    }
    volumes.sort_by_key(|volume| volume.offset_bytes);
    volumes.into_iter().map(volume_line).collect()
}

fn volume_line(volume: &VolumeFacts) -> String {
    let letter = volume
        .mount_point
        .as_deref()
        .map_or("no letter", |path| path.trim_end_matches('\\'));
    let label = if volume.label.is_empty() {
        "no label"
    } else {
        &volume.label
    };
    let file_system = if volume.fs.is_empty() {
        "unknown file system"
    } else {
        &volume.fs
    };
    let size = match volume.len_bytes {
        bytes if bytes >= 1_000_000_000 => format!("{} GB", bytes / 1_000_000_000),
        bytes => format!("{} MB", bytes / 1_000_000),
    };
    format!("{letter} · {label} · {file_system} · {size}")
}

pub fn survey_from(
    source: Option<u32>,
    choice: &Choice,
    seed: String,
    source_facts: &SourceFacts,
    destination_facts: &DiskFacts,
) -> Survey {
    let options = survey_options(source, choice, &seed);
    let (plan, decision) = check(
        &options,
        source_facts,
        destination_facts,
        &seed_from(&options.seed),
    );
    let allowed = decision.allowed && plan.is_ok();
    Survey {
        choice: choice.clone(),
        seed,
        destination: format!("{}\n", destination_facts.describe()),
        destination_serial: destination_facts.serial.clone(),
        plan: match plan {
            Ok(plan) => plan.render_text(),
            Err(error) => error,
        },
        findings: decision.findings,
        allowed,
        notice: None,
    }
}

impl Survey {
    pub fn with_automount<E: Display>(self, enabled: Result<bool, E>) -> Result<Survey, Stop> {
        Ok(Survey {
            notice: automount_notice(enabled)?,
            ..self
        })
    }
}

fn finished(
    report: &RunReport,
    store: &Evidence,
    source: &DiskFacts,
    destination: &DiskFacts,
    windows_build: u32,
) -> Result<Finished, Stop> {
    write_full_environment(store, source, destination, windows_build, report.verdict)
        .map_err(|error| Stop::aborted(format!("environment.txt not written: {error}")))?;
    Ok(Finished::from_report(report))
}

impl Finished {
    pub fn from_report(report: &RunReport) -> Finished {
        Finished {
            verdict: report.verdict,
            segments_total: report.outcome.segments_total,
            segments_verified: report.outcome.segments_verified,
            mismatches: report.outcome.mismatches.len(),
            report: report.outcome.render_text(),
            evidence: report.evidence_root.clone(),
            stopped: report.stopped.clone(),
        }
    }
}

pub fn settle(
    done: Transferred,
    source: &DiskFacts,
    destination: &DiskFacts,
    windows_build: u32,
) -> Result<Finished, Stop> {
    let Transferred {
        outcome,
        store,
        lock,
    } = done;
    let settled = match outcome {
        Ok(report) => finished(&report, &store, source, destination, windows_build),
        Err(error) => Err(Stop::aborted(format!(
            "aborted: {error}\nevidence {}",
            Path::new(store.root()).display()
        ))),
    };
    drop(lock);
    settled
}
