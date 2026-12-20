#![cfg(all(windows, feature = "live-vhd"))]

use graft_engine::device::{BlockDevice, DeviceError};
use graft_winf::{open_destination_vhd, IO_CHUNK_BYTES};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const WRITE_DEADLINE: Duration = Duration::from_secs(90);
const DISKPART_DEADLINE: Duration = Duration::from_secs(120);

fn variable(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} must be set by the live job"))
}

fn run_diskpart(vhd_file: &Path, verb: &str) -> bool {
    let script: PathBuf =
        std::env::temp_dir().join(format!("graft-removal-{}-{verb}.txt", std::process::id()));
    std::fs::write(
        &script,
        format!(
            "select vdisk file=\"{}\"\r\n{verb} vdisk\r\n",
            vhd_file.display()
        ),
    )
    .expect("write the diskpart script");
    let mut child = Command::new("diskpart")
        .arg("/s")
        .arg(&script)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("start diskpart");
    let started = Instant::now();
    let success = loop {
        match child.try_wait().expect("poll diskpart") {
            Some(status) => break status.success(),
            None if started.elapsed() > DISKPART_DEADLINE => {
                let _ = child.kill();
                let _ = child.wait();
                break false;
            }
            None => std::thread::sleep(Duration::from_millis(100)),
        }
    };
    let _ = std::fs::remove_file(&script);
    success
}

struct Reattach(PathBuf);

impl Drop for Reattach {
    fn drop(&mut self) {
        let _ = run_diskpart(&self.0, "attach");
    }
}

#[test]
fn w_io_05_device_removal_mid_write_is_an_error_not_a_panic() {
    let index: u32 = variable("GRAFT_LIVE_VHD_DISPOSABLE_DISK")
        .parse()
        .expect("GRAFT_LIVE_VHD_DISPOSABLE_DISK must be a disk index");
    let bytes: u64 = variable("GRAFT_LIVE_VHD_BYTES")
        .parse()
        .expect("GRAFT_LIVE_VHD_BYTES must be a byte count");
    let vhd_file = PathBuf::from(variable("GRAFT_LIVE_VHD_DISPOSABLE_FILE"));
    let _reattach = Reattach(vhd_file.clone());

    let mut destination = open_destination_vhd(index, bytes).expect("open the destination");
    let chunk = vec![0x5Au8; IO_CHUNK_BYTES];
    let chunks = (destination.capacity() / IO_CHUNK_BYTES as u64).max(1);

    destination
        .write_at(0, &chunk)
        .expect("the first write before removal succeeds");

    let (detach_done, detached) = mpsc::channel();
    let detach_file = vhd_file.clone();
    let remover = std::thread::spawn(move || {
        let done = run_diskpart(&detach_file, "detach");
        let _ = detach_done.send(done);
        done
    });

    let started = Instant::now();
    let mut position = 0u64;
    let failure = loop {
        match destination.write_at((position % chunks) * IO_CHUNK_BYTES as u64, &chunk) {
            Ok(()) => position += 1,
            Err(error) => break Some(error),
        }
        if started.elapsed() > WRITE_DEADLINE {
            break None;
        }
    };

    let detach_succeeded = remover.join().expect("the detach thread must not panic");
    assert!(
        detach_succeeded,
        "diskpart detach did not succeed, signalled {:?}",
        detached.try_recv()
    );
    let error = failure.expect("writes kept succeeding after the device was removed");
    assert!(
        matches!(
            error,
            DeviceError::Disconnected(_) | DeviceError::Io(_) | DeviceError::ShortWrite { .. }
        ),
        "unexpected error kind {error:?}"
    );

    let mut back = vec![0u8; 4096];
    assert!(
        destination.read_at(0, &mut back).is_err(),
        "a read after removal must fail"
    );
}
