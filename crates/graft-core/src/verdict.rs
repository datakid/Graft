use crate::error::GraftError;
use crate::policy::{Decision, Finding};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BootCheck {
    NotRun,
    BootLoaderPresent,
    BootEntryWritten,
    BcdReferencesDestination,
    Unverified,
    Failed,
}

impl BootCheck {
    pub fn as_str(&self) -> &'static str {
        match self {
            BootCheck::NotRun => "NOT-RUN",
            BootCheck::BootLoaderPresent => "BOOT-LOADER-PRESENT",
            BootCheck::BootEntryWritten => "BOOT-ENTRY-WRITTEN",
            BootCheck::BcdReferencesDestination => "BCD-REFERENCES-DESTINATION",
            BootCheck::Unverified => "BOOT-CONFIG-UNVERIFIED",
            BootCheck::Failed => "BOOT-CONFIG-FAILED",
        }
    }

    pub fn satisfied(&self) -> bool {
        matches!(
            self,
            BootCheck::BootLoaderPresent
                | BootCheck::BootEntryWritten
                | BootCheck::BcdReferencesDestination
        )
    }

    pub fn required_for_pass(&self) -> bool {
        matches!(self, BootCheck::BcdReferencesDestination)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Pass,
    Fail,
    Aborted,
    Refused,
    Incomplete,
}

impl Verdict {
    pub fn as_str(&self) -> &'static str {
        match self {
            Verdict::Pass => "PASS",
            Verdict::Fail => "FAIL",
            Verdict::Aborted => "ABORTED",
            Verdict::Refused => "REFUSED",
            Verdict::Incomplete => "INCOMPLETE",
        }
    }

    pub fn exit_code(&self) -> i32 {
        match self {
            Verdict::Pass => 0,
            Verdict::Fail => 1,
            Verdict::Refused => 2,
            Verdict::Aborted | Verdict::Incomplete => 3,
        }
    }

    pub fn is_success(&self) -> bool {
        matches!(self, Verdict::Pass)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mismatch {
    pub partition: u32,
    pub offset: u64,
    pub len: u64,
    pub source_digest: String,
    pub destination_digest: String,
}

#[derive(Debug, Clone)]
pub struct RunOutcome {
    pub segments_total: u64,
    pub segments_verified: u64,
    pub mismatches: Vec<Mismatch>,
    pub boot_checks: Vec<(BootCheck, String)>,
    pub copy_millis: u64,
    pub verify_millis: u64,
    pub bytes_written: u64,
    pub bytes_verified: u64,
}

impl Default for RunOutcome {
    fn default() -> RunOutcome {
        RunOutcome {
            segments_total: 0,
            segments_verified: 0,
            mismatches: Vec::new(),
            boot_checks: Vec::new(),
            copy_millis: 0,
            verify_millis: 0,
            bytes_written: 0,
            bytes_verified: 0,
        }
    }
}

impl RunOutcome {
    pub fn verdict(&self) -> Verdict {
        if !self.mismatches.is_empty() {
            return Verdict::Fail;
        }
        if self.segments_total == 0 {
            return Verdict::Aborted;
        }
        if self.segments_verified < self.segments_total {
            return Verdict::Aborted;
        }
        if self
            .boot_checks
            .iter()
            .any(|(check, _)| *check == BootCheck::Failed)
        {
            return Verdict::Fail;
        }
        if self
            .boot_checks
            .iter()
            .any(|(check, _)| *check == BootCheck::Unverified || *check == BootCheck::NotRun)
        {
            return Verdict::Incomplete;
        }
        let proven_destination = self
            .boot_checks
            .iter()
            .any(|(check, _)| *check == BootCheck::BcdReferencesDestination);
        let proven_loader = self
            .boot_checks
            .iter()
            .any(|(check, _)| *check == BootCheck::BootLoaderPresent);
        if proven_destination
            && proven_loader
            && self.boot_checks.iter().all(|(check, _)| check.satisfied())
        {
            Verdict::Pass
        } else {
            Verdict::Incomplete
        }
    }

    pub fn render_text(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "verdict                {}\n",
            self.verdict().as_str()
        ));
        out.push_str(&format!("segments total         {}\n", self.segments_total));
        out.push_str(&format!(
            "segments verified      {}\n",
            self.segments_verified
        ));
        out.push_str(&format!(
            "segments mismatched    {}\n",
            self.mismatches.len()
        ));
        out.push_str(&format!("bytes written          {}\n", self.bytes_written));
        out.push_str(&format!("bytes verified         {}\n", self.bytes_verified));
        out.push_str(&format!("copy duration          {} ms\n", self.copy_millis));
        out.push_str(&format!(
            "verify duration        {} ms\n",
            self.verify_millis
        ));
        if !self.boot_checks.is_empty() {
            out.push_str("boot checks\n");
            for (check, detail) in &self.boot_checks {
                if detail.is_empty() {
                    out.push_str(&format!("  {}\n", check.as_str()));
                } else {
                    out.push_str(&format!("  {} — {}\n", check.as_str(), detail));
                }
            }
        }
        if let Some(first) = self.mismatches.first() {
            out.push_str(&format!(
                "first mismatch         partition {} offset {} length {} source {} destination {}\n",
                first.partition, first.offset, first.len, first.source_digest, first.destination_digest
            ));
        }
        out
    }
}

pub fn refusal_outcome(decision: &Decision) -> GraftError {
    let codes: Vec<String> = decision
        .findings
        .iter()
        .map(|finding: &Finding| finding.code.as_str().to_string())
        .collect();
    GraftError::Refused(codes)
}
