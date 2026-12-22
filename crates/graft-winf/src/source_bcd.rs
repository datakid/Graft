use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreKey {
    pub name: String,
    pub values: Vec<StoreValue>,
    pub subkeys: Vec<StoreKey>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreValue {
    pub name: String,
    pub kind: u32,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceStore {
    File(PathBuf),
    System,
}

pub fn canonical_bytes(key: &StoreKey) -> Vec<u8> {
    let mut out = Vec::new();
    encode_key(key, &mut out);
    out
}

fn encode_length(length: usize, out: &mut Vec<u8>) {
    out.extend_from_slice(&(length as u64).to_le_bytes());
}

fn encode_field(field: &[u8], out: &mut Vec<u8>) {
    encode_length(field.len(), out);
    out.extend_from_slice(field);
}

fn encode_key(key: &StoreKey, out: &mut Vec<u8>) {
    encode_field(key.name.as_bytes(), out);

    let mut values: Vec<&StoreValue> = key.values.iter().collect();
    values.sort_by(|a, b| (&a.name, a.kind, &a.data).cmp(&(&b.name, b.kind, &b.data)));
    encode_length(values.len(), out);
    for value in values {
        encode_field(value.name.as_bytes(), out);
        out.extend_from_slice(&value.kind.to_le_bytes());
        encode_field(&value.data, out);
    }

    let mut subkeys: Vec<(&str, Vec<u8>)> = key
        .subkeys
        .iter()
        .map(|subkey| (subkey.name.as_str(), canonical_bytes(subkey)))
        .collect();
    subkeys.sort();
    encode_length(subkeys.len(), out);
    for (_, encoded) in subkeys {
        out.extend_from_slice(&encoded);
    }
}

#[cfg(windows)]
mod system {
    use super::{canonical_bytes, SourceStore, StoreKey, StoreValue};
    use crate::error::WinError;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::{
        ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS, ERROR_NO_UNICODE_TRANSLATION, ERROR_SUCCESS,
    };
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegEnumKeyExW, RegEnumValueW, RegOpenKeyExW, RegQueryInfoKeyW, HKEY,
        HKEY_LOCAL_MACHINE, KEY_READ,
    };

    const SYSTEM_STORE: &str = "BCD00000000";
    const KEY_NAME_UNITS: usize = 256;
    const VALUE_NAME_UNITS: usize = 16_384;

    struct OpenKey(HKEY);

    impl OpenKey {
        fn open(parent: HKEY, name: &str, path: &str) -> Result<OpenKey, WinError> {
            let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
            let mut handle: HKEY = null_mut();
            let status = unsafe { RegOpenKeyExW(parent, wide.as_ptr(), 0, KEY_READ, &mut handle) };
            if status != ERROR_SUCCESS {
                return Err(WinError::new("RegOpenKeyExW", status, path));
            }
            Ok(OpenKey(handle))
        }

        fn longest_value_data(&self, path: &str) -> Result<usize, WinError> {
            let mut longest = 0u32;
            let status = unsafe {
                RegQueryInfoKeyW(
                    self.0,
                    null_mut(),
                    null_mut(),
                    null(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    &mut longest,
                    null_mut(),
                    null_mut(),
                )
            };
            if status != ERROR_SUCCESS {
                return Err(WinError::new("RegQueryInfoKeyW", status, path));
            }
            Ok(longest as usize)
        }

        fn values(&self, path: &str) -> Result<Vec<StoreValue>, WinError> {
            let longest = self.longest_value_data(path)?;
            let mut name = vec![0u16; VALUE_NAME_UNITS];
            let mut data = vec![0u8; longest.max(1)];
            let mut values = Vec::new();
            for index in 0.. {
                let mut name_units = name.len() as u32;
                let mut data_bytes = data.len() as u32;
                let mut kind = 0u32;
                let status = unsafe {
                    RegEnumValueW(
                        self.0,
                        index,
                        name.as_mut_ptr(),
                        &mut name_units,
                        null(),
                        &mut kind,
                        data.as_mut_ptr(),
                        &mut data_bytes,
                    )
                };
                match status {
                    ERROR_NO_MORE_ITEMS => break,
                    ERROR_SUCCESS => {}
                    ERROR_MORE_DATA => {
                        return Err(WinError::new(
                            "RegEnumValueW",
                            status,
                            format!("{path} changed while it was read"),
                        ))
                    }
                    _ => return Err(WinError::new("RegEnumValueW", status, path)),
                }
                values.push(StoreValue {
                    name: text(&name[..name_units as usize], "RegEnumValueW", path)?,
                    kind,
                    data: data[..data_bytes as usize].to_vec(),
                });
            }
            Ok(values)
        }

        fn subkey_names(&self, path: &str) -> Result<Vec<String>, WinError> {
            let mut name = [0u16; KEY_NAME_UNITS];
            let mut names = Vec::new();
            for index in 0.. {
                let mut units = name.len() as u32;
                let status = unsafe {
                    RegEnumKeyExW(
                        self.0,
                        index,
                        name.as_mut_ptr(),
                        &mut units,
                        null(),
                        null_mut(),
                        null_mut(),
                        null_mut(),
                    )
                };
                match status {
                    ERROR_NO_MORE_ITEMS => break,
                    ERROR_SUCCESS => {}
                    _ => return Err(WinError::new("RegEnumKeyExW", status, path)),
                }
                names.push(text(&name[..units as usize], "RegEnumKeyExW", path)?);
            }
            Ok(names)
        }
    }

    impl Drop for OpenKey {
        fn drop(&mut self) {
            let _ = unsafe { RegCloseKey(self.0) };
        }
    }

    fn text(units: &[u16], api: &'static str, path: &str) -> Result<String, WinError> {
        String::from_utf16(units)
            .map_err(|_| WinError::new(api, ERROR_NO_UNICODE_TRANSLATION, path))
    }

    fn read_key(parent: HKEY, name: &str, path: &str) -> Result<StoreKey, WinError> {
        let key = OpenKey::open(parent, name, path)?;
        let values = key.values(path)?;
        let mut subkeys = Vec::new();
        for subkey in key.subkey_names(path)? {
            subkeys.push(read_key(key.0, &subkey, &format!("{path}\\{subkey}"))?);
        }
        Ok(StoreKey {
            name: name.to_string(),
            values,
            subkeys,
        })
    }

    pub fn read_system_store() -> Result<StoreKey, WinError> {
        read_key(
            HKEY_LOCAL_MACHINE,
            SYSTEM_STORE,
            &format!("HKLM\\{SYSTEM_STORE}"),
        )
    }

    impl SourceStore {
        pub fn content(&self) -> Result<Vec<u8>, String> {
            match self {
                SourceStore::File(path) => {
                    std::fs::read(path).map_err(|error| format!("{}: {error}", path.display()))
                }
                SourceStore::System => read_system_store()
                    .map(|store| canonical_bytes(&store))
                    .map_err(|error| error.to_string()),
            }
        }
    }
}

#[cfg(windows)]
pub use system::read_system_store;
