use crate::error::GraftError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SegmentRecord {
    pub partition: u32,
    pub offset: u64,
    pub len: u64,
    pub digest: String,
    pub verified: bool,
}

impl SegmentRecord {
    pub fn encode(&self) -> String {
        format!(
            "{}\t{}\t{}\t{}\t{}\n",
            self.partition,
            self.offset,
            self.len,
            self.digest,
            if self.verified { "v" } else { "u" }
        )
    }

    pub fn decode(line: &str) -> Result<SegmentRecord, GraftError> {
        let fields: Vec<&str> = line.trim_end_matches('\n').split('\t').collect();
        if fields.len() != 5 {
            return Err(GraftError::ManifestCorrupt(format!(
                "malformed line `{line}`"
            )));
        }
        let partition = canonical_decimal(fields[0])
            .then(|| fields[0].parse::<u32>().ok())
            .flatten()
            .ok_or_else(|| GraftError::ManifestCorrupt(format!("bad partition `{}`", fields[0])))?;
        let offset = canonical_decimal(fields[1])
            .then(|| fields[1].parse::<u64>().ok())
            .flatten()
            .ok_or_else(|| GraftError::ManifestCorrupt(format!("bad offset `{}`", fields[1])))?;
        let len = canonical_decimal(fields[2])
            .then(|| fields[2].parse::<u64>().ok())
            .flatten()
            .ok_or_else(|| GraftError::ManifestCorrupt(format!("bad length `{}`", fields[2])))?;
        if offset.checked_add(len).is_none() {
            return Err(GraftError::ManifestCorrupt(format!(
                "segment end overflows at offset {offset} length {len}"
            )));
        }
        let digest = fields[3].to_string();
        if digest.len() != 64
            || !digest
                .chars()
                .all(|character| matches!(character, '0'..='9' | 'a'..='f'))
        {
            return Err(GraftError::ManifestCorrupt(format!(
                "bad digest `{digest}`"
            )));
        }
        let verified = match fields[4] {
            "v" => true,
            "u" => false,
            other => return Err(GraftError::ManifestCorrupt(format!("bad state `{other}`"))),
        };
        Ok(SegmentRecord {
            partition,
            offset,
            len,
            digest,
            verified,
        })
    }
}

#[derive(Debug, Clone, Default)]
pub struct Manifest {
    records: Vec<SegmentRecord>,
}

impl Manifest {
    pub fn new() -> Manifest {
        Manifest {
            records: Vec::new(),
        }
    }

    pub fn records(&self) -> &[SegmentRecord] {
        &self.records
    }

    pub fn record(&mut self, record: SegmentRecord) {
        if let Some(existing) = self.records.iter_mut().find(|candidate| {
            candidate.partition == record.partition && candidate.offset == record.offset
        }) {
            *existing = record;
        } else {
            self.records.push(record);
        }
    }

    pub fn mark_verified(&mut self, partition: u32, offset: u64) {
        if let Some(existing) = self
            .records
            .iter_mut()
            .find(|candidate| candidate.partition == partition && candidate.offset == offset)
        {
            existing.verified = true;
        }
    }

    pub fn is_complete(&self, partition: u32, offset: u64, len: u64) -> bool {
        self.records.iter().any(|record| {
            record.partition == partition
                && record.offset == offset
                && record.len == len
                && record.verified
        })
    }

    pub fn recorded_but_unverified(&self, partition: u32, offset: u64) -> bool {
        self.records.iter().any(|record| {
            record.partition == partition && record.offset == offset && !record.verified
        })
    }

    pub fn parse(text: &str) -> Result<Manifest, GraftError> {
        if !text.is_empty() && !text.ends_with('\n') {
            return Err(GraftError::ManifestCorrupt(
                "unterminated final line".to_string(),
            ));
        }
        let mut manifest = Manifest::new();
        for line in text.lines() {
            if line.trim().is_empty() {
                continue;
            }
            manifest.records.push(SegmentRecord::decode(line)?);
        }
        Ok(manifest)
    }

    pub fn parse_resumable(text: &str) -> Result<Manifest, GraftError> {
        let complete = text.rfind('\n').map_or(0, |index| index + 1);
        let mut manifest = Manifest::new();
        for line in text[..complete].lines() {
            if line.trim().is_empty() {
                continue;
            }
            manifest.record(SegmentRecord::decode(line)?);
        }
        Ok(manifest)
    }

    pub fn render(&self) -> String {
        self.records.iter().map(|record| record.encode()).collect()
    }

    pub fn verified_count(&self) -> usize {
        self.records.iter().filter(|record| record.verified).count()
    }

    pub fn digest(&self) -> String {
        let mut hasher = blake3::Hasher::new();
        for record in &self.records {
            hasher.update(record.encode().as_bytes());
        }
        hasher.finalize().to_hex().to_string()
    }
}

pub fn digest_bytes(data: &[u8]) -> String {
    blake3::hash(data).to_hex().to_string()
}

pub(crate) fn canonical_decimal(text: &str) -> bool {
    !text.is_empty()
        && text.bytes().all(|byte| byte.is_ascii_digit())
        && (text.len() == 1 || !text.starts_with('0'))
}
