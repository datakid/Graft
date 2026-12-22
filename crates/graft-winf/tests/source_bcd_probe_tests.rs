#![cfg(all(windows, feature = "live-vhd"))]

use graft_core::error::GraftError;
use graft_core::fat32::{find_path, parse_layout, ByteSource};
use graft_winf::source_bcd::{
    bcdedit_bootmgr_arguments, parse_boot_manager_device, store_path, BootDevice,
};
use std::io::{Read, Seek, SeekFrom};
use std::process::Command;

struct Volume(std::fs::File);

impl ByteSource for Volume {
    fn total_len(&self) -> u64 {
        u64::MAX
    }

    fn read_into(&mut self, offset: u64, buffer: &mut [u8]) -> Result<(), GraftError> {
        let start = offset / 4096 * 4096;
        let end = (offset + buffer.len() as u64).div_ceil(4096) * 4096;
        let mut block = vec![0u8; (end - start) as usize];
        self.0
            .seek(SeekFrom::Start(start))
            .and_then(|_| self.0.read_exact(&mut block))
            .map_err(|error| GraftError::Fat32Corrupt(error.to_string()))?;
        let skip = (offset - start) as usize;
        buffer.copy_from_slice(&block[skip..skip + buffer.len()]);
        Ok(())
    }
}

fn open_report(path: &str) -> String {
    match std::fs::read(path) {
        Ok(bytes) => format!(
            "{path} read {} bytes head {:?}",
            bytes.len(),
            &bytes[..4.min(bytes.len())]
        ),
        Err(error) => format!("{path} error {:?}", error.raw_os_error()),
    }
}

fn tool(name: &str, arguments: &[&str]) -> (Option<i32>, String) {
    match Command::new(name).args(arguments).output() {
        Ok(output) => (
            output.status.code(),
            String::from_utf8_lossy(&output.stdout).into_owned(),
        ),
        Err(error) => (None, error.to_string()),
    }
}

fn raw_report(number: u32) -> Result<String, String> {
    let device = format!(r"\\?\GLOBALROOT\Device\HarddiskVolume{number}");
    let file =
        std::fs::File::open(&device).map_err(|error| format!("open {:?}", error.raw_os_error()))?;
    let mut volume = Volume(file);
    let layout = parse_layout(&mut volume).map_err(|error| format!("layout {error}"))?;
    let found = find_path(&mut volume, &layout, r"EFI\Microsoft\Boot\BCD")
        .map_err(|error| format!("walk {error}"))?
        .ok_or_else(|| "BCD not found".to_string())?;
    let head = volume
        .read_vec(layout.cluster_offset(found.first_cluster), 4)
        .map_err(|error| format!("data {error}"))?;
    Ok(format!(
        "found {} bytes head {head:?} cluster bytes {}",
        found.size_bytes,
        layout.cluster_bytes()
    ))
}

#[test]
fn w_probe_w12_routes() {
    let mut report = Vec::new();
    let arguments = bcdedit_bootmgr_arguments();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let (code, text) = tool("bcdedit.exe", &arguments);
    let device = parse_boot_manager_device(&text);
    report.push(format!("bootmgr code {code:?} device {device:?}"));
    if let Some(device) = device {
        report.push(format!("A {}", open_report(&store_path(device))));
    }
    let (code, _) = tool("mountvol.exe", &["Q:", "/S"]);
    report.push(format!(
        "B mountvol code {code:?} {}",
        open_report(r"Q:\EFI\Microsoft\Boot\BCD")
    ));
    let (code, _) = tool("mountvol.exe", &["Q:", "/D"]);
    report.push(format!("B release code {code:?}"));
    let export = |name: &str| {
        let path = std::env::temp_dir().join(name);
        let _ = std::fs::remove_file(&path);
        let (code, _) = tool("bcdedit.exe", &["/export", &path.display().to_string()]);
        (code, std::fs::read(&path).unwrap_or_default())
    };
    let first = export("graft-probe-a");
    std::thread::sleep(std::time::Duration::from_secs(3));
    let second = export("graft-probe-b");
    let differing = first
        .1
        .iter()
        .zip(&second.1)
        .filter(|(a, b)| a != b)
        .count();
    report.push(format!(
        "C export codes {:?} {:?} lengths {} {} differing bytes {differing}",
        first.0,
        second.0,
        first.1.len(),
        second.1.len()
    ));
    if let Some(BootDevice::HarddiskVolume(number)) = device {
        let once = raw_report(number);
        report.push(format!("D raw {once:?}"));
    }
    panic!("{}", report.join(" | "));
}
