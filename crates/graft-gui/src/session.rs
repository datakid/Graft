use std::path::PathBuf;

use graft_cli::{
    decide, destination_for, plan_for, platform, record_accepted_warnings, seed_from, source_for,
    warnings_accepted, Options, RUN_LOCK,
};
use graft_core::layout::LayoutPlan;
use graft_engine::device::CancelToken;
use graft_engine::evidence::{run_id_at, Evidence};
use graft_engine::mock::MockDevice;
use graft_engine::runner::{write_full_environment, RunConfig};
use graft_engine::Progress;

use crate::state::{Confirmation, Finished, Survey};

pub trait Session: Send + Sync {
    fn survey(&self) -> Result<Survey, String>;

    fn run(
        &self,
        confirmation: &Confirmation,
        cancel: &CancelToken,
        progress: &Progress,
    ) -> Result<Finished, String>;
}

#[derive(Debug, Clone)]
pub struct SimulatedSession {
    evidence_root: PathBuf,
}

impl SimulatedSession {
    pub fn new(evidence_root: PathBuf) -> SimulatedSession {
        SimulatedSession { evidence_root }
    }

    fn options() -> Options {
        Options {
            command: "run".to_string(),
            source: None,
            destination: None,
            confirm_serial: None,
            confirm_destroy: None,
            evidence: None,
            journal: None,
            seed: None,
            accept_warnings: None,
        }
    }

    fn plan() -> Result<LayoutPlan, String> {
        plan_for(&SimulatedSession::options())
    }
}

impl Session for SimulatedSession {
    fn survey(&self) -> Result<Survey, String> {
        let options = SimulatedSession::options();
        let source = source_for(&options);
        let destination = destination_for(&options);
        let plan = SimulatedSession::plan()?;
        let decision = decide(&options);
        let mut source_text = format!("{}\n", source.disk.describe());
        for partition in &source.partitions {
            source_text.push_str(&format!(
                "partition {}  {}  {}\n",
                partition.index,
                partition.kind.as_str(),
                partition.name
            ));
        }
        Ok(Survey {
            source: source_text,
            destination: format!("{}\n", destination.describe()),
            destination_serial: destination.serial.clone(),
            plan: plan.render_text(),
            findings: decision.findings,
            allowed: decision.allowed,
        })
    }

    fn run(
        &self,
        confirmation: &Confirmation,
        cancel: &CancelToken,
        progress: &Progress,
    ) -> Result<Finished, String> {
        let options = SimulatedSession::options();
        let source_facts = source_for(&options);
        let destination_facts = destination_for(&options);
        let plan = SimulatedSession::plan()?;
        let decision = decide(&options);
        if !decision.allowed {
            return Err("refused: the checks do not allow this run".to_string());
        }
        warnings_accepted(
            &decision,
            confirmation.accepted_warnings.as_deref(),
            &destination_facts.serial,
        )
        .map_err(|message| format!("refused: {message}"))?;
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
        std::fs::create_dir_all(&self.evidence_root)
            .map_err(|error| format!("evidence directory unusable: {error}"))?;
        let _run_lock = platform::acquire_run_lock(&self.evidence_root.join(RUN_LOCK))
            .map_err(|error| error.to_string())?;
        let started = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_secs());
        let store =
            Evidence::create_new(&self.evidence_root, &run_id_at(started, std::process::id()))
                .map_err(|error| format!("evidence directory unusable: {error}"))?;
        record_accepted_warnings(
            &store,
            &decision,
            confirmation
                .accepted_warnings
                .as_deref()
                .unwrap_or_default(),
        )
        .map_err(|error| format!("warnings not recorded: {error}"))?;
        let config = RunConfig {
            run_id: store.run_id().to_string(),
            typed_serial: confirmation.serial.clone(),
            confirm_destroy: confirmation.destroy.clone(),
            chunk_bytes: graft_engine::CHUNK_BYTES,
            seed: seed_from(&options.seed),
            evidence_dir: Some(self.evidence_root.clone()),
            failpoint: None,
            windows_build: source_facts.windows_build,
            destination_model: destination_facts.model.clone(),
            progress: progress.clone(),
        };
        let report = graft_engine::run(
            &plan,
            &mut source,
            &mut destination,
            &config,
            Some(cancel),
            Some(&store),
            None,
        )
        .map_err(|error| error.to_string())?;
        write_full_environment(
            &store,
            &source_facts.disk,
            &destination_facts,
            config.windows_build,
            report.verdict,
        )
        .map_err(|error| format!("environment.txt not written: {error}"))?;
        Ok(Finished {
            verdict: report.verdict,
            segments_total: report.outcome.segments_total,
            segments_verified: report.outcome.segments_verified,
            mismatches: report.outcome.mismatches.len(),
            report: report.outcome.render_text(),
            evidence: report.evidence_root,
        })
    }
}
