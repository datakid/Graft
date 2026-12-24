use crate::error::WinError;
use windows_sys::Win32::Foundation::ERROR_INVALID_PARAMETER;
use windows_sys::Win32::Security::Cryptography::{
    BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG,
};

pub fn os_random(buffer: &mut [u8]) -> Result<(), WinError> {
    let length = u32::try_from(buffer.len()).map_err(|_| {
        WinError::new(
            "BCryptGenRandom",
            ERROR_INVALID_PARAMETER,
            "the buffer is too large",
        )
    })?;
    let status = unsafe {
        BCryptGenRandom(
            std::ptr::null_mut(),
            buffer.as_mut_ptr(),
            length,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    };
    if status < 0 {
        return Err(WinError::new(
            "BCryptGenRandom",
            status as u32,
            "system preferred generator",
        ));
    }
    Ok(())
}
