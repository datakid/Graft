use core::ffi::c_void;
use std::time::{Duration, Instant};

pub type Hresult = i32;

pub const VSS_CTX_BACKUP: i32 = 0;
pub const VSS_BT_COPY: i32 = 5;
pub const VSS_OBJECT_SNAPSHOT_SET: i32 = 2;
pub const VSS_OBJECT_SNAPSHOT: i32 = 3;
pub const VSS_WS_STABLE: i32 = 1;
pub const VSS_WS_FAILED_AT_IDENTIFY: i32 = 6;
pub const VSS_WS_FAILED_AT_BACKUPSHUTDOWN: i32 = 15;
pub const VSS_WS_COUNT: i32 = 16;
pub const VSS_E_WRITERERROR_OUTOFRESOURCES: Hresult = 0x8004_23F1u32 as i32;
pub const VSS_E_WRITERERROR_TIMEOUT: Hresult = 0x8004_23F2u32 as i32;
pub const VSS_E_WRITERERROR_RETRYABLE: Hresult = 0x8004_23F3u32 as i32;
pub const WRITER_ATTEMPTS: u32 = 3;
pub const VSS_S_ASYNC_PENDING: Hresult = 0x0004_2309;
pub const VSS_S_ASYNC_FINISHED: Hresult = 0x0004_230A;
pub const VSS_S_ASYNC_CANCELLED: Hresult = 0x0004_230B;

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VssGuid {
    pub data1: u32,
    pub data2: u16,
    pub data3: u16,
    pub data4: [u8; 8],
}

impl VssGuid {
    pub const NULL: VssGuid = VssGuid {
        data1: 0,
        data2: 0,
        data3: 0,
        data4: [0; 8],
    };

    pub fn to_braced(&self) -> String {
        format!(
            "{{{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
            self.data1,
            self.data2,
            self.data3,
            self.data4[0],
            self.data4[1],
            self.data4[2],
            self.data4[3],
            self.data4[4],
            self.data4[5],
            self.data4[6],
            self.data4[7],
        )
    }

    pub fn parse_braced(text: &str) -> Option<VssGuid> {
        let inner = text.strip_prefix('{')?.strip_suffix('}')?;
        let parts: Vec<&str> = inner.split('-').collect();
        let lengths = [8usize, 4, 4, 4, 12];
        if parts.len() != 5
            || parts.iter().zip(lengths).any(|(part, length)| {
                part.len() != length || !part.bytes().all(|b| b.is_ascii_hexdigit())
            })
        {
            return None;
        }
        let tail = format!("{}{}", parts[3], parts[4]);
        let mut data4 = [0u8; 8];
        for (index, slot) in data4.iter_mut().enumerate() {
            *slot = u8::from_str_radix(&tail[index * 2..index * 2 + 2], 16).ok()?;
        }
        Some(VssGuid {
            data1: u32::from_str_radix(parts[0], 16).ok()?,
            data2: u16::from_str_radix(parts[1], 16).ok()?,
            data3: u16::from_str_radix(parts[2], 16).ok()?,
            data4,
        })
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct VssSnapshotProp {
    pub snapshot_id: VssGuid,
    pub snapshot_set_id: VssGuid,
    pub snapshots_count: i32,
    pub snapshot_device_object: *mut u16,
    pub original_volume_name: *mut u16,
    pub originating_machine: *mut u16,
    pub service_machine: *mut u16,
    pub exposed_name: *mut u16,
    pub exposed_path: *mut u16,
    pub provider_id: VssGuid,
    pub snapshot_attributes: i32,
    pub creation_timestamp: i64,
    pub status: i32,
}

impl Default for VssSnapshotProp {
    fn default() -> VssSnapshotProp {
        VssSnapshotProp {
            snapshot_id: VssGuid::NULL,
            snapshot_set_id: VssGuid::NULL,
            snapshots_count: 0,
            snapshot_device_object: core::ptr::null_mut(),
            original_volume_name: core::ptr::null_mut(),
            originating_machine: core::ptr::null_mut(),
            service_machine: core::ptr::null_mut(),
            exposed_name: core::ptr::null_mut(),
            exposed_path: core::ptr::null_mut(),
            provider_id: VssGuid::NULL,
            snapshot_attributes: 0,
            creation_timestamp: 0,
            status: 0,
        }
    }
}

macro_rules! vtable {
    ($name:ident, $table:ident { $($field:ident: $ty:ty),+ $(,)? }) => {
        #[repr(C)]
        pub struct $name {
            $(pub $field: $ty),+
        }

        pub const $table: &[(&str, usize)] = &[
            $((stringify!($field), core::mem::offset_of!($name, $field))),+
        ];
    };
}

vtable!(IVssBackupComponentsVtbl, BACKUP_COMPONENTS_SLOTS {
        query_interface: unsafe extern "system" fn(*mut c_void, *const VssGuid, *mut *mut c_void) -> Hresult,
        add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        get_writer_components_count: *const c_void,
        get_writer_components: *const c_void,
        initialize_for_backup: unsafe extern "system" fn(*mut c_void, *mut u16) -> Hresult,
        set_backup_state: unsafe extern "system" fn(*mut c_void, u8, u8, i32, u8) -> Hresult,
        initialize_for_restore: *const c_void,
        set_restore_state: *const c_void,
        gather_writer_metadata: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> Hresult,
        get_writer_metadata_count: *const c_void,
        get_writer_metadata: *const c_void,
        free_writer_metadata: *const c_void,
        add_component: *const c_void,
        prepare_for_backup: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> Hresult,
        abort_backup: unsafe extern "system" fn(*mut c_void) -> Hresult,
        gather_writer_status: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> Hresult,
        get_writer_status_count: unsafe extern "system" fn(*mut c_void, *mut u32) -> Hresult,
        free_writer_status: unsafe extern "system" fn(*mut c_void) -> Hresult,
        get_writer_status: unsafe extern "system" fn(*mut c_void, u32, *mut VssGuid, *mut VssGuid, *mut *mut u16, *mut i32, *mut Hresult) -> Hresult,
        set_backup_succeeded: *const c_void,
        set_backup_options: *const c_void,
        set_selected_for_restore: *const c_void,
        set_restore_options: *const c_void,
        set_additional_restores: *const c_void,
        set_previous_backup_stamp: *const c_void,
        save_as_x_m_l: *const c_void,
        backup_complete: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> Hresult,
        add_alternative_location_mapping: *const c_void,
        add_restore_subcomponent: *const c_void,
        set_file_restore_status: *const c_void,
        add_new_target: *const c_void,
        set_ranges_file_path: *const c_void,
        pre_restore: *const c_void,
        post_restore: *const c_void,
        set_context: unsafe extern "system" fn(*mut c_void, i32) -> Hresult,
        start_snapshot_set: unsafe extern "system" fn(*mut c_void, *mut VssGuid) -> Hresult,
        add_to_snapshot_set: unsafe extern "system" fn(*mut c_void, *const u16, VssGuid, *mut VssGuid) -> Hresult,
        do_snapshot_set: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> Hresult,
        delete_snapshots: unsafe extern "system" fn(*mut c_void, VssGuid, i32, i32, *mut i32, *mut VssGuid) -> Hresult,
        import_snapshots: *const c_void,
        break_snapshot_set: *const c_void,
        get_snapshot_properties: unsafe extern "system" fn(*mut c_void, VssGuid, *mut VssSnapshotProp) -> Hresult,
        query: *const c_void,
        is_volume_supported: *const c_void,
        disable_writer_classes: *const c_void,
        enable_writer_classes: *const c_void,
        disable_writer_instances: *const c_void,
        expose_snapshot: *const c_void,
        revert_to_snapshot: *const c_void,
        query_revert_status: *const c_void
});

vtable!(IVssAsyncVtbl, ASYNC_SLOTS {
        query_interface: unsafe extern "system" fn(*mut c_void, *const VssGuid, *mut *mut c_void) -> Hresult,
        add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        cancel: unsafe extern "system" fn(*mut c_void) -> Hresult,
        wait: unsafe extern "system" fn(*mut c_void, u32) -> Hresult,
        query_status: unsafe extern "system" fn(*mut c_void, *mut Hresult, *mut i32) -> Hresult
});

#[repr(C)]
pub struct IVssBackupComponents {
    pub vtbl: *const IVssBackupComponentsVtbl,
}

#[repr(C)]
pub struct IVssAsync {
    pub vtbl: *const IVssAsyncVtbl,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriterVerdict {
    NotFailed,
    Failed,
    Invalid,
}

pub fn writer_verdict(state: i32) -> WriterVerdict {
    match state {
        VSS_WS_FAILED_AT_IDENTIFY..=VSS_WS_FAILED_AT_BACKUPSHUTDOWN => WriterVerdict::Failed,
        0..=5 => WriterVerdict::NotFailed,
        _ => WriterVerdict::Invalid,
    }
}

pub fn retries_writer(failure: Option<Hresult>, attempt: u32) -> bool {
    matches!(
        failure,
        Some(
            VSS_E_WRITERERROR_OUTOFRESOURCES
                | VSS_E_WRITERERROR_TIMEOUT
                | VSS_E_WRITERERROR_RETRYABLE
        )
    ) && attempt < WRITER_ATTEMPTS
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AsyncOutcome {
    Pending,
    Finished,
    Cancelled,
    Failed(Hresult),
    TimedOut,
}

pub fn async_outcome(
    query_result: Hresult,
    status: Hresult,
    deadline_passed: bool,
) -> AsyncOutcome {
    if query_result < 0 {
        return AsyncOutcome::Failed(query_result);
    }
    match status {
        VSS_S_ASYNC_FINISHED => AsyncOutcome::Finished,
        VSS_S_ASYNC_CANCELLED => AsyncOutcome::Cancelled,
        VSS_S_ASYNC_PENDING if deadline_passed => AsyncOutcome::TimedOut,
        VSS_S_ASYNC_PENDING => AsyncOutcome::Pending,
        other => AsyncOutcome::Failed(other),
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Deadline {
    started: Instant,
    limit: Duration,
}

impl Deadline {
    pub fn new(started: Instant, limit: Duration) -> Deadline {
        Deadline { started, limit }
    }

    pub fn left(&self, now: Instant) -> Duration {
        self.limit
            .saturating_sub(now.saturating_duration_since(self.started))
    }

    pub fn overrun(&self, step: &str) -> String {
        format!(
            "{step} did not finish within the {} s snapshot timeout",
            self.limit.as_secs()
        )
    }
}

pub fn snapshot_volume_root(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    if bytes.len() == 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\' {
        Some(format!("{}:\\", (bytes[0] as char).to_ascii_uppercase()))
    } else {
        None
    }
}

pub fn snapshot_volume_name(text: &str) -> Option<String> {
    if let Some(root) = snapshot_volume_root(text) {
        return Some(root);
    }
    let guid = text
        .strip_prefix(r"\\?\Volume{")?
        .trim_end_matches('\\')
        .strip_suffix('}')?;
    let shaped = guid.len() == 36
        && guid.bytes().enumerate().all(|(index, byte)| {
            if matches!(index, 8 | 13 | 18 | 23) {
                byte == b'-'
            } else {
                byte.is_ascii_hexdigit()
            }
        });
    shaped.then(|| format!(r"\\?\Volume{{{guid}}}\"))
}

pub fn hresult_text(hresult: Hresult) -> String {
    format!("0x{:08X}", hresult as u32)
}

pub fn volume_device_path(root: &str) -> Option<String> {
    let name = snapshot_volume_name(root)?;
    match snapshot_volume_root(&name) {
        Some(drive) => Some(format!("\\\\.\\{}:", &drive[..1])),
        None => Some(name.trim_end_matches('\\').to_string()),
    }
}
