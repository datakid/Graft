use std::collections::BTreeSet;
use std::fmt::Display;
use std::path::{Path, PathBuf};

use graft_cli::{
    automount_notice, check, run_seed, seed_from, source_report, Options, Stop, Transferred,
};
use graft_core::facts::{DiskFacts, SourceFacts};
use graft_core::verdict::Verdict;
use graft_engine::evidence::Evidence;
use graft_engine::runner::{write_full_environment, RunReport};

use crate::state::{Candidate, Choice, Confirmation, Finished, Listing, ResumeRequest, Survey};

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

pub const JOURNAL: &str = "journal.tsv";

pub fn resume_options(source: Option<u32>, request: &ResumeRequest) -> Options {
    Options {
        command: "resume".to_string(),
        source,
        destination: Some(request.destination),
        confirm_serial: Some(request.serial.clone()),
        confirm_destroy: Some(request.destroy.clone()),
        evidence: None,
        journal: Some(
            Path::new(&request.folder)
                .join(JOURNAL)
                .display()
                .to_string(),
        ),
        seed: None,
        accept_warnings: request.accepted_warnings.clone(),
    }
}

pub fn run_folders(root: &Path) -> BTreeSet<PathBuf> {
    std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect()
}

pub fn resumed(record: Option<&Path>, code: i32) -> Result<Finished, Stop> {
    let unproven = |message: String| Stop { code, message };
    let folder = record.ok_or_else(|| {
        unproven(format!(
            "the resume stopped before it wrote a new run record (exit {code})"
        ))
    })?;
    let text = std::fs::read_to_string(folder.join("verdict.txt")).map_err(|error| {
        unproven(format!(
            "no verdict in {} (exit {code}): {error}",
            folder.display()
        ))
    })?;
    let field = |name: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(name))
            .map(str::trim)
    };
    let number = |name: &str| field(name).and_then(|value| value.parse::<u64>().ok());
    let verdict = [
        Verdict::Pass,
        Verdict::Fail,
        Verdict::Aborted,
        Verdict::Refused,
        Verdict::Incomplete,
    ]
    .into_iter()
    .find(|verdict| field("verdict ") == Some(verdict.as_str()));
    match (
        verdict,
        number("segments total "),
        number("segments verified "),
        number("segments mismatched "),
    ) {
        (Some(verdict), Some(segments_total), Some(segments_verified), Some(mismatches)) => {
            let unfinished = code != 0 && verdict.is_success();
            Ok(Finished {
                verdict: if unfinished {
                    Verdict::Incomplete
                } else {
                    verdict
                },
                segments_total,
                segments_verified,
                mismatches: usize::try_from(mismatches).unwrap_or(usize::MAX),
                report: text.clone(),
                evidence: Some(folder.display().to_string()),
                stopped: None,
                warnings: Vec::new(),
            })
        }
        _ => Err(unproven(format!(
            "the verdict in {} cannot be read",
            folder.display()
        ))),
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
                contents: disk.content_lines(),
            })
            .collect(),
    }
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

pub fn with_warnings(result: Result<Finished, Stop>, lines: Vec<String>) -> Result<Finished, Stop> {
    match result {
        Ok(finished) => Ok(Finished {
            warnings: lines,
            ..finished
        }),
        Err(mut stop) => {
            for line in lines {
                if !stop.message.contains(&line) {
                    stop.message = format!("{}\n{line}", stop.message);
                }
            }
            Err(stop)
        }
    }
}

impl Survey {
    pub fn noting(self, lines: Vec<String>) -> Survey {
        let mut said = lines;
        said.extend(self.notice.clone().filter(|notice| !said.contains(notice)));
        Survey {
            notice: (!said.is_empty()).then(|| said.join("\n")),
            ..self
        }
    }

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
            warnings: Vec::new(),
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
