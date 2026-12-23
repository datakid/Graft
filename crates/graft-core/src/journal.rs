use crate::error::GraftError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Phase {
    Preflight,
    Plan,
    Confirm,
    Snapshot,
    LockDestination,
    PartitionTable,
    Copy,
    Flush,
    Verify,
    BootConfig,
    Report,
    Done,
}

impl Phase {
    pub const ORDERED: [Phase; 12] = [
        Phase::Preflight,
        Phase::Plan,
        Phase::Confirm,
        Phase::Snapshot,
        Phase::LockDestination,
        Phase::PartitionTable,
        Phase::Copy,
        Phase::Flush,
        Phase::Verify,
        Phase::BootConfig,
        Phase::Report,
        Phase::Done,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            Phase::Preflight => "Preflight",
            Phase::Plan => "Plan",
            Phase::Confirm => "Confirm",
            Phase::Snapshot => "Snapshot",
            Phase::LockDestination => "LockDestination",
            Phase::PartitionTable => "PartitionTable",
            Phase::Copy => "Copy",
            Phase::Flush => "Flush",
            Phase::Verify => "Verify",
            Phase::BootConfig => "BootConfig",
            Phase::Report => "Report",
            Phase::Done => "Done",
        }
    }

    pub fn parse(text: &str) -> Result<Phase, GraftError> {
        Phase::ORDERED
            .iter()
            .copied()
            .find(|phase| phase.as_str() == text)
            .ok_or_else(|| GraftError::JournalCorrupt(format!("unknown phase `{text}`")))
    }

    pub fn is_resumable(&self) -> bool {
        matches!(
            self,
            Phase::Copy | Phase::Flush | Phase::Verify | Phase::Report
        )
    }

    pub fn is_skippable(&self) -> bool {
        matches!(self, Phase::Snapshot)
    }

    pub fn next(&self) -> Option<Phase> {
        let index = Phase::ORDERED.iter().position(|phase| phase == self)?;
        Phase::ORDERED.get(index + 1).copied()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Enter,
    Exit,
    DestinationDestroyed,
    SegmentBoundary,
    Note,
    Failure,
}

impl Event {
    pub fn as_str(&self) -> &'static str {
        match self {
            Event::Enter => "enter",
            Event::Exit => "exit",
            Event::DestinationDestroyed => "destroyed",
            Event::SegmentBoundary => "segment",
            Event::Note => "note",
            Event::Failure => "failure",
        }
    }

    pub fn parse(text: &str) -> Result<Event, GraftError> {
        match text {
            "enter" => Ok(Event::Enter),
            "exit" => Ok(Event::Exit),
            "destroyed" => Ok(Event::DestinationDestroyed),
            "segment" => Ok(Event::SegmentBoundary),
            "note" => Ok(Event::Note),
            "failure" => Ok(Event::Failure),
            other => Err(GraftError::JournalCorrupt(format!(
                "unknown event `{other}`"
            ))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalEntry {
    pub seq: u64,
    pub phase: Phase,
    pub event: Event,
    pub detail: String,
}

fn one_line(detail: &str) -> String {
    detail.replace(['\r', '\n'], " ")
}

impl JournalEntry {
    pub fn new(seq: u64, phase: Phase, event: Event, detail: impl Into<String>) -> JournalEntry {
        JournalEntry {
            seq,
            phase,
            event,
            detail: one_line(&detail.into()),
        }
    }

    pub fn encode(&self) -> String {
        format!(
            "{}\t{}\t{}\t{}\n",
            self.seq,
            self.phase.as_str(),
            self.event.as_str(),
            one_line(&self.detail)
        )
    }

    pub fn decode(line: &str) -> Result<JournalEntry, GraftError> {
        let fields: Vec<&str> = line.trim_end_matches('\n').splitn(4, '\t').collect();
        if fields.len() != 4 {
            return Err(GraftError::JournalCorrupt(format!(
                "malformed line `{line}`"
            )));
        }
        let seq = crate::manifest::canonical_decimal(fields[0])
            .then(|| fields[0].parse::<u64>().ok())
            .flatten()
            .ok_or_else(|| GraftError::JournalCorrupt(format!("bad sequence `{}`", fields[0])))?;
        let phase = Phase::parse(fields[1])?;
        let event = Event::parse(fields[2])?;
        Ok(JournalEntry {
            seq,
            phase,
            event,
            detail: fields[3].to_string(),
        })
    }
}

fn omitted_phase(from: Phase, to: Phase) -> Option<Phase> {
    let start = Phase::ORDERED.iter().position(|phase| *phase == from)?;
    let end = Phase::ORDERED.iter().position(|phase| *phase == to)?;
    if end <= start {
        return Some(from);
    }
    Phase::ORDERED[start + 1..end]
        .iter()
        .copied()
        .find(|phase| !phase.is_skippable())
}

#[derive(Debug, Clone, Default)]
pub struct Journal {
    entries: Vec<JournalEntry>,
    next_seq: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalState {
    pub last_completed_phase: Phase,
    pub interrupted_phase: Option<Phase>,
    pub destroyed: bool,
    pub complete: bool,
    pub resume_allowed: bool,
}

impl Journal {
    pub fn new() -> Journal {
        Journal {
            entries: Vec::new(),
            next_seq: 0,
        }
    }

    pub fn entries(&self) -> &[JournalEntry] {
        &self.entries
    }

    pub fn append(
        &mut self,
        phase: Phase,
        event: Event,
        detail: impl Into<String>,
    ) -> JournalEntry {
        let entry = JournalEntry::new(self.next_seq, phase, event, detail);
        self.next_seq += 1;
        self.entries.push(entry.clone());
        entry
    }

    pub fn parse(text: &str) -> Result<Journal, GraftError> {
        if !text.is_empty() && !text.ends_with('\n') {
            return Err(GraftError::JournalCorrupt(
                "unterminated final line".to_string(),
            ));
        }
        let mut journal = Journal::new();
        let mut expected = 0u64;
        for line in text.lines() {
            if line.trim().is_empty() {
                continue;
            }
            let entry = JournalEntry::decode(line)?;
            if entry.seq != expected {
                return Err(GraftError::JournalCorrupt(format!(
                    "sequence gap: expected {expected}, found {}",
                    entry.seq
                )));
            }
            expected += 1;
            journal.entries.push(entry);
        }
        journal.next_seq = expected;
        Ok(journal)
    }

    pub fn render(&self) -> String {
        self.entries.iter().map(|entry| entry.encode()).collect()
    }

    pub fn state(&self) -> Result<JournalState, GraftError> {
        let mut entered: Option<Phase> = None;
        let mut last_completed = Phase::Preflight;
        let mut completed_any = false;
        let mut destroyed = false;
        let mut complete = false;
        for entry in &self.entries {
            match entry.event {
                Event::Enter => {
                    if entered.is_some() {
                        return Err(GraftError::JournalCorrupt(format!(
                            "phase {} entered while {} was open",
                            entry.phase.as_str(),
                            entered.map(|phase| phase.as_str()).unwrap_or("none")
                        )));
                    }
                    if completed_any {
                        if entry.phase <= last_completed {
                            return Err(GraftError::JournalCorrupt(format!(
                                "phase {} entered after {}",
                                entry.phase.as_str(),
                                last_completed.as_str()
                            )));
                        }
                        if let Some(gap) = omitted_phase(last_completed, entry.phase) {
                            return Err(GraftError::JournalCorrupt(format!(
                                "phase {} skipped between {} and {}",
                                gap.as_str(),
                                last_completed.as_str(),
                                entry.phase.as_str()
                            )));
                        }
                    }
                    entered = Some(entry.phase);
                }
                Event::Exit => {
                    match entered {
                        Some(open) if open == entry.phase => {}
                        Some(open) => {
                            return Err(GraftError::JournalCorrupt(format!(
                                "phase {} exited while {} was open",
                                entry.phase.as_str(),
                                open.as_str()
                            )))
                        }
                        None => {
                            return Err(GraftError::JournalCorrupt(format!(
                                "phase {} exited without entering",
                                entry.phase.as_str()
                            )))
                        }
                    }
                    entered = None;
                    last_completed = entry.phase;
                    completed_any = true;
                    if entry.phase == Phase::Done {
                        complete = true;
                    }
                }
                Event::DestinationDestroyed => destroyed = true,
                _ => {}
            }
        }
        let interrupted_phase = entered;
        let resume_allowed = match interrupted_phase {
            None => false,
            Some(phase) => phase.is_resumable(),
        };
        Ok(JournalState {
            last_completed_phase: last_completed,
            interrupted_phase,
            destroyed,
            complete,
            resume_allowed,
        })
    }
}
