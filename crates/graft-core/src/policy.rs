use crate::facts::{DiskFacts, Firmware, PartitionKind, PartitionStyle, SourceFacts};
use crate::layout::LayoutPlan;
use crate::{MAX_WINDOWS_BUILD, MIN_WINDOWS_BUILD};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Refusal,
    Warning,
}

impl Severity {
    pub fn as_str(&self) -> &'static str {
        match self {
            Severity::Refusal => "REFUSAL",
            Severity::Warning => "WARNING",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Code {
    R01,
    R02,
    R03,
    R04,
    R05,
    R06,
    R07,
    R08,
    R09,
    R10,
    R11,
    R12,
    R13,
    R14,
    R15,
    R16,
    R17,
    R18,
    R19,
    R20,
    W01,
    W02,
    W03,
    W04,
    W05,
    W06,
    W07,
    W08,
    W09,
}

impl Code {
    pub const ALL: [Code; 29] = [
        Code::R01,
        Code::R02,
        Code::R03,
        Code::R04,
        Code::R05,
        Code::R06,
        Code::R07,
        Code::R08,
        Code::R09,
        Code::R10,
        Code::R11,
        Code::R12,
        Code::R13,
        Code::R14,
        Code::R15,
        Code::R16,
        Code::R17,
        Code::R18,
        Code::R19,
        Code::R20,
        Code::W01,
        Code::W02,
        Code::W03,
        Code::W04,
        Code::W05,
        Code::W06,
        Code::W07,
        Code::W08,
        Code::W09,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            Code::R01 => "R01",
            Code::R02 => "R02",
            Code::R03 => "R03",
            Code::R04 => "R04",
            Code::R05 => "R05",
            Code::R06 => "R06",
            Code::R07 => "R07",
            Code::R08 => "R08",
            Code::R09 => "R09",
            Code::R10 => "R10",
            Code::R11 => "R11",
            Code::R12 => "R12",
            Code::R13 => "R13",
            Code::R14 => "R14",
            Code::R15 => "R15",
            Code::R16 => "R16",
            Code::R17 => "R17",
            Code::R18 => "R18",
            Code::R19 => "R19",
            Code::R20 => "R20",
            Code::W01 => "W01",
            Code::W02 => "W02",
            Code::W03 => "W03",
            Code::W04 => "W04",
            Code::W05 => "W05",
            Code::W06 => "W06",
            Code::W07 => "W07",
            Code::W08 => "W08",
            Code::W09 => "W09",
        }
    }

    pub fn severity(&self) -> Severity {
        match self {
            Code::R01
            | Code::R02
            | Code::R03
            | Code::R04
            | Code::R05
            | Code::R06
            | Code::R07
            | Code::R08
            | Code::R09
            | Code::R10
            | Code::R11
            | Code::R12
            | Code::R13
            | Code::R14
            | Code::R15
            | Code::R16
            | Code::R17
            | Code::R18
            | Code::R19
            | Code::R20 => Severity::Refusal,
            _ => Severity::Warning,
        }
    }

    pub fn title(&self) -> &'static str {
        match self {
            Code::R01 => "Same disk selected",
            Code::R02 => "Destination is in use",
            Code::R03 => "Destination hosts system paging",
            Code::R04 => "Destination is an active system disk",
            Code::R05 => "Destination too small",
            Code::R06 => "No EFI System Partition",
            Code::R07 => "Legacy boot",
            Code::R08 => "Encrypted source",
            Code::R09 => "Non-basic disk",
            Code::R10 => "Sector size mismatch",
            Code::R11 => "Not elevated",
            Code::R12 => "Windows too old",
            Code::R13 => "Not UEFI",
            Code::R14 => "Windows spans disks",
            Code::R15 => "Source table inconsistent",
            Code::R16 => "Destination read-only",
            Code::R17 => "Evidence on a target disk",
            Code::R18 => "Destination identity changed",
            Code::R19 => "Another run active",
            Code::R20 => "Source not NTFS",
            Code::W01 => "Removable destination",
            Code::W02 => "Secure Boot disabled",
            Code::W03 => "Destination has no partition table",
            Code::W04 => "Source nearly full",
            Code::W05 => "Source disk health flag",
            Code::W06 => "Destination larger than needed",
            Code::W07 => "Virtual machine source",
            Code::W08 => "Bus type differs",
            Code::W09 => "Untested Windows build",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub code: Code,
    pub severity: Severity,
    pub title: String,
    pub detail: String,
}

impl Finding {
    pub fn new(code: Code) -> Finding {
        Finding {
            code,
            severity: code.severity(),
            title: code.title().to_string(),
            detail: String::new(),
        }
    }

    pub fn with_detail(code: Code, detail: impl Into<String>) -> Finding {
        Finding {
            code,
            severity: code.severity(),
            title: code.title().to_string(),
            detail: detail.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub source_index: u32,
    pub destination_index: u32,
    pub destination_serial_expected: String,
    pub evidence_on_source_or_destination: bool,
    pub run_lock_held: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decision {
    pub findings: Vec<Finding>,
    pub allowed: bool,
}

impl Decision {
    pub fn refusals(&self) -> Vec<&Finding> {
        self.findings
            .iter()
            .filter(|finding| finding.severity == Severity::Refusal)
            .collect()
    }

    pub fn warnings(&self) -> Vec<&Finding> {
        self.findings
            .iter()
            .filter(|finding| finding.severity == Severity::Warning)
            .collect()
    }

    pub fn has(&self, code: Code) -> bool {
        self.findings.iter().any(|finding| finding.code == code)
    }

    pub fn codes(&self) -> Vec<Code> {
        self.findings.iter().map(|finding| finding.code).collect()
    }

    pub fn render_text(&self) -> String {
        let mut out = String::new();
        if self.findings.is_empty() {
            out.push_str("no findings\n");
            return out;
        }
        for finding in &self.findings {
            if finding.detail.is_empty() {
                out.push_str(&format!(
                    "{}  {:<9} {}\n",
                    finding.code.as_str(),
                    finding.severity.as_str(),
                    finding.title
                ));
            } else {
                out.push_str(&format!(
                    "{}  {:<9} {} — {}\n",
                    finding.code.as_str(),
                    finding.severity.as_str(),
                    finding.title,
                    finding.detail
                ));
            }
        }
        out.push_str(&format!(
            "\n{} refusal(s), {} warning(s), allowed: {}\n",
            self.refusals().len(),
            self.warnings().len(),
            self.allowed
        ));
        out
    }
}

pub fn serial_is_shared(disks: &[DiskFacts], index: u32) -> bool {
    let Some(chosen) = disks.iter().find(|disk| disk.index == index) else {
        return false;
    };
    let serial = chosen.serial.trim();
    !serial.is_empty()
        && disks
            .iter()
            .any(|disk| disk.index != index && disk.serial.trim().eq_ignore_ascii_case(serial))
}

fn required_bytes(source: &SourceFacts, plan: Option<&LayoutPlan>) -> u64 {
    plan.map(|value| value.required_extent_bytes)
        .unwrap_or_else(|| (source.last_used_lba() + 1) * source.disk.sector_size as u64)
}

pub fn source_refusals(source: &SourceFacts) -> Vec<Finding> {
    let mut findings = Vec::new();

    if !source.has_esp() {
        findings.push(Finding::new(Code::R06));
    }

    if source.disk.partition_style == PartitionStyle::Mbr {
        findings.push(Finding::new(Code::R07));
    }

    if source.disk.any_encrypted() {
        findings.push(Finding::new(Code::R08));
    }

    if source.disk.dynamic || source.disk.storage_spaces {
        findings.push(Finding::new(Code::R09));
    }

    if source
        .partitions
        .iter()
        .any(|partition| partition.kind == PartitionKind::LdmMeta)
    {
        findings.push(Finding::new(Code::R09));
    }

    if !source.elevated {
        findings.push(Finding::new(Code::R11));
    }

    if source.windows_build < MIN_WINDOWS_BUILD {
        findings.push(Finding::with_detail(
            Code::R12,
            format!(
                "build {} older than minimum {}",
                source.windows_build, MIN_WINDOWS_BUILD
            ),
        ));
    }

    if source.firmware != Firmware::Uefi {
        findings.push(Finding::new(Code::R13));
    }

    if source.multi_disk {
        findings.push(Finding::new(Code::R14));
    }

    if crate::layout::validate_source(source).is_err() || source.has_stray_windows_partition() {
        findings.push(Finding::new(Code::R15));
    }

    let non_ntfs = source
        .non_ntfs_windows_partition()
        .map(|partition| (partition.index, partition.fs.as_str()))
        .or_else(|| {
            source
                .non_ntfs_mounted_volume()
                .map(|(partition, volume)| (partition.index, volume.fs.as_str()))
        });
    if let Some((index, fs)) = non_ntfs {
        findings.push(Finding::with_detail(
            Code::R20,
            format!("partition {index} reports {fs}"),
        ));
    }

    findings
}

pub fn destination_refusals(
    source: &SourceFacts,
    destination: &DiskFacts,
    plan: Option<&LayoutPlan>,
) -> Vec<Finding> {
    let mut findings = Vec::new();

    if destination.has_mounted_volume() {
        let mounts: Vec<String> = destination
            .volumes
            .iter()
            .filter_map(|volume| volume.mount_point.clone())
            .collect();
        findings.push(Finding::with_detail(Code::R02, mounts.join(", ")));
    }

    if destination.hosts_page_file() {
        findings.push(Finding::new(Code::R03));
    }

    if destination.system_flag || destination.boot_flag {
        findings.push(Finding::new(Code::R04));
    }

    let required = required_bytes(source, plan);
    if destination.capacity_bytes < required {
        findings.push(Finding::with_detail(
            Code::R05,
            format!(
                "required {} bytes, available {} bytes; Graft needs room up to where the source's last partition ends, however little space is used",
                required, destination.capacity_bytes
            ),
        ));
    }

    if destination.dynamic || destination.storage_spaces {
        findings.push(Finding::with_detail(
            Code::R09,
            "the destination is a dynamic disk or belongs to a storage pool".to_string(),
        ));
    }

    if destination.sector_size != source.disk.sector_size {
        findings.push(Finding::with_detail(
            Code::R10,
            format!(
                "source {} bytes, destination {} bytes",
                source.disk.sector_size, destination.sector_size
            ),
        ));
    } else if !matches!(destination.sector_size, 512 | 4096) {
        findings.push(Finding::with_detail(
            Code::R10,
            format!("unsupported {} bytes", destination.sector_size),
        ));
    }

    if destination.read_only {
        findings.push(Finding::new(Code::R16));
    }

    if destination.serial.trim().is_empty() {
        findings.push(Finding::with_detail(
            Code::R18,
            "the destination reports no serial number, so it cannot be confirmed".to_string(),
        ));
    }

    findings
}

pub fn evaluate(
    source: &SourceFacts,
    destination: &DiskFacts,
    request: &Request,
    plan: Option<&LayoutPlan>,
) -> Decision {
    let mut findings = Vec::new();

    if source.disk.index == destination.index || request.source_index == request.destination_index {
        findings.push(Finding::with_detail(
            Code::R01,
            format!(
                "source disk {} and destination disk {}",
                source.disk.index, destination.index
            ),
        ));
    }

    findings.extend(source_refusals(source));
    findings.extend(destination_refusals(source, destination, plan));

    if request.evidence_on_source_or_destination {
        findings.push(Finding::new(Code::R17));
    }

    if !destination.serial.trim().is_empty()
        && !request.destination_serial_expected.is_empty()
        && !request
            .destination_serial_expected
            .eq_ignore_ascii_case(&destination.serial)
    {
        findings.push(Finding::with_detail(
            Code::R18,
            format!(
                "expected `{}`, found `{}`",
                request.destination_serial_expected, destination.serial
            ),
        ));
    }

    if request.run_lock_held {
        findings.push(Finding::new(Code::R19));
    }

    let required = required_bytes(source, plan);

    if destination.removable || destination.bus == crate::facts::BusType::Usb {
        findings.push(Finding::new(Code::W01));
    }

    if !source.secure_boot {
        findings.push(Finding::new(Code::W02));
    }

    if destination.partition_style == PartitionStyle::Unknown {
        findings.push(Finding::new(Code::W03));
    }

    if let Some(ratio) = source.windows_used_ratio_percent() {
        if ratio > 80 {
            findings.push(Finding::with_detail(
                Code::W04,
                format!("{ratio} percent used"),
            ));
        }
    }

    if source.disk.smart_flagged {
        findings.push(Finding::new(Code::W05));
    }

    if destination.capacity_bytes > required.saturating_mul(2) {
        findings.push(Finding::with_detail(
            Code::W06,
            format!(
                "{} bytes remain unallocated",
                destination.capacity_bytes - required
            ),
        ));
    }

    if source.virtual_machine {
        findings.push(Finding::new(Code::W07));
    }

    if destination.bus != source.disk.bus {
        findings.push(Finding::with_detail(
            Code::W08,
            format!(
                "source {}, destination {}",
                source.disk.bus.as_str(),
                destination.bus.as_str()
            ),
        ));
    }

    if source.windows_build > MAX_WINDOWS_BUILD {
        findings.push(Finding::with_detail(
            Code::W09,
            format!("build {}", source.windows_build),
        ));
    }

    findings.sort_by_key(|finding| finding.code);
    findings.dedup_by(|left, right| left.code == right.code);
    let allowed = !findings
        .iter()
        .any(|finding| finding.severity == Severity::Refusal);
    Decision { findings, allowed }
}

pub fn refusal_codes_documented(document: &str) -> bool {
    Code::ALL
        .iter()
        .all(|code| document.contains(code.as_str()))
}
