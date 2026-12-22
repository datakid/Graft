use crate::bcd::{
    bcdboot_arguments, bcdedit_arguments, device_drive_letter, fallback_action, locate_letter,
    parse_enum_all, windows_loaders, FallbackAction,
};
use crate::disk::read_gpt_ids;
use crate::enumerate::{enumerate_disk_facts, system_directory};
use crate::error::WinError;
use crate::parse::gpt_partition_id_at;
use crate::source_bcd::read_source_bcd;
use crate::vss_abi::snapshot_volume_root;
use graft_core::guid::Guid;
use graft_core::layout::LayoutPlan;
use graft_engine::boot::{BootError, BootReadBack, BootWriter};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use windows_sys::Win32::Foundation::ERROR_INVALID_NAME;

const BOOT_MANAGER: &str = r"EFI\Microsoft\Boot\bootmgfw.efi";
const BOOT_STORE: &str = r"EFI\Microsoft\Boot\BCD";
const FALLBACK_LOADER: &str = r"EFI\Boot\bootx64.efi";
const OUTPUT_TAIL_BYTES: usize = 600;

pub struct WinBootWriter {
    esp_root: String,
    windows_root: String,
    source_bcd: PathBuf,
    source_before: Option<Vec<u8>>,
}

struct ToolOutput {
    code: i32,
    stdout: String,
    stderr: String,
}

impl ToolOutput {
    fn tail(&self) -> String {
        let joined = format!("{} {}", self.stdout.trim(), self.stderr.trim());
        let text = joined.trim();
        let start = text
            .char_indices()
            .map(|(index, _)| index)
            .find(|index| text.len() - index <= OUTPUT_TAIL_BYTES)
            .unwrap_or(0);
        text[start..].to_string()
    }
}

fn run_tool(name: &str, arguments: &[String]) -> Result<ToolOutput, String> {
    let directory = system_directory().map_err(|error| error.to_string())?;
    let output = Command::new(format!("{directory}\\{name}"))
        .args(arguments)
        .current_dir(&directory)
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("cannot run {name}: {error}"))?;
    Ok(ToolOutput {
        code: output.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}

fn read_optional(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

impl WinBootWriter {
    pub fn new(
        esp_root: &str,
        windows_root: &str,
        source_bcd: &Path,
    ) -> Result<WinBootWriter, WinError> {
        let invalid = |what: &str, value: &str| {
            WinError::new(
                "WinBootWriter",
                ERROR_INVALID_NAME,
                format!("{what} {value} is not a drive root such as T:\\"),
            )
        };
        let esp_root =
            snapshot_volume_root(esp_root).ok_or_else(|| invalid("ESP root", esp_root))?;
        let windows_root = snapshot_volume_root(windows_root)
            .ok_or_else(|| invalid("Windows root", windows_root))?;
        Ok(WinBootWriter {
            esp_root,
            windows_root,
            source_bcd: source_bcd.to_path_buf(),
            source_before: None,
        })
    }

    fn esp_file(&self, relative: &str) -> PathBuf {
        PathBuf::from(format!("{}{}", self.esp_root, relative))
    }

    fn device_guids(&self, letter: char) -> Result<(Guid, Guid), BootError> {
        let unreadable = |message: String| BootError::StoreUnreadable(message);
        let facts = enumerate_disk_facts().map_err(|error| unreadable(error.to_string()))?;
        let volumes: Vec<_> = facts
            .iter()
            .flat_map(|disk| {
                disk.volumes
                    .iter()
                    .map(|volume| (disk.index, volume.clone()))
            })
            .collect();
        let (disk_index, offset) =
            locate_letter(letter, &volumes).map_err(|error| unreadable(error.to_string()))?;
        let (disk_guid, layout) =
            read_gpt_ids(disk_index).map_err(|error| unreadable(error.to_string()))?;
        let partition_guid = gpt_partition_id_at(&layout, offset).ok_or_else(|| {
            unreadable(format!(
                "no GPT partition of disk {disk_index} starts at byte {offset}"
            ))
        })?;
        Ok((disk_guid, partition_guid))
    }
}

impl BootWriter for WinBootWriter {
    fn install_boot_files(&mut self, _plan: &LayoutPlan) -> Result<(), BootError> {
        let before = read_source_bcd(&self.source_bcd).map_err(|error| {
            BootError::StoreUnreadable(format!("source BCD {}: {error}", self.source_bcd.display()))
        })?;
        let arguments = bcdboot_arguments(&self.windows_root, &self.esp_root).ok_or_else(|| {
            BootError::Install("bcdboot arguments are not drive roots".to_string())
        })?;
        let output = run_tool("bcdboot.exe", &arguments).map_err(BootError::Install)?;
        if output.code != 0 {
            return Err(BootError::Install(format!(
                "bcdboot exited with {}: {}",
                output.code,
                output.tail()
            )));
        }
        self.source_before = Some(before);
        Ok(())
    }

    fn ensure_fallback_loader(&mut self, _plan: &LayoutPlan) -> Result<(), BootError> {
        let manager_path = self.esp_file(BOOT_MANAGER);
        let fallback_path = self.esp_file(FALLBACK_LOADER);
        let manager = read_optional(&manager_path).map_err(BootError::Install)?;
        let fallback = read_optional(&fallback_path).map_err(BootError::Install)?;
        match fallback_action(manager.as_deref(), fallback.as_deref()) {
            FallbackAction::ManagerMissing => Err(BootError::Install(format!(
                "{} is missing from the destination ESP",
                manager_path.display()
            ))),
            FallbackAction::ManagerEmpty => Err(BootError::Install(format!(
                "{} is empty",
                manager_path.display()
            ))),
            FallbackAction::Equal => Ok(()),
            FallbackAction::Differs => Err(BootError::Install(format!(
                "{} differs from {} and is left as it is",
                fallback_path.display(),
                manager_path.display()
            ))),
            FallbackAction::Copy => {
                let manager = manager.unwrap_or_default();
                if let Some(parent) = fallback_path.parent() {
                    std::fs::create_dir_all(parent).map_err(|error| {
                        BootError::Install(format!("{}: {error}", parent.display()))
                    })?;
                }
                std::fs::write(&fallback_path, &manager).map_err(|error| {
                    BootError::Install(format!("{}: {error}", fallback_path.display()))
                })?;
                let written = read_optional(&fallback_path).map_err(BootError::Install)?;
                match fallback_action(Some(&manager), written.as_deref()) {
                    FallbackAction::Equal => Ok(()),
                    _ => Err(BootError::Install(format!(
                        "{} does not equal {} after the copy",
                        fallback_path.display(),
                        manager_path.display()
                    ))),
                }
            }
        }
    }

    fn read_back(&mut self) -> Result<BootReadBack, BootError> {
        let manager_path = self.esp_file(BOOT_MANAGER);
        let loader_present = match std::fs::metadata(&manager_path) {
            Ok(metadata) => metadata.len() > 0,
            Err(error) if error.kind() == ErrorKind::NotFound => false,
            Err(error) => {
                return Err(BootError::StoreUnreadable(format!(
                    "{}: {error}",
                    manager_path.display()
                )))
            }
        };
        let store_path = self.esp_file(BOOT_STORE);
        match std::fs::File::open(&store_path) {
            Ok(_) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return Err(BootError::StoreMissing(store_path.display().to_string()))
            }
            Err(error) => {
                return Err(BootError::StoreUnreadable(format!(
                    "{}: {error}",
                    store_path.display()
                )))
            }
        }
        let output = run_tool(
            "bcdedit.exe",
            &bcdedit_arguments(&store_path.display().to_string()),
        )
        .map_err(BootError::StoreUnreadable)?;
        if output.code != 0 {
            return Err(BootError::StoreUnreadable(format!(
                "bcdedit exited with {}: {}",
                output.code,
                output.tail()
            )));
        }
        let entries = parse_enum_all(&output.stdout);
        if entries.is_empty() {
            return Err(BootError::StoreUnreadable(
                "bcdedit printed no boot entries".to_string(),
            ));
        }
        let loaders = windows_loaders(&entries);
        let source_bcd_digest_unchanged = self.source_unchanged()?;
        if loaders.len() != 1 {
            return Ok(BootReadBack {
                windows_entry_count: loaders.len(),
                device_disk_guid: Guid::ZERO,
                device_partition_guid: Guid::ZERO,
                loader_present,
                source_bcd_digest_unchanged,
            });
        }
        let device = loaders[0].value("device").unwrap_or_default();
        let letter = device_drive_letter(device).ok_or_else(|| {
            BootError::StoreUnreadable(format!(
                "device element {device:?} is not partition=<drive letter>:"
            ))
        })?;
        let (device_disk_guid, device_partition_guid) = self.device_guids(letter)?;
        Ok(BootReadBack {
            windows_entry_count: 1,
            device_disk_guid,
            device_partition_guid,
            loader_present,
            source_bcd_digest_unchanged,
        })
    }
}

impl WinBootWriter {
    fn source_unchanged(&self) -> Result<bool, BootError> {
        let Some(before) = &self.source_before else {
            return Err(BootError::StoreUnreadable(
                "install_boot_files has not recorded the source BCD".to_string(),
            ));
        };
        let after = read_source_bcd(&self.source_bcd).map_err(|error| {
            BootError::StoreUnreadable(format!("source BCD {}: {error}", self.source_bcd.display()))
        })?;
        Ok(&after == before)
    }
}
