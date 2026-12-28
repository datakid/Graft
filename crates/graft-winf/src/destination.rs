use crate::parse::VolumeExtent;
use graft_core::facts::PartitionKind;
use graft_core::guid::Guid;
use graft_core::layout::LayoutPlan;
use std::io;
use std::time::{Duration, Instant};

use crate::assemble::ERROR_NOT_READY;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlannedVolume {
    pub offset_bytes: u64,
    pub unique_guid: Guid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlannedVolumes {
    pub esp: PlannedVolume,
    pub windows: PlannedVolume,
}

fn planned(plan: &LayoutPlan, kind: PartitionKind) -> Result<PlannedVolume, String> {
    let found: Vec<_> = plan
        .partitions
        .iter()
        .filter(|partition| partition.kind == kind)
        .collect();
    let [partition] = found[..] else {
        return Err(format!(
            "the plan has {} partitions of kind {} where one is needed",
            found.len(),
            kind.as_str()
        ));
    };
    let offset_bytes = partition
        .first_lba
        .checked_mul(u64::from(plan.sector_size))
        .ok_or_else(|| format!("the {} partition starts past the end of u64", kind.as_str()))?;
    Ok(PlannedVolume {
        offset_bytes,
        unique_guid: partition.new_unique_guid,
    })
}

pub fn planned_volumes(plan: &LayoutPlan) -> Result<PlannedVolumes, String> {
    Ok(PlannedVolumes {
        esp: planned(plan, PartitionKind::Esp)?,
        windows: planned(plan, PartitionKind::Windows)?,
    })
}

pub fn volume_at(
    volumes: &[(String, Vec<VolumeExtent>)],
    disk_number: u32,
    offset_bytes: u64,
) -> Result<Option<&str>, String> {
    let mut found = volumes.iter().filter(|(_, extents)| {
        matches!(
            extents[..],
            [extent] if extent.disk_number == disk_number && extent.offset_bytes == offset_bytes
        )
    });
    let first = found.next().map(|(path, _)| path.as_str());
    if found.next().is_some() {
        return Err(format!(
            "two volumes start at byte {offset_bytes} of disk {disk_number}"
        ));
    }
    Ok(first)
}

pub fn ask_while_not_ready(
    timeout: Duration,
    pause: Duration,
    mut ask: impl FnMut() -> io::Result<()>,
) -> io::Result<()> {
    let start = Instant::now();
    loop {
        match ask() {
            Err(error)
                if error.raw_os_error() == Some(ERROR_NOT_READY as i32)
                    && start.elapsed() < timeout =>
            {
                std::thread::sleep(pause);
            }
            answer => return answer,
        }
    }
}

pub fn run_again_if_not_ready<T, E>(
    mut run: impl FnMut() -> Result<T, E>,
    succeeded: impl Fn(&T) -> bool,
    mut waited_for_a_volume: impl FnMut() -> bool,
) -> Result<T, E> {
    let first = run()?;
    if succeeded(&first) || !waited_for_a_volume() {
        return Ok(first);
    }
    run()
}

pub fn free_drive_letters(taken: u32) -> Vec<char> {
    ('D'..='Z')
        .rev()
        .filter(|letter| taken & (1 << (u32::from(*letter) - u32::from('A'))) == 0)
        .collect()
}
