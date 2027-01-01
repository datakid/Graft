use std::path::{Path, PathBuf};
use std::time::Duration;

use graft_cli::{Stop, EXIT_REFUSED};
use graft_core::journal::Phase;
use graft_core::policy::Finding;
use graft_core::verdict::Verdict;
use graft_engine::ProgressSnapshot;

use crate::browse::{Browser, Field};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Source,
    Destination,
    Plan,
    Refusals,
    Confirmation,
    Progress,
    Verdict,
    Resume,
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
            Screen::Resume => "Resume",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub index: u32,
    pub text: String,
    pub contents: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listing {
    pub source: String,
    pub disks: Vec<Candidate>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub destination: u32,
    pub evidence: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Survey {
    pub choice: Choice,
    pub seed: String,
    pub destination: String,
    pub destination_serial: String,
    pub plan: String,
    pub findings: Vec<Finding>,
    pub allowed: bool,
    pub notice: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Confirmation {
    pub choice: Choice,
    pub seed: String,
    pub serial: String,
    pub destroy: String,
    pub accepted_warnings: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResumeRequest {
    pub destination: u32,
    pub folder: String,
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
    pub stopped: Option<String>,
    pub warnings: Vec<String>,
}

impl Finished {
    pub fn is_success(&self) -> bool {
        self.verdict.is_success()
            && self.mismatches == 0
            && self.segments_total > 0
            && self.segments_verified == self.segments_total
    }
}

pub const STEPS: u8 = 5;
const BAR_CEILING: f32 = 0.99;

const ESTIMATE_AFTER: Duration = Duration::from_secs(10);
const ESTIMATE_SHARE: u64 = 100;

#[derive(Debug, Clone, Copy)]
struct Pace {
    phase: Phase,
    since: Duration,
    done: u64,
}

fn done_in_phase(snapshot: &ProgressSnapshot) -> Option<u64> {
    match snapshot.phase {
        Phase::Copy => Some(snapshot.written_bytes),
        Phase::Verify => Some(snapshot.verified_bytes),
        _ => None,
    }
}

#[derive(Debug, Clone)]
pub struct App {
    screen: Screen,
    simulation: bool,
    listing: Listing,
    chosen: Option<u32>,
    pub evidence_folder: String,
    pub resume_folder: String,
    browser: Option<Browser>,
    listing_pending: bool,
    surveying: bool,
    problem: Option<String>,
    survey: Option<Survey>,
    pub typed_serial: String,
    pub typed_destroy: String,
    pub typed_warnings: String,
    cancel_requested: bool,
    progress: Option<ProgressSnapshot>,
    started: Option<Duration>,
    now: Duration,
    pace: Option<Pace>,
    result: Option<Result<Finished, Stop>>,
}

impl App {
    pub fn new(simulation: bool, disks: Result<Listing, Stop>) -> App {
        let (listing, problem) = match disks {
            Ok(listing) => (listing, None),
            Err(stop) => (
                Listing {
                    source: String::new(),
                    disks: Vec::new(),
                },
                Some(stop.message),
            ),
        };
        App {
            screen: Screen::Source,
            simulation,
            listing,
            chosen: None,
            evidence_folder: String::new(),
            resume_folder: String::new(),
            browser: None,
            listing_pending: false,
            surveying: false,
            problem,
            survey: None,
            typed_serial: String::new(),
            typed_destroy: String::new(),
            typed_warnings: String::new(),
            cancel_requested: false,
            progress: None,
            started: None,
            now: Duration::ZERO,
            pace: None,
            result: None,
        }
    }

    pub fn screen(&self) -> Screen {
        self.screen
    }

    pub fn is_simulation(&self) -> bool {
        self.simulation
    }

    pub fn listing(&self) -> &Listing {
        &self.listing
    }

    pub fn survey(&self) -> Option<&Survey> {
        self.survey.as_ref()
    }

    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    pub fn is_surveying(&self) -> bool {
        self.surveying
    }

    pub fn chosen(&self) -> Option<u32> {
        self.chosen
    }

    pub fn is_listing(&self) -> bool {
        self.listing_pending
    }

    pub fn can_refresh(&self) -> bool {
        !self.listing_pending
            && !self.surveying
            && matches!(
                self.screen,
                Screen::Source | Screen::Destination | Screen::Resume
            )
    }

    pub fn refresh(&mut self) -> bool {
        if !self.can_refresh() {
            return false;
        }
        self.listing_pending = true;
        self.chosen = None;
        self.problem = None;
        true
    }

    pub fn listed(&mut self, result: Result<Listing, Stop>) {
        if !self.listing_pending {
            return;
        }
        self.listing_pending = false;
        match result {
            Ok(listing) => self.listing = listing,
            Err(stop) => {
                self.listing.source.clear();
                self.listing.disks.clear();
                self.problem = Some(stop.message);
            }
        }
    }

    pub fn can_resume(&self) -> bool {
        self.screen == Screen::Source && !self.simulation && !self.listing_pending
    }

    pub fn open_resume(&mut self) {
        if self.can_resume() {
            self.screen = Screen::Resume;
            self.chosen = None;
            self.problem = None;
        }
    }

    pub fn resume_request(&self) -> Option<ResumeRequest> {
        let destination = self.chosen?;
        let folder = self.resume_folder.trim();
        let serial = self.typed_serial.as_str();
        if self.screen != Screen::Resume
            || self.listing_pending
            || !Path::new(folder).is_absolute()
            || serial.trim().is_empty()
            || self.typed_destroy != format!("ERASE {serial}")
        {
            return None;
        }
        Some(ResumeRequest {
            destination,
            folder: folder.to_string(),
            serial: self.typed_serial.clone(),
            destroy: self.typed_destroy.clone(),
            accepted_warnings: Some(self.typed_warnings.clone()).filter(|typed| !typed.is_empty()),
        })
    }

    pub fn start_resume(&mut self) -> Option<ResumeRequest> {
        let request = self.resume_request()?;
        self.browser = None;
        self.screen = Screen::Progress;
        Some(request)
    }

    pub fn browser(&self) -> Option<&Browser> {
        self.browser.as_ref()
    }

    pub fn browse(&mut self, field: Field) {
        let start = match field {
            Field::Evidence => &self.evidence_folder,
            Field::ResumeFolder => &self.resume_folder,
        };
        self.browser = Some(Browser::open(field, start));
    }

    pub fn browse_into(&mut self, folder: PathBuf) {
        if let Some(browser) = &mut self.browser {
            browser.go(Some(folder));
        }
    }

    pub fn browse_up(&mut self) {
        if let Some(browser) = &mut self.browser {
            browser.up();
        }
    }

    pub fn browse_take(&mut self) {
        let Some(browser) = self.browser.take() else {
            return;
        };
        let Some(folder) = browser.at else {
            return;
        };
        let text = folder.display().to_string();
        match browser.field {
            Field::Evidence => self.evidence_folder = text,
            Field::ResumeFolder => self.resume_folder = text,
        }
    }

    pub fn browse_close(&mut self) {
        self.browser = None;
    }

    pub fn choose(&mut self, destination: u32) {
        let listed = self
            .listing
            .disks
            .iter()
            .any(|disk| disk.index == destination);
        let choosing = matches!(self.screen, Screen::Destination | Screen::Resume);
        if choosing && !self.surveying && !self.listing_pending && listed {
            self.chosen = Some(destination);
            self.problem = None;
        }
    }

    pub fn choice(&self) -> Option<Choice> {
        let destination = self.chosen?;
        let evidence = if self.simulation {
            None
        } else {
            let folder = self.evidence_folder.trim();
            if !std::path::Path::new(folder).is_absolute() {
                return None;
            }
            Some(folder.to_string())
        };
        Some(Choice {
            destination,
            evidence,
        })
    }

    pub fn has_warnings(&self) -> bool {
        self.survey.as_ref().is_some_and(|survey| {
            survey
                .findings
                .iter()
                .any(|finding| finding.severity == graft_core::policy::Severity::Warning)
        })
    }

    pub fn can_next(&self) -> bool {
        match self.screen {
            Screen::Source => !self.listing_pending && !self.listing.disks.is_empty(),
            Screen::Destination => {
                !self.surveying && !self.listing_pending && self.choice().is_some()
            }
            Screen::Plan => true,
            Screen::Refusals => self.survey.as_ref().is_some_and(|survey| survey.allowed),
            Screen::Confirmation | Screen::Progress | Screen::Verdict | Screen::Resume => false,
        }
    }

    pub fn advance(&mut self) -> Option<Choice> {
        if !self.can_next() {
            return None;
        }
        self.screen = match self.screen {
            Screen::Source => {
                self.browser = None;
                Screen::Destination
            }
            Screen::Destination => {
                self.browser = None;
                self.surveying = true;
                self.problem = None;
                return self.choice();
            }
            Screen::Plan => Screen::Refusals,
            Screen::Refusals => Screen::Confirmation,
            other => other,
        };
        None
    }

    pub fn surveyed(&mut self, result: Result<Survey, Stop>) {
        if !self.surveying {
            return;
        }
        self.surveying = false;
        match result {
            Ok(survey) => {
                self.survey = Some(survey);
                self.screen = Screen::Plan;
            }
            Err(stop) => self.problem = Some(stop.message),
        }
    }

    pub fn can_back(&self) -> bool {
        !self.surveying
            && matches!(
                self.screen,
                Screen::Destination
                    | Screen::Plan
                    | Screen::Refusals
                    | Screen::Confirmation
                    | Screen::Resume
            )
    }

    pub fn back(&mut self) {
        if !self.can_back() {
            return;
        }
        self.browser = None;
        if matches!(self.screen, Screen::Confirmation | Screen::Resume) {
            self.typed_serial.clear();
            self.typed_destroy.clear();
            self.typed_warnings.clear();
        }
        self.screen = match self.screen {
            Screen::Destination | Screen::Resume => Screen::Source,
            Screen::Plan => {
                self.survey = None;
                Screen::Destination
            }
            Screen::Refusals => Screen::Plan,
            Screen::Confirmation => Screen::Refusals,
            other => other,
        };
    }

    pub fn confirmation(&self) -> Option<Confirmation> {
        let survey = self.survey.as_ref()?;
        let serial = survey.destination_serial.as_str();
        if self.screen != Screen::Confirmation || !survey.allowed || serial.trim().is_empty() {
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
            choice: survey.choice.clone(),
            seed: survey.seed.clone(),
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

    pub fn tick(&mut self, now: Duration) {
        if self.screen == Screen::Progress {
            self.started.get_or_insert(now);
            self.now = now;
        }
    }

    pub fn update_progress(&mut self, snapshot: ProgressSnapshot) {
        if self.screen != Screen::Progress {
            return;
        }
        self.progress = Some(snapshot);
        if self.pace.map(|pace| pace.phase) != Some(snapshot.phase) {
            self.pace = done_in_phase(&snapshot).map(|done| Pace {
                phase: snapshot.phase,
                since: self.now,
                done,
            });
        }
    }

    pub fn elapsed(&self) -> Option<Duration> {
        self.started.map(|started| self.now.saturating_sub(started))
    }

    pub fn time_left(&self) -> Option<Duration> {
        let pace = self.pace?;
        let progress = self.progress?;
        let done = done_in_phase(&progress)?;
        let gained = done.saturating_sub(pace.done);
        let spent = self.now.saturating_sub(pace.since);
        let too_little = gained.saturating_mul(ESTIMATE_SHARE) < progress.total_bytes;
        if spent < ESTIMATE_AFTER || gained == 0 || too_little || done >= progress.total_bytes {
            return None;
        }
        let left = (progress.total_bytes - done) as f64 / gained as f64;
        Some(spent.mul_f64(left))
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

    pub fn bar(&self) -> Option<f32> {
        match self.progress.map(|progress| progress.phase) {
            Some(Phase::BootConfig | Phase::Report | Phase::Done) => None,
            _ => Some(self.fraction().min(BAR_CEILING)),
        }
    }

    pub fn step(&self) -> u8 {
        match self.progress.map(|progress| progress.phase) {
            None
            | Some(Phase::Preflight)
            | Some(Phase::Plan)
            | Some(Phase::Confirm)
            | Some(Phase::Snapshot)
            | Some(Phase::LockDestination)
            | Some(Phase::PartitionTable) => 1,
            Some(Phase::Copy) | Some(Phase::Flush) => 2,
            Some(Phase::Verify) => 3,
            Some(Phase::BootConfig) => 4,
            Some(Phase::Report) | Some(Phase::Done) => STEPS,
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

    pub fn finish(&mut self, result: Result<Finished, Stop>) {
        if self.screen == Screen::Progress {
            self.result = Some(result);
            self.screen = Screen::Verdict;
        }
    }

    pub fn result(&self) -> Option<&Result<Finished, Stop>> {
        self.result.as_ref()
    }

    pub fn is_success(&self) -> bool {
        matches!(&self.result, Some(Ok(finished)) if finished.is_success())
    }

    pub fn is_incomplete(&self) -> bool {
        matches!(&self.result, Some(Ok(finished)) if !finished.is_success()
            && matches!(finished.verdict, Verdict::Pass | Verdict::Incomplete))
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
            Err(stop) if stop.code == EXIT_REFUSED => "REFUSED: the run was not allowed",
            Err(_) => "STOPPED: the run ended with an error",
        };
        Some(text)
    }
}
