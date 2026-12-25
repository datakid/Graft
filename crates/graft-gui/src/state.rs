use graft_core::journal::Phase;
use graft_core::policy::Finding;
use graft_core::verdict::Verdict;
use graft_engine::ProgressSnapshot;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Source,
    Destination,
    Plan,
    Refusals,
    Confirmation,
    Progress,
    Verdict,
}

impl Screen {
    pub const ORDER: [Screen; 7] = [
        Screen::Source,
        Screen::Destination,
        Screen::Plan,
        Screen::Refusals,
        Screen::Confirmation,
        Screen::Progress,
        Screen::Verdict,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Screen::Source => "Source",
            Screen::Destination => "Destination",
            Screen::Plan => "Plan",
            Screen::Refusals => "Checks",
            Screen::Confirmation => "Confirm",
            Screen::Progress => "Progress",
            Screen::Verdict => "Result",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Survey {
    pub source: String,
    pub destination: String,
    pub destination_serial: String,
    pub plan: String,
    pub findings: Vec<Finding>,
    pub allowed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Confirmation {
    pub serial: String,
    pub destroy: String,
    pub accepted_warnings: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finished {
    pub verdict: Verdict,
    pub segments_total: u64,
    pub segments_verified: u64,
    pub mismatches: usize,
    pub report: String,
    pub evidence: Option<String>,
}

impl Finished {
    pub fn is_success(&self) -> bool {
        self.verdict.is_success()
            && self.mismatches == 0
            && self.segments_total > 0
            && self.segments_verified == self.segments_total
    }
}

#[derive(Debug, Clone)]
pub struct App {
    screen: Screen,
    survey: Survey,
    pub typed_serial: String,
    pub typed_destroy: String,
    pub typed_warnings: String,
    cancel_requested: bool,
    progress: Option<ProgressSnapshot>,
    result: Option<Result<Finished, String>>,
}

impl App {
    pub fn new(survey: Survey) -> App {
        App {
            screen: Screen::Source,
            survey,
            typed_serial: String::new(),
            typed_destroy: String::new(),
            typed_warnings: String::new(),
            cancel_requested: false,
            progress: None,
            result: None,
        }
    }

    pub fn screen(&self) -> Screen {
        self.screen
    }

    pub fn survey(&self) -> &Survey {
        &self.survey
    }

    pub fn has_warnings(&self) -> bool {
        self.survey
            .findings
            .iter()
            .any(|finding| finding.severity == graft_core::policy::Severity::Warning)
    }

    pub fn can_next(&self) -> bool {
        match self.screen {
            Screen::Source | Screen::Destination | Screen::Plan => true,
            Screen::Refusals => self.survey.allowed,
            Screen::Confirmation | Screen::Progress | Screen::Verdict => false,
        }
    }

    pub fn next(&mut self) {
        if !self.can_next() {
            return;
        }
        self.screen = match self.screen {
            Screen::Source => Screen::Destination,
            Screen::Destination => Screen::Plan,
            Screen::Plan => Screen::Refusals,
            Screen::Refusals => Screen::Confirmation,
            other => other,
        };
    }

    pub fn can_back(&self) -> bool {
        matches!(
            self.screen,
            Screen::Destination | Screen::Plan | Screen::Refusals | Screen::Confirmation
        )
    }

    pub fn back(&mut self) {
        if !self.can_back() {
            return;
        }
        if self.screen == Screen::Confirmation {
            self.typed_serial.clear();
            self.typed_destroy.clear();
            self.typed_warnings.clear();
        }
        self.screen = match self.screen {
            Screen::Destination => Screen::Source,
            Screen::Plan => Screen::Destination,
            Screen::Refusals => Screen::Plan,
            Screen::Confirmation => Screen::Refusals,
            other => other,
        };
    }

    pub fn confirmation(&self) -> Option<Confirmation> {
        let serial = self.survey.destination_serial.as_str();
        if self.screen != Screen::Confirmation || !self.survey.allowed || serial.trim().is_empty() {
            return None;
        }
        if self.typed_serial != serial || self.typed_destroy != format!("ERASE {serial}") {
            return None;
        }
        let accepted_warnings = if self.has_warnings() {
            if self.typed_warnings != serial {
                return None;
            }
            Some(self.typed_warnings.clone())
        } else {
            None
        };
        Some(Confirmation {
            serial: self.typed_serial.clone(),
            destroy: self.typed_destroy.clone(),
            accepted_warnings,
        })
    }

    pub fn start(&mut self) -> Option<Confirmation> {
        let confirmation = self.confirmation()?;
        self.screen = Screen::Progress;
        Some(confirmation)
    }

    pub fn request_cancel(&mut self) {
        if self.screen == Screen::Progress {
            self.cancel_requested = true;
        }
    }

    pub fn cancel_requested(&self) -> bool {
        self.cancel_requested
    }

    pub fn update_progress(&mut self, snapshot: ProgressSnapshot) {
        if self.screen == Screen::Progress {
            self.progress = Some(snapshot);
        }
    }

    pub fn progress(&self) -> Option<ProgressSnapshot> {
        self.progress
    }

    pub fn fraction(&self) -> f32 {
        match self.progress {
            Some(progress) if progress.total_bytes > 0 => {
                let done = progress.written_bytes.min(progress.total_bytes)
                    + progress.verified_bytes.min(progress.total_bytes);
                (done as f64 / (2.0 * progress.total_bytes as f64)) as f32
            }
            _ => 0.0,
        }
    }

    pub fn activity(&self) -> &'static str {
        match self.progress.map(|progress| progress.phase) {
            None
            | Some(Phase::Preflight)
            | Some(Phase::Plan)
            | Some(Phase::Confirm)
            | Some(Phase::Snapshot) => "Preparing",
            Some(Phase::LockDestination) => "Checking the destination disk",
            Some(Phase::PartitionTable) => "Writing the partition table",
            Some(Phase::Copy) | Some(Phase::Flush) => "Copying",
            Some(Phase::Verify) => "Verifying the copy",
            Some(Phase::BootConfig) => "Setting up the boot files",
            Some(Phase::Report) | Some(Phase::Done) => "Writing the report",
        }
    }

    pub fn finish(&mut self, result: Result<Finished, String>) {
        if self.screen == Screen::Progress {
            self.result = Some(result);
            self.screen = Screen::Verdict;
        }
    }

    pub fn result(&self) -> Option<&Result<Finished, String>> {
        self.result.as_ref()
    }

    pub fn is_success(&self) -> bool {
        matches!(&self.result, Some(Ok(finished)) if finished.is_success())
    }

    pub fn headline(&self) -> Option<&'static str> {
        let text = match self.result.as_ref()? {
            Ok(finished) if finished.is_success() => "PASS: the copy is verified",
            Ok(finished) => match finished.verdict {
                Verdict::Pass => "INCOMPLETE: verification did not finish",
                Verdict::Fail => "FAIL: do not use the destination disk",
                Verdict::Aborted => "ABORTED: the run did not finish",
                Verdict::Refused => "REFUSED: the run was not allowed",
                Verdict::Incomplete => "INCOMPLETE: not proven, keep the source disk",
            },
            Err(_) => "STOPPED: the run ended with an error",
        };
        Some(text)
    }
}
