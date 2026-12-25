#![cfg(all(windows, feature = "live-vhd"))]

mod boot_support;

use boot_support::{serialised, system32, try_tool};
use graft_core::facts::DiskFacts;
use graft_winf::{enumerate_disk_facts, enumerate_disk_identities};
use std::path::PathBuf;

const MEGABYTES: u64 = 128;

fn diskpart(script: &str, name: &str) -> Result<String, String> {
    let path = std::env::temp_dir().join(format!("graft_flag_{}_{name}.txt", std::process::id()));
    std::fs::write(&path, script).expect("write the diskpart script");
    let outcome = try_tool(
        &system32("diskpart.exe"),
        &["/s", &path.display().to_string()],
    );
    let _ = std::fs::remove_file(&path);
    outcome
}

fn disk_indexes() -> Vec<u32> {
    enumerate_disk_identities()
        .expect("enumerate disks")
        .into_iter()
        .map(|disk| disk.index)
        .collect()
}

struct Vhd {
    path: PathBuf,
    name: String,
    index: u32,
}

impl Vhd {
    fn create(name: &str) -> Vhd {
        let path =
            std::env::temp_dir().join(format!("graft_flag_{}_{name}.vhd", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let before = disk_indexes();
        let mut vhd = Vhd {
            path: path.clone(),
            name: name.to_string(),
            index: u32::MAX,
        };
        let file = path.display();
        vhd.run(&format!(
            "create vdisk file=\"{file}\" maximum={MEGABYTES} type=expandable\nselect vdisk file=\"{file}\"\nattach vdisk\nconvert gpt\n"
        ));
        let added: Vec<u32> = disk_indexes()
            .into_iter()
            .filter(|index| !before.contains(index))
            .collect();
        assert_eq!(added.len(), 1, "new disks: {added:?}");
        vhd.index = added[0];
        vhd
    }

    fn run(&mut self, script: &str) {
        diskpart(&format!("{script}exit\n"), &self.name).unwrap_or_else(|text| panic!("{text}"));
    }

    fn change(&mut self, command: &str) {
        let file = self.path.display().to_string();
        self.run(&format!("select vdisk file=\"{file}\"\n{command}\n"));
    }

    fn facts(&self) -> DiskFacts {
        enumerate_disk_facts()
            .expect("enumerate")
            .into_iter()
            .find(|disk| disk.index == self.index)
            .expect("the test disk")
    }
}

impl Drop for Vhd {
    fn drop(&mut self) {
        let file = self.path.display();
        let _ = diskpart(
            &format!("select vdisk file=\"{file}\"\ndetach vdisk\nexit\n"),
            &format!("{}_detach", self.name),
        );
        let _ = std::fs::remove_file(&self.path);
    }
}

#[test]
fn w_disk_01_a_read_only_disk_is_reported_read_only() {
    let _serial = serialised();
    let mut vhd = Vhd::create("w_disk_01");
    assert!(!vhd.facts().read_only);
    vhd.change("attributes disk set readonly");
    let marked = vhd.facts().read_only;
    vhd.change("attributes disk clear readonly");
    assert!(marked, "a read only disk was reported writable");
    assert!(!vhd.facts().read_only);
}

#[test]
fn w_disk_02_a_dynamic_disk_is_reported_dynamic() {
    let _serial = serialised();
    let mut vhd = Vhd::create("w_disk_02");
    assert!(!vhd.facts().dynamic);
    vhd.change("convert dynamic");
    assert!(vhd.facts().dynamic, "a dynamic disk was reported basic");
}
