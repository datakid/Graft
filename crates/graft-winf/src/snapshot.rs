use crate::device::WinDisk;
use crate::error::WinError;
use crate::ffi::last_error;
use crate::vss_abi::{
    async_outcome, hresult_text, retries_writer, snapshot_volume_name, volume_device_path,
    writer_verdict, AsyncOutcome, Deadline, Hresult, IVssAsync, IVssBackupComponents, VssGuid,
    VssSnapshotProp, WriterVerdict, VSS_BT_COPY, VSS_CTX_BACKUP, VSS_OBJECT_SNAPSHOT_SET,
};
use graft_engine::snapshot::{SnapshotError, SnapshotProvider, SnapshotSet};
use std::ffi::c_void;
use std::ptr;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{
    FreeLibrary, SysFreeString, ERROR_INVALID_NAME, HMODULE, S_FALSE, S_OK,
};
use windows_sys::Win32::System::Com::{
    CoInitializeEx, CoInitializeSecurity, CoUninitialize, COINIT_MULTITHREADED, EOAC_NONE,
    RPC_C_AUTHN_LEVEL_PKT_PRIVACY, RPC_C_IMP_LEVEL_IDENTIFY,
};
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};

const RPC_E_CHANGED_MODE: Hresult = 0x8001_0106u32 as i32;
const RPC_E_TOO_LATE: Hresult = 0x8001_0119u32 as i32;
const WAIT_SLICE_MS: u32 = 250;
const FINISH_STEP_TIMEOUT: Duration = Duration::from_secs(120);
const WRITER_RETRY_PAUSE: Duration = Duration::from_secs(10);

type CreateComponentsFn = unsafe extern "system" fn(*mut *mut IVssBackupComponents) -> Hresult;
type FreePropertiesFn = unsafe extern "system" fn(*mut VssSnapshotProp);

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn create_failed(error: impl std::fmt::Display) -> SnapshotError {
    SnapshotError::CreateFailed(error.to_string())
}

fn check(api: &'static str, hresult: Hresult, context: &str) -> Result<(), SnapshotError> {
    if hresult < 0 {
        Err(create_failed(WinError::new(api, hresult as u32, context)))
    } else {
        Ok(())
    }
}

struct ComApartment {
    uninitialise: bool,
}

static SECURITY: OnceLock<Hresult> = OnceLock::new();

impl ComApartment {
    fn enter() -> Result<ComApartment, WinError> {
        let result = unsafe { CoInitializeEx(ptr::null(), COINIT_MULTITHREADED as u32) };
        let uninitialise = match result {
            RPC_E_CHANGED_MODE => false,
            S_OK | S_FALSE => true,
            other if other < 0 => {
                return Err(WinError::new(
                    "CoInitializeEx",
                    other as u32,
                    "multithreaded",
                ))
            }
            _ => true,
        };
        let apartment = ComApartment { uninitialise };
        let security = *SECURITY.get_or_init(|| unsafe {
            CoInitializeSecurity(
                ptr::null_mut(),
                -1,
                ptr::null(),
                ptr::null(),
                RPC_C_AUTHN_LEVEL_PKT_PRIVACY,
                RPC_C_IMP_LEVEL_IDENTIFY,
                ptr::null(),
                EOAC_NONE as u32,
                ptr::null(),
            )
        });
        if security < 0 && security != RPC_E_TOO_LATE {
            return Err(WinError::new(
                "CoInitializeSecurity",
                security as u32,
                "process security",
            ));
        }
        Ok(apartment)
    }
}

impl Drop for ComApartment {
    fn drop(&mut self) {
        if self.uninitialise {
            unsafe { CoUninitialize() };
        }
    }
}

struct VssLibrary {
    module: HMODULE,
    create: CreateComponentsFn,
    free_properties: FreePropertiesFn,
}

impl VssLibrary {
    fn load() -> Result<VssLibrary, WinError> {
        let name = wide("vssapi.dll");
        let module =
            unsafe { LoadLibraryExW(name.as_ptr(), ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) };
        if module.is_null() {
            return Err(WinError::new("LoadLibraryExW", last_error(), "vssapi.dll"));
        }
        let create =
            unsafe { GetProcAddress(module, c"CreateVssBackupComponentsInternal".as_ptr().cast()) };
        let free_properties =
            unsafe { GetProcAddress(module, c"VssFreeSnapshotPropertiesInternal".as_ptr().cast()) };
        let (Some(create), Some(free_properties)) = (create, free_properties) else {
            let code = last_error();
            unsafe { FreeLibrary(module) };
            return Err(WinError::new(
                "GetProcAddress",
                code,
                "CreateVssBackupComponentsInternal or VssFreeSnapshotPropertiesInternal",
            ));
        };
        let create = unsafe {
            std::mem::transmute::<unsafe extern "system" fn() -> isize, CreateComponentsFn>(create)
        };
        let free_properties = unsafe {
            std::mem::transmute::<unsafe extern "system" fn() -> isize, FreePropertiesFn>(
                free_properties,
            )
        };
        Ok(VssLibrary {
            module,
            create,
            free_properties,
        })
    }
}

impl Drop for VssLibrary {
    fn drop(&mut self) {
        unsafe { FreeLibrary(self.module) };
    }
}

struct Components {
    raw: *mut IVssBackupComponents,
}

impl Components {
    fn create(library: &VssLibrary) -> Result<Components, SnapshotError> {
        let mut raw: *mut IVssBackupComponents = ptr::null_mut();
        let result = unsafe { (library.create)(&mut raw) };
        check(
            "CreateVssBackupComponentsInternal",
            result,
            "backup components",
        )?;
        if raw.is_null() {
            return Err(create_failed(WinError::new(
                "CreateVssBackupComponentsInternal",
                result as u32,
                "no interface returned",
            )));
        }
        Ok(Components { raw })
    }

    fn this(&self) -> *mut c_void {
        self.raw.cast()
    }

    fn initialize(&self) -> Result<(), SnapshotError> {
        let result =
            unsafe { ((*(*self.raw).vtbl).initialize_for_backup)(self.this(), ptr::null_mut()) };
        check("InitializeForBackup", result, "backup components")
    }

    fn set_context(&self) -> Result<(), SnapshotError> {
        let result = unsafe { ((*(*self.raw).vtbl).set_context)(self.this(), VSS_CTX_BACKUP) };
        check("SetContext", result, "VSS_CTX_BACKUP")
    }

    fn set_backup_state(&self) -> Result<(), SnapshotError> {
        let result =
            unsafe { ((*(*self.raw).vtbl).set_backup_state)(self.this(), 0, 1, VSS_BT_COPY, 0) };
        check("SetBackupState", result, "VSS_BT_COPY")
    }

    fn gather_writer_metadata(&self) -> Result<AsyncOperation, SnapshotError> {
        let mut operation: *mut c_void = ptr::null_mut();
        let result =
            unsafe { ((*(*self.raw).vtbl).gather_writer_metadata)(self.this(), &mut operation) };
        check("GatherWriterMetadata", result, "asynchronous start")?;
        AsyncOperation::new("GatherWriterMetadata", operation)
    }

    fn start_snapshot_set(&self) -> Result<VssGuid, SnapshotError> {
        let mut set_id = VssGuid::NULL;
        let result = unsafe { ((*(*self.raw).vtbl).start_snapshot_set)(self.this(), &mut set_id) };
        check("StartSnapshotSet", result, "snapshot set")?;
        Ok(set_id)
    }

    fn add_to_snapshot_set(&self, volume: &str) -> Result<VssGuid, SnapshotError> {
        let name = wide(volume);
        let mut snapshot_id = VssGuid::NULL;
        let result = unsafe {
            ((*(*self.raw).vtbl).add_to_snapshot_set)(
                self.this(),
                name.as_ptr(),
                VssGuid::NULL,
                &mut snapshot_id,
            )
        };
        check("AddToSnapshotSet", result, volume)?;
        Ok(snapshot_id)
    }

    fn prepare_for_backup(&self) -> Result<AsyncOperation, SnapshotError> {
        let mut operation: *mut c_void = ptr::null_mut();
        let result =
            unsafe { ((*(*self.raw).vtbl).prepare_for_backup)(self.this(), &mut operation) };
        check("PrepareForBackup", result, "asynchronous start")?;
        AsyncOperation::new("PrepareForBackup", operation)
    }

    fn do_snapshot_set(&self) -> Result<AsyncOperation, SnapshotError> {
        let mut operation: *mut c_void = ptr::null_mut();
        let result = unsafe { ((*(*self.raw).vtbl).do_snapshot_set)(self.this(), &mut operation) };
        check("DoSnapshotSet", result, "asynchronous start")?;
        AsyncOperation::new("DoSnapshotSet", operation)
    }

    fn gather_writer_status(&self) -> Result<AsyncOperation, SnapshotError> {
        let mut operation: *mut c_void = ptr::null_mut();
        let result =
            unsafe { ((*(*self.raw).vtbl).gather_writer_status)(self.this(), &mut operation) };
        check("GatherWriterStatus", result, "asynchronous start")?;
        AsyncOperation::new("GatherWriterStatus", operation)
    }

    fn writer_status_count(&self) -> Result<u32, SnapshotError> {
        let mut count = 0u32;
        let result =
            unsafe { ((*(*self.raw).vtbl).get_writer_status_count)(self.this(), &mut count) };
        check("GetWriterStatusCount", result, "writers")?;
        Ok(count)
    }

    fn writer_status(&self, index: u32) -> Result<WriterStatus, SnapshotError> {
        let mut instance = VssGuid::NULL;
        let mut writer = VssGuid::NULL;
        let mut name: *mut u16 = ptr::null_mut();
        let mut state = 0i32;
        let mut failure: Hresult = 0;
        let result = unsafe {
            ((*(*self.raw).vtbl).get_writer_status)(
                self.this(),
                index,
                &mut instance,
                &mut writer,
                &mut name,
                &mut state,
                &mut failure,
            )
        };
        check("GetWriterStatus", result, "writer")?;
        let text = bstr_to_string(name);
        if !name.is_null() {
            unsafe { SysFreeString(name) };
        }
        Ok(WriterStatus {
            name: text,
            state,
            failure,
        })
    }

    fn free_writer_status(&self) {
        let _ = unsafe { ((*(*self.raw).vtbl).free_writer_status)(self.this()) };
    }

    fn snapshot_device(
        &self,
        library: &VssLibrary,
        snapshot_id: VssGuid,
    ) -> Result<String, SnapshotError> {
        let mut properties = VssSnapshotProp::default();
        let result = unsafe {
            ((*(*self.raw).vtbl).get_snapshot_properties)(self.this(), snapshot_id, &mut properties)
        };
        check("GetSnapshotProperties", result, "snapshot")?;
        let device = bstr_to_string(properties.snapshot_device_object);
        unsafe { (library.free_properties)(&mut properties) };
        if device.is_empty() {
            return Err(create_failed(WinError::new(
                "GetSnapshotProperties",
                result as u32,
                "no snapshot device object",
            )));
        }
        Ok(device)
    }

    fn backup_complete(&self) -> Result<AsyncOperation, SnapshotError> {
        let mut operation: *mut c_void = ptr::null_mut();
        let result = unsafe { ((*(*self.raw).vtbl).backup_complete)(self.this(), &mut operation) };
        check("BackupComplete", result, "asynchronous start")?;
        AsyncOperation::new("BackupComplete", operation)
    }

    fn delete_snapshots(&self, set_id: VssGuid) -> Result<(), SnapshotError> {
        let mut deleted = 0i32;
        let mut not_deleted = VssGuid::NULL;
        let result = unsafe {
            ((*(*self.raw).vtbl).delete_snapshots)(
                self.this(),
                set_id,
                VSS_OBJECT_SNAPSHOT_SET,
                1,
                &mut deleted,
                &mut not_deleted,
            )
        };
        check("DeleteSnapshots", result, "snapshot set")
    }
}

impl Drop for Components {
    fn drop(&mut self) {
        let _ = unsafe { ((*(*self.raw).vtbl).release)(self.this()) };
    }
}

struct WriterStatus {
    name: String,
    state: i32,
    failure: Hresult,
}

fn bstr_to_string(text: *const u16) -> String {
    if text.is_null() {
        return String::new();
    }
    let mut length = 0usize;
    while unsafe { *text.add(length) } != 0 {
        length += 1;
    }
    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(text, length) })
}

struct AsyncOperation {
    api: &'static str,
    raw: *mut IVssAsync,
}

impl AsyncOperation {
    fn new(api: &'static str, raw: *mut c_void) -> Result<AsyncOperation, SnapshotError> {
        if raw.is_null() {
            return Err(create_failed(WinError::new(
                api,
                0,
                "no asynchronous object returned",
            )));
        }
        Ok(AsyncOperation {
            api,
            raw: raw.cast(),
        })
    }

    fn wait(self, deadline: &Deadline) -> Result<(), SnapshotError> {
        loop {
            let _ = unsafe { ((*(*self.raw).vtbl).wait)(self.raw.cast(), WAIT_SLICE_MS) };
            let mut status: Hresult = 0;
            let mut reserved = 0i32;
            let query = unsafe {
                ((*(*self.raw).vtbl).query_status)(self.raw.cast(), &mut status, &mut reserved)
            };
            match async_outcome(query, status, deadline.left(Instant::now()).is_zero()) {
                AsyncOutcome::Pending => continue,
                AsyncOutcome::Finished => return Ok(()),
                AsyncOutcome::Cancelled => {
                    return Err(create_failed(WinError::new(
                        self.api,
                        status as u32,
                        "the operation was cancelled",
                    )))
                }
                AsyncOutcome::Failed(hresult) => {
                    return Err(create_failed(WinError::new(
                        self.api,
                        hresult as u32,
                        "the asynchronous operation failed",
                    )))
                }
                AsyncOutcome::TimedOut => {
                    let _ = unsafe { ((*(*self.raw).vtbl).cancel)(self.raw.cast()) };
                    return Err(create_failed(deadline.overrun(self.api)));
                }
            }
        }
    }
}

impl Drop for AsyncOperation {
    fn drop(&mut self) {
        let _ = unsafe { ((*(*self.raw).vtbl).release)(self.raw.cast()) };
    }
}

struct Active {
    components: Components,
    set_id: VssGuid,
    taken: bool,
}

impl Active {
    fn delete(&mut self) -> Result<(), SnapshotError> {
        if !self.taken {
            return Ok(());
        }
        self.taken = false;
        self.components.delete_snapshots(self.set_id)
    }

    fn finish(&mut self) -> Result<(), SnapshotError> {
        if !self.taken {
            return Ok(());
        }
        let complete = self.components.backup_complete().and_then(|operation| {
            operation.wait(&Deadline::new(Instant::now(), FINISH_STEP_TIMEOUT))
        });
        let deleted = self.delete();
        complete.and(deleted)
    }
}

impl Drop for Active {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

pub struct WinSnapshotProvider {
    active: Option<Active>,
    library: VssLibrary,
    volumes: Vec<String>,
    _apartment: ComApartment,
}

impl WinSnapshotProvider {
    pub fn new<S: AsRef<str>>(volumes: &[S]) -> Result<WinSnapshotProvider, WinError> {
        if volumes.is_empty() {
            return Err(WinError::new(
                "AddToSnapshotSet",
                ERROR_INVALID_NAME,
                "no volume to snapshot",
            ));
        }
        let mut names = Vec::with_capacity(volumes.len());
        for volume in volumes {
            let text = volume.as_ref();
            let name = snapshot_volume_name(text).ok_or_else(|| {
                WinError::new(
                    "AddToSnapshotSet",
                    ERROR_INVALID_NAME,
                    format!(
                        r"{text} is not a drive root such as S:\ or a volume path such as \\?\Volume{{GUID}}\"
                    ),
                )
            })?;
            names.push(name);
        }
        let apartment = ComApartment::enter()?;
        let library = VssLibrary::load()?;
        Ok(WinSnapshotProvider {
            active: None,
            library,
            volumes: names,
            _apartment: apartment,
        })
    }

    fn check_writers(
        components: &Components,
        deadline: &Deadline,
        failure: &mut Option<Hresult>,
    ) -> Result<(), SnapshotError> {
        components.gather_writer_status()?.wait(deadline)?;
        let outcome = (|| {
            for index in 0..components.writer_status_count()? {
                let status = components.writer_status(index)?;
                match writer_verdict(status.state) {
                    WriterVerdict::NotFailed => {}
                    WriterVerdict::Failed => {
                        *failure = Some(status.failure);
                        return Err(SnapshotError::WriterFailed {
                            writer: status.name,
                            message: format!(
                                "state {}, HRESULT {}",
                                status.state,
                                hresult_text(status.failure)
                            ),
                        });
                    }
                    WriterVerdict::Invalid => {
                        return Err(create_failed(WinError::new(
                            "GetWriterStatus",
                            status.state as u32,
                            format!("writer {} reports an unknown state", status.name),
                        )))
                    }
                }
            }
            Ok(())
        })();
        components.free_writer_status();
        outcome
    }

    fn build(
        &mut self,
        deadline: &Deadline,
        failure: &mut Option<Hresult>,
    ) -> Result<Vec<String>, SnapshotError> {
        let components = Components::create(&self.library)?;
        components.initialize()?;
        components.set_context()?;
        components.set_backup_state()?;
        components.gather_writer_metadata()?.wait(deadline)?;
        let set_id = components.start_snapshot_set()?;
        let mut snapshot_ids = Vec::with_capacity(self.volumes.len());
        for volume in &self.volumes {
            snapshot_ids.push(components.add_to_snapshot_set(volume)?);
        }
        let mut active = Active {
            components,
            set_id,
            taken: false,
        };
        active.components.prepare_for_backup()?.wait(deadline)?;
        active.taken = true;
        active.components.do_snapshot_set()?.wait(deadline)?;
        WinSnapshotProvider::check_writers(&active.components, deadline, failure)?;
        let mut devices = Vec::with_capacity(snapshot_ids.len());
        for snapshot_id in snapshot_ids {
            devices.push(
                active
                    .components
                    .snapshot_device(&self.library, snapshot_id)?,
            );
        }
        if deadline.left(Instant::now()).is_zero() {
            return Err(create_failed(deadline.overrun("GetSnapshotProperties")));
        }
        self.active = Some(active);
        Ok(devices)
    }
}

fn open_devices(
    device_paths: &[String],
    volumes: &[String],
) -> Result<Vec<WinDisk>, SnapshotError> {
    let mut devices = Vec::with_capacity(device_paths.len());
    for (device_path, volume) in device_paths.iter().zip(volumes) {
        let volume_device = volume_device_path(volume)
            .ok_or_else(|| create_failed("the volume name has no device path"))?;
        devices.push(WinDisk::open_snapshot(device_path, &volume_device).map_err(create_failed)?);
    }
    Ok(devices)
}

impl SnapshotProvider for WinSnapshotProvider {
    type Device = WinDisk;

    fn create(&mut self, timeout: Duration) -> Result<SnapshotSet<WinDisk>, SnapshotError> {
        if self.active.is_some() {
            return Err(create_failed("a snapshot of this provider is still held"));
        }
        let deadline = Deadline::new(Instant::now(), timeout);
        let mut attempt = 1;
        let device_paths = loop {
            let mut failure = None;
            match self.build(&deadline, &mut failure) {
                Ok(device_paths) => break device_paths,
                Err(_)
                    if retries_writer(failure, attempt)
                        && deadline.left(Instant::now()) > WRITER_RETRY_PAUSE =>
                {
                    attempt += 1;
                    std::thread::sleep(WRITER_RETRY_PAUSE);
                }
                Err(error) => return Err(error),
            }
        };
        let id = match &self.active {
            Some(active) => active.set_id.to_braced(),
            None => return Err(create_failed("snapshot set was not recorded")),
        };
        match open_devices(&device_paths, &self.volumes) {
            Ok(devices) => Ok(SnapshotSet { id, devices }),
            Err(error) => {
                self.active = None;
                Err(error)
            }
        }
    }

    fn release(&mut self, id: &str) -> Result<(), SnapshotError> {
        let Some(mut active) = self.active.take() else {
            return Ok(());
        };
        if active.set_id.to_braced() != id {
            let message = format!("snapshot set {id} is not the one this provider holds");
            self.active = Some(active);
            return Err(SnapshotError::ReleaseFailed(message));
        }
        active
            .finish()
            .map_err(|error| SnapshotError::ReleaseFailed(error.to_string()))
    }
}
