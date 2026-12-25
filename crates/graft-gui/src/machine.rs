use graft_cli::windows::{machine_facts, run_on_this_machine};
use graft_cli::Stop;
use graft_engine::device::CancelToken;
use graft_engine::Progress;
use graft_winf::{cancel_on_interrupt, enumerate_disk_facts, is_elevated, read_source_facts};

use crate::request::{
    listing, new_seed, run_options, settle, source_disk, survey_from, survey_options,
};
use crate::session::Session;
use crate::state::{Choice, Confirmation, Finished, Listing, Survey};

#[derive(Debug, Clone, Default)]
pub struct MachineSession {
    source: Option<u32>,
}

impl MachineSession {
    pub fn with_source(source: u32) -> MachineSession {
        MachineSession {
            source: Some(source),
        }
    }
}

impl Session for MachineSession {
    fn is_simulation(&self) -> bool {
        false
    }

    fn disks(&self) -> Result<Listing, Stop> {
        let failed = |error: &dyn std::fmt::Display| Stop::refused(format!("refused: {error}"));
        if !is_elevated().map_err(|error| failed(&error))? {
            return Err(Stop::refused(
                "refused: run GRAFT from an administrator prompt",
            ));
        }
        let disks = enumerate_disk_facts().map_err(|error| failed(&error))?;
        let index = source_disk(self.source, &disks)?;
        #[cfg(not(feature = "probe-vhd"))]
        let source = read_source_facts(index).map_err(|error| failed(&error))?;
        #[cfg(feature = "probe-vhd")]
        let source = match std::env::var("GRAFT_LIVE_SOURCE_ROOT") {
            Ok(root) => graft_winf::read_vhd_source_facts(index, &root),
            Err(_) => read_source_facts(index),
        }
        .map_err(|error| failed(&error))?;
        Ok(listing(&source, &disks))
    }

    fn survey(&self, choice: &Choice) -> Result<Survey, Stop> {
        let seed = new_seed()?;
        let (source, destination) = machine_facts(&survey_options(self.source, choice, &seed))?;
        Ok(survey_from(
            self.source,
            choice,
            seed,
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
        let run = run_on_this_machine(&run_options(self.source, confirmation), cancel, progress)?;
        settle(
            run.done,
            &run.source.disk,
            &run.destination,
            run.source.windows_build,
        )
    }

    fn cancel_token(&self) -> CancelToken {
        cancel_on_interrupt().unwrap_or_default()
    }
}
