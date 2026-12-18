use windows_sys::Win32::Foundation::GetLastError;

pub(crate) fn last_error() -> u32 {
    unsafe { GetLastError() }
}
