use graft_core::facts::PartitionKind;
use graft_core::guid::Guid;
use graft_core::layout::LayoutPlan;
use graft_core::verdict::BootCheck;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BootError {
    StoreMissing(String),
    StoreUnreadable(String),
    Install(String),
}

impl std::fmt::Display for BootError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BootError::StoreMissing(message) => write!(f, "boot store missing: {message}"),
            BootError::StoreUnreadable(message) => write!(f, "boot store unreadable: {message}"),
            BootError::Install(message) => write!(f, "boot install failed: {message}"),
        }
    }
}

impl std::error::Error for BootError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BootReadBack {
    pub windows_entry_count: usize,
    pub device_disk_guid: Guid,
    pub device_partition_guid: Guid,
    pub osdevice_disk_guid: Guid,
    pub osdevice_partition_guid: Guid,
    pub loader_present: bool,
    pub source_bcd_digest_unchanged: bool,
}

pub trait BootWriter {
    fn install_boot_files(&mut self, plan: &LayoutPlan) -> Result<(), BootError>;
    fn ensure_fallback_loader(&mut self, plan: &LayoutPlan) -> Result<(), BootError>;
    fn read_back(&mut self) -> Result<BootReadBack, BootError>;
}

fn boot_failure(error: &BootError) -> (BootCheck, String) {
    let check = match error {
        BootError::StoreUnreadable(_) => BootCheck::Unverified,
        BootError::StoreMissing(_) | BootError::Install(_) => BootCheck::Failed,
    };
    (check, error.to_string())
}

pub fn boot_checks_from_writer(
    writer: &mut dyn BootWriter,
    plan: &LayoutPlan,
) -> Vec<(BootCheck, String)> {
    let installed = writer
        .install_boot_files(plan)
        .and_then(|()| writer.ensure_fallback_loader(plan));
    match installed {
        Ok(()) => boot_checks_from_read_back(plan, writer.read_back()),
        Err(error) => vec![boot_failure(&error)],
    }
}

pub fn boot_checks_from_read_back(
    plan: &LayoutPlan,
    read_back: Result<BootReadBack, BootError>,
) -> Vec<(BootCheck, String)> {
    let read_back = match read_back {
        Ok(read_back) => read_back,
        Err(error) => return vec![boot_failure(&error)],
    };

    let mut checks = Vec::new();

    if read_back.loader_present {
        checks.push((
            BootCheck::BootLoaderPresent,
            "bootmgfw.efi present on destination ESP".to_string(),
        ));
    } else {
        checks.push((
            BootCheck::Failed,
            "bootmgfw.efi absent from destination ESP".to_string(),
        ));
    }

    let windows = plan
        .partitions
        .iter()
        .find(|partition| partition.kind == PartitionKind::Windows);
    match windows {
        None => checks.push((
            BootCheck::Failed,
            "plan has no Windows partition to match".to_string(),
        )),
        Some(windows) => {
            if read_back.windows_entry_count != 1 {
                checks.push((
                    BootCheck::Failed,
                    format!(
                        "expected exactly 1 Windows entry, found {}",
                        read_back.windows_entry_count
                    ),
                ));
            } else if read_back.device_disk_guid != plan.disk_guid {
                checks.push((
                    BootCheck::Failed,
                    format!(
                        "BCD device disk GUID {} is not destination disk {}",
                        read_back.device_disk_guid, plan.disk_guid
                    ),
                ));
            } else if read_back.device_partition_guid != windows.new_unique_guid {
                checks.push((
                    BootCheck::Failed,
                    format!(
                        "BCD device partition GUID {} is not destination partition {}",
                        read_back.device_partition_guid, windows.new_unique_guid
                    ),
                ));
            } else if read_back.osdevice_disk_guid != plan.disk_guid
                || read_back.osdevice_partition_guid != windows.new_unique_guid
            {
                checks.push((
                    BootCheck::Failed,
                    format!(
                        "BCD osdevice is disk {} partition {}, not destination partition {}",
                        read_back.osdevice_disk_guid,
                        read_back.osdevice_partition_guid,
                        windows.new_unique_guid
                    ),
                ));
            } else {
                checks.push((
                    BootCheck::BcdReferencesDestination,
                    format!(
                        "BCD device and osdevice reference disk {} partition {}",
                        read_back.device_disk_guid, read_back.device_partition_guid
                    ),
                ));
            }
        }
    }

    if !read_back.source_bcd_digest_unchanged {
        checks.push((BootCheck::Failed, "source BCD digest changed".to_string()));
    }

    checks
}
