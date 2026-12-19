use crate::error::GraftError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Guid(pub [u8; 16]);

impl Guid {
    pub const ZERO: Guid = Guid([0u8; 16]);

    pub const fn from_bytes(bytes: [u8; 16]) -> Guid {
        Guid(bytes)
    }

    pub fn parse(text: &str) -> Result<Guid, GraftError> {
        let trimmed = text.trim().trim_start_matches('{').trim_end_matches('}');
        let groups: Vec<&str> = trimmed.split('-').collect();
        if groups.len() != 5 {
            return Err(GraftError::Io(format!("malformed GUID `{text}`")));
        }
        let lens = [8usize, 4, 4, 4, 12];
        for (group, expected) in groups.iter().zip(lens.iter()) {
            if group.len() != *expected {
                return Err(GraftError::Io(format!("malformed GUID `{text}`")));
            }
        }
        let hex: String = groups.concat();
        let mut raw = [0u8; 16];
        let bytes = hex.as_bytes();
        let mut i = 0usize;
        while i < 16 {
            let hi = hex_value(bytes[i * 2])
                .ok_or_else(|| GraftError::Io(format!("malformed GUID `{text}`")))?;
            let lo = hex_value(bytes[i * 2 + 1])
                .ok_or_else(|| GraftError::Io(format!("malformed GUID `{text}`")))?;
            raw[i] = (hi << 4) | lo;
            i += 1;
        }
        Ok(Guid::from_canonical(raw))
    }

    pub fn from_canonical(raw: [u8; 16]) -> Guid {
        Guid([
            raw[3], raw[2], raw[1], raw[0], raw[5], raw[4], raw[7], raw[6], raw[8], raw[9],
            raw[10], raw[11], raw[12], raw[13], raw[14], raw[15],
        ])
    }

    pub fn to_canonical(&self) -> [u8; 16] {
        let w = self.0;
        [
            w[3], w[2], w[1], w[0], w[5], w[4], w[7], w[6], w[8], w[9], w[10], w[11], w[12], w[13],
            w[14], w[15],
        ]
    }

    pub fn to_upper_string(&self) -> String {
        let c = self.to_canonical();
        format!(
            "{:02X}{:02X}{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}",
            c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7], c[8], c[9], c[10], c[11], c[12], c[13], c[14], c[15]
        )
    }

    pub fn to_braced_string(&self) -> String {
        format!("{{{}}}", self.to_upper_string())
    }

    pub fn is_zero(&self) -> bool {
        self.0 == [0u8; 16]
    }

    pub fn derive(seed: &[u8; 32], counter: u32) -> Guid {
        let mut hasher = blake3::Hasher::new();
        hasher.update(seed);
        hasher.update(&counter.to_le_bytes());
        let digest = hasher.finalize();
        let mut raw = [0u8; 16];
        raw.copy_from_slice(&digest.as_bytes()[0..16]);
        raw[6] = (raw[6] & 0x0F) | 0x80;
        raw[8] = (raw[8] & 0x3F) | 0x80;
        Guid::from_canonical(raw)
    }
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

impl std::fmt::Display for Guid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.to_upper_string())
    }
}

pub const ESP_TYPE: Guid = Guid::from_bytes([
    0x28, 0x73, 0x2A, 0xC1, 0x1F, 0xF8, 0xD2, 0x11, 0xBA, 0x4B, 0x00, 0xA0, 0xC9, 0x3E, 0xC9, 0x3B,
]);

pub const MSR_TYPE: Guid = Guid::from_bytes([
    0x16, 0xE3, 0xC9, 0xE3, 0x5C, 0x0B, 0xB8, 0x4D, 0x81, 0x7D, 0xF9, 0x2D, 0xF0, 0x02, 0x15, 0xAE,
]);

pub const BASIC_DATA_TYPE: Guid = Guid::from_bytes([
    0xA2, 0xA0, 0xD0, 0xEB, 0xE5, 0xB9, 0x33, 0x44, 0x87, 0xC0, 0x68, 0xB6, 0xB7, 0x26, 0x99, 0xC7,
]);

pub const WINRE_TYPE: Guid = Guid::from_bytes([
    0xA4, 0xBB, 0x94, 0xDE, 0xD1, 0x06, 0x40, 0x4D, 0xA1, 0x6A, 0xBF, 0xD5, 0x01, 0x79, 0xD6, 0xAC,
]);
