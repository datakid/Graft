#![cfg(not(debug_assertions))]

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui;
use graft_cli::Stop;
use graft_core::facts::{
    BusType, DiskFacts, Firmware, PartitionKind, PartitionStyle, SourceFacts, SourcePartition,
};
use graft_core::guid::{Guid, BASIC_DATA_TYPE, ESP_TYPE, MSR_TYPE, WINRE_TYPE};
use graft_core::layout::build_plan;
use graft_core::verdict::Verdict;
use graft_engine::device::{BlockDevice, CancelToken, DeviceError, DeviceInfo};
use graft_engine::evidence::Evidence;
use graft_engine::runner::RunConfig;
use graft_engine::Progress;
use graft_gui::fonts::system_fonts;
use graft_gui::session::Session;
use graft_gui::shell::Shell;
use graft_gui::state::{Candidate, Choice, Confirmation, Finished, Listing, Screen, Survey};
use graft_gui::view::Action;

const SEED: [u8; 32] = [0x35u8; 32];
const PAGE: u64 = 4096;
const SECTOR: u64 = 512;
const WINDOWS_BYTES: u64 = 300_000_000_000;
const SOURCE_BYTES: u64 = 320_072_933_376;
const DESTINATION_BYTES: u64 = 512_110_190_592;
const FRAME_LIMIT: Duration = Duration::from_millis(100);
const FRAME_INTERVAL: Duration = Duration::from_millis(16);

struct SparseDevice {
    info: DeviceInfo,
    pages: BTreeMap<u64, Vec<u8>>,
    bytes_written: u64,
}

impl SparseDevice {
    fn new(name: &str, serial: &str, capacity_bytes: u64) -> SparseDevice {
        SparseDevice {
            info: DeviceInfo {
                name: name.to_string(),
                serial: serial.to_string(),
                capacity_bytes,
                sector_size: SECTOR as u32,
                writable: true,
            },
            pages: BTreeMap::new(),
            bytes_written: 0,
        }
    }
}

fn pieces(offset: u64, len: usize) -> impl Iterator<Item = (u64, usize, usize, usize)> {
    let mut cursor = 0usize;
    std::iter::from_fn(move || {
        if cursor >= len {
            return None;
        }
        let absolute = offset + cursor as u64;
        let within = (absolute % PAGE) as usize;
        let take = (len - cursor).min(PAGE as usize - within);
        let piece = (absolute / PAGE, within, cursor, take);
        cursor += take;
        Some(piece)
    })
}

impl BlockDevice for SparseDevice {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }

    fn read_at(&mut self, offset: u64, buffer: &mut [u8]) -> Result<(), DeviceError> {
        buffer.fill(0);
        for (page, within, at, take) in pieces(offset, buffer.len()) {
            if let Some(stored) = self.pages.get(&page) {
                buffer[at..at + take].copy_from_slice(&stored[within..within + take]);
            }
        }
        Ok(())
    }

    fn write_at(&mut self, offset: u64, data: &[u8]) -> Result<(), DeviceError> {
        for (page, within, at, take) in pieces(offset, data.len()) {
            let part = &data[at..at + take];
            if part.iter().all(|byte| *byte == 0) && !self.pages.contains_key(&page) {
                continue;
            }
            let stored = self
                .pages
                .entry(page)
                .or_insert_with(|| vec![0u8; PAGE as usize]);
            stored[within..within + take].copy_from_slice(part);
        }
        self.bytes_written += data.len() as u64;
        Ok(())
    }

    fn flush(&mut self) -> Result<(), DeviceError> {
        Ok(())
    }
}

fn disk(index: u32, serial: &str, capacity_bytes: u64) -> DiskFacts {
    DiskFacts {
        index,
        model: "Perf disk".to_string(),
        serial: serial.to_string(),
        bus: BusType::Nvme,
        capacity_bytes,
        sector_size: SECTOR as u32,
        partition_style: PartitionStyle::Gpt,
        removable: false,
        read_only: false,
        dynamic: false,
        storage_spaces: false,
        system_flag: index == 0,
        boot_flag: index == 0,
        smart_flagged: false,
        volumes: Vec::new(),
    }
}

fn source_facts() -> SourceFacts {
    let sizes = [
        (PartitionKind::Esp, ESP_TYPE, "FAT32", 100 << 20),
        (PartitionKind::Msr, MSR_TYPE, "", 16 << 20),
        (
            PartitionKind::Windows,
            BASIC_DATA_TYPE,
            "NTFS",
            WINDOWS_BYTES,
        ),
        (PartitionKind::WinRe, WINRE_TYPE, "NTFS", 512 << 20),
    ];
    let mut next = 2048u64;
    let partitions = sizes
        .into_iter()
        .zip(1u32..)
        .map(|((kind, type_guid, fs, bytes), index)| {
            let sectors = bytes.div_ceil(SECTOR).next_multiple_of(2048);
            let first_lba = next;
            next += sectors;
            SourcePartition {
                index,
                kind,
                type_guid,
                unique_guid: Guid::derive(&SEED, index),
                first_lba,
                last_lba: next - 1,
                attributes: 0,
                name: format!("p{index}"),
                fs: fs.to_string(),
                used_bytes: 0,
            }
        })
        .collect();
    SourceFacts {
        disk: disk(0, "PERF-SRC", SOURCE_BYTES),
        windows_build: 22631,
        firmware: Firmware::Uefi,
        secure_boot: true,
        elevated: true,
        partitions,
        multi_disk: false,
        windows_partition_index: 3,
        virtual_machine: false,
    }
}

struct LargeCopy {
    evidence_root: PathBuf,
}

impl Session for LargeCopy {
    fn is_simulation(&self) -> bool {
        true
    }

    fn disks(&self) -> Result<Listing, Stop> {
        Ok(Listing {
            source: "300 GB practice source".to_string(),
            disks: vec![Candidate {
                contents: Vec::new(),
                index: 1,
                text: "practice destination".to_string(),
            }],
        })
    }

    fn survey(&self, choice: &Choice) -> Result<Survey, Stop> {
        Ok(Survey {
            notice: None,
            choice: choice.clone(),
            seed: "seed".to_string(),
            destination: "practice destination".to_string(),
            destination_serial: "PERF-DST".to_string(),
            plan: "plan".to_string(),
            findings: Vec::new(),
            allowed: true,
        })
    }

    fn run(
        &self,
        confirmation: &Confirmation,
        cancel: &CancelToken,
        progress: &Progress,
    ) -> Result<Finished, Stop> {
        let facts = source_facts();
        let destination_facts = disk(1, "PERF-DST", DESTINATION_BYTES);
        let plan = build_plan(&facts, &destination_facts, &SEED)
            .map_err(|error| Stop::aborted(format!("{error:?}")))?;
        let mut source = SparseDevice::new("source", "PERF-SRC", SOURCE_BYTES);
        let mut destination = SparseDevice::new("destination", "PERF-DST", DESTINATION_BYTES);
        let store = Evidence::create_new(&self.evidence_root, "frames")
            .map_err(|error| Stop::aborted(error.to_string()))?;
        let config = RunConfig {
            run_id: store.run_id().to_string(),
            typed_serial: confirmation.serial.clone(),
            confirm_destroy: confirmation.destroy.clone(),
            evidence_dir: Some(self.evidence_root.clone()),
            progress: progress.clone(),
            ..RunConfig::default()
        };
        let report = graft_engine::run(
            &plan,
            &mut source,
            &mut destination,
            &config,
            Some(cancel),
            Some(&store),
            None,
        )
        .map_err(|error| Stop::aborted(error.to_string()))?;
        Ok(Finished {
            verdict: report.verdict,
            segments_total: report.outcome.segments_total,
            segments_verified: report.outcome.segments_verified,
            mismatches: report.outcome.mismatches.len(),
            report: report.outcome.render_text(),
            evidence: report.evidence_root,
            stopped: report.stopped,
            warnings: Vec::new(),
        })
    }
}

fn frame(ctx: &egui::Context, shell: &mut Shell) -> Duration {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(820.0, 640.0),
        )),
        ..Default::default()
    };
    let begun = Instant::now();
    let output = ctx.run(input, |ctx| shell.frame(ctx));
    let _ = ctx.tessellate(output.shapes, output.pixels_per_point);
    begun.elapsed()
}

#[test]
fn m_gui_04_frames_stay_under_100_ms_during_a_300_gb_copy() {
    let root = std::env::temp_dir().join(format!("graft-gui-frames-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let session = Arc::new(LargeCopy {
        evidence_root: root.clone(),
    });
    let mut shell = Shell::new(session);
    while shell.app().is_listing() {
        std::thread::sleep(std::time::Duration::from_millis(5));
        shell.poll();
    }
    let ctx = egui::Context::default();
    ctx.set_fonts(system_fonts().expect("system fonts"));
    shell.act(Action::Next, &ctx);
    shell.app().choose(1);
    shell.act(Action::Next, &ctx);
    while shell.app().is_surveying() {
        std::thread::sleep(Duration::from_millis(5));
        shell.poll();
    }
    shell.act(Action::Next, &ctx);
    shell.act(Action::Next, &ctx);
    shell.app().typed_serial = "PERF-DST".to_string();
    shell.app().typed_destroy = "ERASE PERF-DST".to_string();
    frame(&ctx, &mut shell);

    let begun = Instant::now();
    shell.act(Action::Start, &ctx);
    let mut worst = begun.elapsed();
    assert_eq!(shell.app().screen(), Screen::Progress);
    let mut frames_midway = 0u32;
    let mut total_bytes = 0u64;
    while shell.app().screen() == Screen::Progress {
        assert!(
            begun.elapsed() < Duration::from_secs(1500),
            "never finished"
        );
        worst = worst.max(frame(&ctx, &mut shell));
        if let Some(progress) = shell.app().progress() {
            total_bytes = total_bytes.max(progress.total_bytes);
        }
        let fraction = shell.app().fraction();
        if fraction > 0.0 && fraction < 1.0 {
            frames_midway += 1;
        }
        std::thread::sleep(FRAME_INTERVAL);
    }
    let _ = std::fs::remove_dir_all(&root);
    println!(
        "worst frame {worst:?}, {frames_midway} frames during the copy, {total_bytes} bytes, {:?}",
        begun.elapsed()
    );

    let finished = shell
        .app()
        .result()
        .expect("a result")
        .as_ref()
        .expect("the run finished");
    assert_eq!(finished.verdict, Verdict::Incomplete);
    assert!(total_bytes >= WINDOWS_BYTES, "{total_bytes}");
    assert!(frames_midway > 100, "{frames_midway}");
    assert!(worst < FRAME_LIMIT, "worst frame {worst:?}");
}
