use std::path::Path;

use graft_cli::windows::{machine_facts, resume_on_this_machine, run_on_this_machine};
use graft_cli::{resume_lock_path, resume_preflight, take_warnings, ResumeChecked, Stop};
use graft_engine::device::CancelToken;
use graft_engine::Progress;
use graft_winf::{
    auto_mount_enabled, cancel_on_interrupt, enumerate_disk_facts, is_elevated, read_source_facts,
};

use crate::request::{
    listing, new_seed, resume_options, resumed, run_folders, run_options, settle, source_disk,
    survey_from, survey_options, with_warnings, JOURNAL,
};
use crate::session::Session;
use crate::state::{Choice, Confirmation, Finished, Listing, ResumeRequest, Survey};

#[derive(Debug, Clone, Default)]
pub struct MachineSession {
    source: Option<u32>,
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
        let source = read_source_facts(index).map_err(|error| failed(&error))?;
        Ok(listing(&source, &disks))
    }

    fn survey(&self, choice: &Choice) -> Result<Survey, Stop> {
        let seed = new_seed()?;
        let _ = take_warnings();
        let (source, destination) = machine_facts(&survey_options(self.source, choice, &seed))?;
        let survey = survey_from(self.source, choice, seed, &source, &destination)
            .with_automount(auto_mount_enabled())?;
        Ok(survey.noting(take_warnings()))
    }

    fn run(
        &self,
        confirmation: &Confirmation,
        cancel: &CancelToken,
        progress: &Progress,
    ) -> Result<Finished, Stop> {
        let _ = take_warnings();
        let options = run_options(self.source, confirmation);
        let result = run_on_this_machine(&options, cancel, progress).and_then(|run| {
            settle(
                run.done,
                &run.source.disk,
                &run.destination,
                run.source.windows_build,
            )
        });
        with_warnings(result, take_warnings())
    }

    fn resume(
        &self,
        request: &ResumeRequest,
        cancel: &CancelToken,
        progress: &Progress,
    ) -> Result<Finished, Stop> {
        let options = resume_options(self.source, request);
        let (source, destination) = machine_facts(&options)?;
        let checked = resume_preflight(&options, &source, &destination)?;
        let folder = Path::new(&request.folder);
        let journal = folder.join(JOURNAL);
        let lock = resume_lock_path(&journal);
        let root = lock.parent().unwrap_or(folder);
        let before = run_folders(root);
        let _ = take_warnings();
        let result = resume_on_this_machine(&options, cancel, progress).and_then(|code| {
            let record = match checked {
                ResumeChecked::Complete => Some(folder.to_path_buf()),
                ResumeChecked::Ready(_) => run_folders(root).difference(&before).max().cloned(),
            };
            resumed(record.as_deref(), code)
        });
        with_warnings(result, take_warnings())
    }

    fn cancel_token(&self) -> CancelToken {
        cancel_on_interrupt().unwrap_or_default()
    }
}
