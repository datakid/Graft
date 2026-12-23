#![allow(dead_code)]

use graft_core::guid::Guid;
use graft_core::layout::LayoutPlan;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, MutexGuard};

static SERIAL: Mutex<()> = Mutex::new(());

pub fn serialised() -> MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn plan() -> LayoutPlan {
    LayoutPlan {
        disk_guid: Guid::ZERO,
        sector_size: 512,
        destination_sectors: 0,
        source_last_used_lba: 0,
        partitions: Vec::new(),
        required_extent_bytes: 0,
        trailing_free_bytes: 0,
        first_usable_lba: 0,
        last_usable_lba: 0,
    }
}

pub fn system32(name: &str) -> String {
    let root = std::env::var("SystemRoot").expect("SystemRoot");
    format!(r"{root}\System32\{name}")
}

pub fn try_tool(program: &str, arguments: &[&str]) -> Result<String, String> {
    let output = Command::new(program)
        .args(arguments)
        .output()
        .map_err(|error| format!("cannot run {program}: {error}"))?;
    let joined = format!(
        "{} {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let one_line: Vec<&str> = joined
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let text = format!(
        "{program} {arguments:?} exited with {:?}: {}",
        output.status.code(),
        one_line.join(" | ")
    );
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(text)
    }
}

pub fn tool(program: &str, arguments: &[&str]) -> String {
    try_tool(program, arguments).unwrap_or_else(|text| panic!("{text}"))
}

fn script_path(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("graft_boot_{}_{name}.txt", std::process::id()))
}

fn try_diskpart(script: &str, name: &str) -> Result<String, String> {
    let path = script_path(name);
    std::fs::write(&path, script).expect("write the diskpart script");
    let outcome = try_tool(
        &system32("diskpart.exe"),
        &["/s", &path.display().to_string()],
    );
    let _ = std::fs::remove_file(&path);
    outcome
}

fn diskpart(script: &str, name: &str) {
    try_diskpart(script, name).unwrap_or_else(|text| panic!("{text}"));
}

pub struct Esp {
    letter: char,
    vhd: PathBuf,
    name: String,
}

impl Esp {
    pub fn create(name: &str) -> Esp {
        let vhd =
            std::env::temp_dir().join(format!("graft_boot_{}_{name}.vhd", std::process::id()));
        let _ = std::fs::remove_file(&vhd);
        let file = vhd.display();
        diskpart(
            &format!(
                "create vdisk file=\"{file}\" maximum=128 type=expandable\nselect vdisk file=\"{file}\"\nattach vdisk\nconvert gpt\ncreate partition efi size=100\nformat fs=fat32 quick label=GRAFTESP\nexit\n"
            ),
            &format!("{name}_create"),
        );
        let mut failures = Vec::new();
        for candidate in 'T'..='Z' {
            if Path::new(&format!(r"{candidate}:\")).exists() {
                continue;
            }
            let assigned = try_diskpart(
                &format!(
                    "select vdisk file=\"{file}\"\nselect partition 1\nassign letter={candidate}\nexit\n"
                ),
                &format!("{name}_assign_{candidate}"),
            );
            match assigned {
                Ok(_) => {
                    return Esp {
                        letter: candidate,
                        vhd,
                        name: name.to_string(),
                    }
                }
                Err(text) => failures.push(format!("{candidate}: {text}")),
            }
        }
        let esp = Esp {
            letter: '?',
            vhd,
            name: name.to_string(),
        };
        drop(esp);
        panic!("no drive letter could be assigned: {failures:#?}");
    }

    pub fn root(&self) -> String {
        format!(r"{}:\", self.letter)
    }

    pub fn file(&self, relative: &str) -> PathBuf {
        PathBuf::from(format!(r"{}:\{relative}", self.letter))
    }
}

impl Drop for Esp {
    fn drop(&mut self) {
        let file = self.vhd.display();
        let release = if self.letter.is_ascii_alphabetic() {
            format!("select partition 1\nremove letter={} noerr\n", self.letter)
        } else {
            String::new()
        };
        let script = format!("select vdisk file=\"{file}\"\n{release}detach vdisk\nexit\n");
        let path = std::env::temp_dir().join(format!(
            "graft_boot_{}_{}_detach.txt",
            std::process::id(),
            self.name
        ));
        if std::fs::write(&path, script).is_ok() {
            let _ = Command::new(system32("diskpart.exe"))
                .args(["/s", &path.display().to_string()])
                .output();
            let _ = std::fs::remove_file(&path);
        }
        let _ = std::fs::remove_file(&self.vhd);
    }
}

pub fn system_root() -> String {
    format!("{}\\", std::env::var("SystemDrive").expect("SystemDrive"))
}
