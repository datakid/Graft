use crate::error::WinError;
use crate::ffi::last_error;
use std::ptr;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};

#[derive(Debug)]
pub struct Handle {
    raw: HANDLE,
}

impl Handle {
    pub(crate) unsafe fn from_raw(api: &'static str, raw: HANDLE) -> Result<Handle, WinError> {
        if raw.is_null() || raw == INVALID_HANDLE_VALUE {
            return Err(WinError::new(api, last_error(), "call returned no handle"));
        }
        Ok(Handle { raw })
    }

    pub(crate) fn raw(&self) -> HANDLE {
        self.raw
    }

    pub fn close(mut self) -> Result<(), WinError> {
        self.close_once()
    }

    fn close_once(&mut self) -> Result<(), WinError> {
        let raw = std::mem::replace(&mut self.raw, ptr::null_mut());
        if raw.is_null() {
            return Ok(());
        }
        let closed = unsafe { CloseHandle(raw) };
        if closed == 0 {
            return Err(WinError::new("CloseHandle", last_error(), "handle close"));
        }
        Ok(())
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        let _ = self.close_once();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Mutex, MutexGuard};
    use windows_sys::Win32::Foundation::{
        GetHandleInformation, SetLastError, ERROR_INVALID_HANDLE,
    };
    use windows_sys::Win32::System::Threading::CreateEventW;

    static SERIAL: Mutex<()> = Mutex::new(());

    fn serialised() -> MutexGuard<'static, ()> {
        SERIAL
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn new_event() -> HANDLE {
        let raw = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
        assert!(!raw.is_null());
        raw
    }

    fn is_open(raw: HANDLE) -> bool {
        let mut flags = 0u32;
        unsafe { GetHandleInformation(raw, &mut flags) != 0 }
    }

    #[test]
    fn u_handle_null_is_rejected_with_the_last_error() {
        let _guard = serialised();
        unsafe { SetLastError(ERROR_INVALID_HANDLE) };
        let error = unsafe { Handle::from_raw("CreateEventW", ptr::null_mut()) }.unwrap_err();
        assert_eq!(error.api(), "CreateEventW");
        assert_eq!(error.code(), ERROR_INVALID_HANDLE);
        assert_eq!(error.context(), "call returned no handle");
    }

    #[test]
    fn u_handle_invalid_handle_value_is_rejected_with_the_last_error() {
        let _guard = serialised();
        unsafe { SetLastError(5) };
        let error = unsafe { Handle::from_raw("CreateFileW", INVALID_HANDLE_VALUE) }.unwrap_err();
        assert_eq!(error.api(), "CreateFileW");
        assert_eq!(error.code(), 5);
    }

    #[test]
    fn u_handle_close_releases_the_kernel_handle() {
        let _guard = serialised();
        let raw = new_event();
        let handle = unsafe { Handle::from_raw("CreateEventW", raw) }.expect("wrap");
        assert!(is_open(raw));
        handle.close().expect("close");
        assert!(!is_open(raw));
    }

    #[test]
    fn u_handle_drop_releases_the_kernel_handle() {
        let _guard = serialised();
        let raw = new_event();
        let handle = unsafe { Handle::from_raw("CreateEventW", raw) }.expect("wrap");
        assert!(is_open(raw));
        drop(handle);
        assert!(!is_open(raw));
    }

    #[test]
    fn u_handle_close_of_an_externally_closed_handle_reports_the_os_error() {
        let _guard = serialised();
        let raw = new_event();
        let handle = unsafe { Handle::from_raw("CreateEventW", raw) }.expect("wrap");
        assert_ne!(unsafe { CloseHandle(raw) }, 0);
        let error = handle.close().unwrap_err();
        assert_eq!(error.api(), "CloseHandle");
        assert_eq!(error.code(), ERROR_INVALID_HANDLE);
    }
}
