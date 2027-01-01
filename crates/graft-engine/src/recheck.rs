use crate::device::BlockDevice;
use crate::runner::{check_boot_configuration, check_table_regions, table_regions};
use graft_core::facts::PartitionKind;
use graft_core::layout::{LayoutPlan, TargetAction, TargetPartition};
use graft_core::manifest::{digest_bytes, Manifest};
use graft_core::verdict::BootCheck;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Holds,
    Partly,
    Fails,
    NotMade,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub name: &'static str,
    pub outcome: Outcome,
    pub detail: String,
}

impl Check {
    fn new(name: &'static str, outcome: Outcome, detail: impl Into<String>) -> Check {
        Check {
            name,
            outcome,
            detail: detail.into(),
        }
    }
}

pub const TABLE: &str = "partition table";
pub const LOADER: &str = "boot loader";
pub const MANIFEST: &str = "manifest";
pub const CONTENT: &str = "content";
const HIDDEN_ATTRIBUTE: u64 = 1 << 62;

pub fn recheck<D: BlockDevice>(
    destination: &mut D,
    plan: &LayoutPlan,
    manifest: &Manifest,
    chunk_bytes: u64,
) -> Vec<Check> {
    vec![
        table_check(destination, plan),
        loader_check(destination, plan),
        manifest_check(plan, manifest, chunk_bytes),
        content_check(destination, plan, manifest, chunk_bytes),
    ]
}

fn table_check<D: BlockDevice>(destination: &mut D, plan: &LayoutPlan) -> Check {
    let expected = match table_regions(plan) {
        Ok(regions) => regions,
        Err(error) => return Check::new(TABLE, Outcome::NotMade, error.to_string()),
    };
    let mut found = Vec::with_capacity(expected.len());
    for region in &expected {
        let mut buffer = vec![0u8; region.bytes.len()];
        if let Err(error) = destination.read_at(region.offset, &mut buffer) {
            return Check::new(
                TABLE,
                Outcome::NotMade,
                format!("{} unreadable: {error}", region.name),
            );
        }
        found.push(buffer);
    }
    if check_table_regions(plan, &expected, &found).is_empty() {
        return Check::new(TABLE, Outcome::Holds, "matches plan.json");
    }
    let differing: Vec<&str> = expected
        .iter()
        .zip(&found)
        .filter(|(region, bytes)| region.bytes != **bytes)
        .map(|(region, _)| region.name)
        .collect();
    Check::new(
        TABLE,
        Outcome::Fails,
        format!("differs from plan.json: {}", differing.join(", ")),
    )
}

fn loader_check<D: BlockDevice>(destination: &mut D, plan: &LayoutPlan) -> Check {
    match check_boot_configuration(destination, plan) {
        Ok(checks) => match checks.into_iter().next() {
            Some((BootCheck::BootLoaderPresent, detail)) => {
                Check::new(LOADER, Outcome::Holds, detail)
            }
            Some((BootCheck::Failed, detail)) => Check::new(LOADER, Outcome::Fails, detail),
            Some((_, detail)) => Check::new(LOADER, Outcome::NotMade, detail),
            None => Check::new(LOADER, Outcome::NotMade, "no result"),
        },
        Err(error) => Check::new(LOADER, Outcome::NotMade, error.to_string()),
    }
}

fn copied(plan: &LayoutPlan) -> impl Iterator<Item = &TargetPartition> {
    plan.partitions
        .iter()
        .filter(|target| target.action == TargetAction::Copy)
}

fn planned(plan: &LayoutPlan, target: &TargetPartition, chunk_bytes: u64) -> Vec<(u64, u64)> {
    let base = target.first_lba * plan.sector_size as u64;
    plan.segments_for(target, chunk_bytes)
        .into_iter()
        .map(|(offset, len)| (base + offset, len))
        .collect()
}

fn manifest_check(plan: &LayoutPlan, manifest: &Manifest, chunk_bytes: u64) -> Check {
    let mut total = 0usize;
    let mut missing = 0usize;
    for target in copied(plan) {
        for (offset, len) in planned(plan, target, chunk_bytes) {
            total += 1;
            if !manifest.is_complete(target.source_index, offset, len) {
                missing += 1;
            }
        }
    }
    if total == 0 {
        Check::new(MANIFEST, Outcome::NotMade, "the plan copies nothing")
    } else if missing == 0 {
        Check::new(
            MANIFEST,
            Outcome::Holds,
            format!("all {total} planned segments are marked verified"),
        )
    } else {
        Check::new(
            MANIFEST,
            Outcome::Fails,
            format!("{missing} of {total} planned segments are not marked verified"),
        )
    }
}

fn label(target: &TargetPartition) -> String {
    format!(
        "partition {} ({})",
        target.source_index,
        target.kind.as_str()
    )
}

fn content_check<D: BlockDevice>(
    destination: &mut D,
    plan: &LayoutPlan,
    manifest: &Manifest,
    chunk_bytes: u64,
) -> Check {
    let recorded: BTreeMap<(u32, u64), &str> = manifest
        .records()
        .iter()
        .map(|record| ((record.partition, record.offset), record.digest.as_str()))
        .collect();
    let mut hashed = Vec::new();
    let mut skipped = Vec::new();
    let mut written = Vec::new();
    for target in copied(plan) {
        if matches!(target.kind, PartitionKind::Esp | PartitionKind::Windows) {
            skipped.push(label(target));
            continue;
        }
        let mut differs = None;
        for (offset, len) in planned(plan, target, chunk_bytes) {
            let Some(digest) = recorded.get(&(target.source_index, offset)) else {
                return Check::new(
                    CONTENT,
                    Outcome::NotMade,
                    format!("{} has no digest at {offset}", label(target)),
                );
            };
            let mut buffer = vec![0u8; len as usize];
            if let Err(error) = destination.read_at(offset, &mut buffer) {
                return Check::new(
                    CONTENT,
                    Outcome::NotMade,
                    format!("{} unreadable at {offset}: {error}", label(target)),
                );
            }
            if digest_bytes(&buffer) != *digest {
                if target.attributes & HIDDEN_ATTRIBUTE == 0 {
                    return Check::new(
                        CONTENT,
                        Outcome::Fails,
                        format!("{} differs at {offset}", label(target)),
                    );
                }
                differs = Some(offset);
                break;
            }
        }
        match differs {
            Some(offset) => written.push(format!("{} at {offset}", label(target))),
            None => hashed.push(label(target)),
        }
    }
    let list = |names: &[String]| match names.is_empty() {
        true => "nothing".to_string(),
        false => names.join(", "),
    };
    let outcome = if hashed.is_empty() && written.is_empty() {
        Outcome::NotMade
    } else if skipped.is_empty() && written.is_empty() {
        Outcome::Holds
    } else {
        Outcome::Partly
    };
    let mut detail = format!(
        "re-hashed {}; not re-hashed, the boot step changes them: {}",
        list(&hashed),
        list(&skipped)
    );
    if !written.is_empty() {
        detail.push_str(&format!(
            "; differs, not checked, Windows writes to a hidden partition when it opens it: {}",
            written.join(", ")
        ));
    }
    Check::new(CONTENT, outcome, detail)
}
