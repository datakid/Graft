use graft_core::guid::Guid;
use graft_core::layout::{LayoutPlan, TargetAction};

const GPT_PREFIX: &[u8] = b"DMIO:ID:";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PartitionMove {
    pub from: Guid,
    pub to: Guid,
}

pub fn gpt_value(partition: Guid) -> Vec<u8> {
    [GPT_PREFIX, partition.0.as_slice()].concat()
}

pub fn renamed_value(data: &[u8], moves: &[PartitionMove]) -> Option<Vec<u8>> {
    let id = data.strip_prefix(GPT_PREFIX)?;
    moves
        .iter()
        .find(|change| change.from.0.as_slice() == id)
        .map(|change| gpt_value(change.to))
}

pub fn partition_moves(
    plan: &LayoutPlan,
    source_partition_at: impl Fn(u64) -> Option<Guid>,
) -> Result<Vec<PartitionMove>, String> {
    plan.partitions
        .iter()
        .filter(|partition| partition.action == TargetAction::Copy)
        .map(|partition| {
            let offset = partition
                .source_first_lba
                .checked_mul(u64::from(plan.sector_size))
                .ok_or_else(|| "a partition starts past the end of u64".to_string())?;
            let from = source_partition_at(offset)
                .ok_or_else(|| format!("the source disk has no partition at byte {offset}"))?;
            Ok(PartitionMove {
                from,
                to: partition.new_unique_guid,
            })
        })
        .collect()
}

#[cfg(windows)]
pub use system::rename_mounted_devices;

#[cfg(windows)]
mod system {
    use super::{renamed_value, PartitionMove};
    use crate::error::WinError;
    use crate::privilege::enable_hive_access;
    use std::ptr::{null, null_mut};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::{
        ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS,
    };
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegEnumValueW, RegFlushKey, RegLoadKeyW, RegOpenKeyExW, RegSetValueExW,
        RegUnLoadKeyW, HKEY, HKEY_LOCAL_MACHINE, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_BINARY,
    };

    const HIVE_FILE: &str = r"Windows\System32\config\SYSTEM";
    const VALUE_NAME_UNITS: usize = 16_384;
    const VALUE_DATA_BYTES: usize = 4096;
    const UNLOAD_TIMEOUT: Duration = Duration::from_secs(30);
    const UNLOAD_PAUSE: Duration = Duration::from_millis(250);

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    fn checked(api: &'static str, status: u32, context: &str) -> Result<(), WinError> {
        if status == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(WinError::new(api, status, context))
        }
    }

    struct LoadedHive {
        name: Vec<u16>,
        loaded: bool,
    }

    impl LoadedHive {
        fn load(name: &str, file: &str) -> Result<LoadedHive, WinError> {
            let name = wide(name);
            let path = wide(file);
            let status = unsafe { RegLoadKeyW(HKEY_LOCAL_MACHINE, name.as_ptr(), path.as_ptr()) };
            checked("RegLoadKeyW", status, file)?;
            Ok(LoadedHive { name, loaded: true })
        }

        fn unload(&mut self) -> Result<(), WinError> {
            if !self.loaded {
                return Ok(());
            }
            let start = Instant::now();
            loop {
                let status = unsafe { RegUnLoadKeyW(HKEY_LOCAL_MACHINE, self.name.as_ptr()) };
                if status == ERROR_SUCCESS {
                    self.loaded = false;
                    return Ok(());
                }
                if start.elapsed() >= UNLOAD_TIMEOUT {
                    return checked("RegUnLoadKeyW", status, "the copy's SYSTEM hive");
                }
                std::thread::sleep(UNLOAD_PAUSE);
            }
        }
    }

    impl Drop for LoadedHive {
        fn drop(&mut self) {
            let _ = self.unload();
        }
    }

    struct Key(HKEY);

    impl Drop for Key {
        fn drop(&mut self) {
            let _ = unsafe { RegCloseKey(self.0) };
        }
    }

    fn rename_values(key: &Key, moves: &[PartitionMove]) -> Result<usize, WinError> {
        let mut name = vec![0u16; VALUE_NAME_UNITS];
        let mut data = vec![0u8; VALUE_DATA_BYTES];
        let mut changes = Vec::new();
        for index in 0.. {
            let mut name_units = name.len() as u32;
            let mut data_bytes = data.len() as u32;
            let mut kind = 0u32;
            let status = unsafe {
                RegEnumValueW(
                    key.0,
                    index,
                    name.as_mut_ptr(),
                    &mut name_units,
                    null(),
                    &mut kind,
                    data.as_mut_ptr(),
                    &mut data_bytes,
                )
            };
            if status == ERROR_NO_MORE_ITEMS {
                break;
            }
            checked("RegEnumValueW", status, "MountedDevices")?;
            if kind != REG_BINARY {
                continue;
            }
            if let Some(renamed) = renamed_value(&data[..data_bytes as usize], moves) {
                let mut value_name = name[..name_units as usize].to_vec();
                value_name.push(0);
                changes.push((value_name, renamed));
            }
        }
        for (value_name, renamed) in &changes {
            let status = unsafe {
                RegSetValueExW(
                    key.0,
                    value_name.as_ptr(),
                    0,
                    REG_BINARY,
                    renamed.as_ptr(),
                    renamed.len() as u32,
                )
            };
            checked("RegSetValueExW", status, "MountedDevices")?;
        }
        let status = unsafe { RegFlushKey(key.0) };
        checked("RegFlushKey", status, "MountedDevices")?;
        Ok(changes.len())
    }

    pub fn rename_mounted_devices(
        windows_root: &str,
        moves: &[PartitionMove],
    ) -> Result<usize, WinError> {
        let _privileges = enable_hive_access()?;
        let file = format!("{windows_root}{HIVE_FILE}");
        let hive_name = format!("GRAFT-COPY-{}", std::process::id());
        let mut hive = LoadedHive::load(&hive_name, &file)?;
        let renamed = {
            let path = wide(&format!("{hive_name}\\MountedDevices"));
            let mut handle: HKEY = null_mut();
            let status = unsafe {
                RegOpenKeyExW(
                    HKEY_LOCAL_MACHINE,
                    path.as_ptr(),
                    0,
                    KEY_QUERY_VALUE | KEY_SET_VALUE,
                    &mut handle,
                )
            };
            if status == ERROR_FILE_NOT_FOUND {
                0
            } else {
                checked("RegOpenKeyExW", status, "MountedDevices")?;
                rename_values(&Key(handle), moves)?
            }
        };
        hive.unload()?;
        Ok(renamed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use graft_core::facts::PartitionKind;
    use graft_core::layout::TargetPartition;

    fn guid(byte: u8) -> Guid {
        Guid::from_bytes([byte; 16])
    }

    fn partition(kind: PartitionKind, action: TargetAction, lba: u64, new: u8) -> TargetPartition {
        TargetPartition {
            source_index: 1,
            kind,
            type_guid: guid(9),
            new_unique_guid: guid(new),
            source_first_lba: lba,
            source_last_lba: lba + 7,
            first_lba: lba,
            last_lba: lba + 7,
            attributes: 0,
            name: String::new(),
            action,
            copy_bytes: 4096,
        }
    }

    fn plan(partitions: Vec<TargetPartition>) -> LayoutPlan {
        LayoutPlan {
            disk_guid: guid(1),
            sector_size: 512,
            destination_sectors: 100_000,
            source_last_used_lba: 4000,
            partitions,
            required_extent_bytes: 0,
            trailing_free_bytes: 0,
            first_usable_lba: 34,
            last_usable_lba: 99_966,
        }
    }

    #[test]
    fn u_mounted_01_a_value_naming_a_copied_partition_names_the_new_one() {
        let moves = [PartitionMove {
            from: guid(2),
            to: guid(3),
        }];
        let mut old = b"DMIO:ID:".to_vec();
        old.extend([2u8; 16]);
        let mut new = b"DMIO:ID:".to_vec();
        new.extend([3u8; 16]);
        assert_eq!(renamed_value(&old, &moves), Some(new));
    }

    #[test]
    fn u_mounted_02_every_other_value_is_left_alone() {
        let moves = [PartitionMove {
            from: guid(2),
            to: guid(3),
        }];
        assert_eq!(renamed_value(&gpt_value(guid(4)), &moves), None);
        assert_eq!(renamed_value(&[2u8; 12], &moves), None);
        assert_eq!(renamed_value(&[2u8; 24], &moves), None);
        let mut longer = gpt_value(guid(2));
        longer.push(0);
        assert_eq!(renamed_value(&longer, &moves), None);
    }

    #[test]
    fn u_mounted_03_moves_cover_the_copied_partitions_by_source_offset() {
        let plan = plan(vec![
            partition(PartitionKind::Esp, TargetAction::Copy, 2048, 11),
            partition(PartitionKind::Msr, TargetAction::CreateEmpty, 3000, 12),
            partition(PartitionKind::Windows, TargetAction::Copy, 4096, 13),
        ]);
        let found = partition_moves(&plan, |offset| match offset {
            1_048_576 => Some(guid(21)),
            2_097_152 => Some(guid(23)),
            _ => None,
        });
        assert_eq!(
            found,
            Ok(vec![
                PartitionMove {
                    from: guid(21),
                    to: guid(11)
                },
                PartitionMove {
                    from: guid(23),
                    to: guid(13)
                },
            ])
        );
    }

    #[test]
    fn u_mounted_04_a_partition_missing_from_the_source_disk_is_an_error() {
        let plan = plan(vec![partition(
            PartitionKind::Windows,
            TargetAction::Copy,
            4096,
            13,
        )]);
        let error = partition_moves(&plan, |_| None).expect_err("no source partition");
        assert!(error.contains("2097152"), "{error}");
    }
}
