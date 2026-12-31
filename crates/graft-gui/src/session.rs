use std::path::PathBuf;

use graft_cli::{demo_source, destination_for, preflight, transfer, Machine, Options, Stop};
use graft_core::facts::{DiskFacts, SourceFacts};
use graft_engine::device::CancelToken;
use graft_engine::mock::MockDevice;
use graft_engine::Progress;

use crate::request::{listing, new_seed, run_options, settle, survey_from};
use crate::state::{Choice, Confirmation, Finished, Listing, ResumeRequest, Survey};

pub trait Session: Send + Sync {
    fn is_simulation(&self) -> bool;

    fn disks(&self) -> Result<Listing, Stop>;

    fn survey(&self, choice: &Choice) -> Result<Survey, Stop>;

    fn run(
        &self,
        confirmation: &Confirmation,
        cancel: &CancelToken,
        progress: &Progress,
    ) -> Result<Finished, Stop>;

    fn resume(
        &self,
        _request: &ResumeRequest,
        _cancel: &CancelToken,
        _progress: &Progress,
    ) -> Result<Finished, Stop> {
        Err(Stop::refused(
            "refused: there is nothing to resume on practice disks",
        ))
    }

    fn cancel_token(&self) -> CancelToken {
        CancelToken::new()
    }
}

#[cfg(windows)]
pub fn default_session() -> Result<std::sync::Arc<dyn Session>, Stop> {
    Ok(std::sync::Arc::new(
        crate::machine::MachineSession::default(),
    ))
}

#[cfg(not(windows))]
pub fn default_session() -> Result<std::sync::Arc<dyn Session>, Stop> {
    let evidence = std::env::temp_dir().join("graft-gui-simulation");
    Ok(std::sync::Arc::new(SimulatedSession::new(evidence)))
}

#[derive(Debug, Clone)]
pub struct SimulatedSession {
    evidence_root: PathBuf,
}

impl SimulatedSession {
    pub fn new(evidence_root: PathBuf) -> SimulatedSession {
        SimulatedSession { evidence_root }
    }

    fn facts() -> (SourceFacts, DiskFacts) {
        let demo = Options {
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
        let mut source = demo_source();
        for volume in &mut source.disk.volumes {
            volume.mount_point = None;
        }
        (source, destination_for(&demo))
    }
}

impl Session for SimulatedSession {
    fn is_simulation(&self) -> bool {
        true
    }

    fn disks(&self) -> Result<Listing, Stop> {
        let (source, destination) = SimulatedSession::facts();
        Ok(listing(&source, &[source.disk.clone(), destination]))
    }

    fn survey(&self, choice: &Choice) -> Result<Survey, Stop> {
        let (source, destination) = SimulatedSession::facts();
        if choice.destination != destination.index {
            return Err(Stop::refused(format!(
                "refused: there is no disk {}",
                choice.destination
            )));
        }
        Ok(survey_from(
            None,
            choice,
            new_seed()?,
            &source,
            &destination,
        ))
    }

    fn run(
        &self,
        confirmation: &Confirmation,
        cancel: &CancelToken,
        progress: &Progress,
    ) -> Result<Finished, Stop> {
        let (source_facts, destination_facts) = SimulatedSession::facts();
        let mut options = run_options(None, confirmation);
        options.evidence = Some(self.evidence_root.display().to_string());
        let checked = preflight(&options, &source_facts, &destination_facts)?;
        let plan = &checked.plan;
        let sector = plan.sector_size;
        let mut source = MockDevice::new(
            "source",
            &source_facts.disk.serial,
            (plan.source_last_used_lba + 1) * u64::from(sector),
            sector,
        );
        let mut destination = MockDevice::new(
            "destination",
            &destination_facts.serial,
            plan.destination_sectors * u64::from(sector),
            sector,
        );
        source.fill(0x9A);
        let done = transfer(
            &options,
            &checked,
            &mut Machine {
                source_facts: source_facts.clone(),
                destination_facts: destination_facts.clone(),
                source: &mut source,
                destination: &mut destination,
            },
            cancel,
            progress,
            None,
        )?;
        settle(
            done,
            &source_facts.disk,
            &destination_facts,
            source_facts.windows_build,
        )
    }
}
