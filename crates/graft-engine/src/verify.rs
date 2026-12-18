use graft_core::manifest::digest_bytes;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SegmentDigest {
    pub partition: u32,
    pub offset: u64,
    pub len: u64,
    pub source_digest: String,
    pub destination_digest: String,
}

impl SegmentDigest {
    pub fn matches(&self) -> bool {
        self.source_digest == self.destination_digest
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VerificationReport {
    pub segments: Vec<SegmentDigest>,
    pub bytes_verified: u64,
}

impl VerificationReport {
    pub fn new() -> VerificationReport {
        VerificationReport {
            segments: Vec::new(),
            bytes_verified: 0,
        }
    }

    pub fn record(&mut self, segment: SegmentDigest) {
        self.bytes_verified = self.bytes_verified.saturating_add(segment.len);
        self.segments.push(segment);
    }

    pub fn mismatches(&self) -> Vec<&SegmentDigest> {
        self.segments
            .iter()
            .filter(|segment| !segment.matches())
            .collect()
    }

    pub fn is_clean(&self) -> bool {
        self.mismatches().is_empty()
    }

    pub fn first_mismatch(&self) -> Option<&SegmentDigest> {
        self.mismatches().first().copied()
    }

    pub fn total_segments(&self) -> usize {
        self.segments.len()
    }

    pub fn render_text(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!("segments checked   {}\n", self.segments.len()));
        out.push_str(&format!("bytes verified     {}\n", self.bytes_verified));
        out.push_str(&format!("mismatches         {}\n", self.mismatches().len()));
        if let Some(first) = self.first_mismatch() {
            out.push_str(&format!(
                "first mismatch     partition {} offset {} length {}\n  source      {}\n  destination {}\n",
                first.partition, first.offset, first.len, first.source_digest, first.destination_digest
            ));
        }
        out
    }
}

pub fn digest_buffer(buffer: &[u8]) -> String {
    digest_bytes(buffer)
}

#[derive(Debug, Clone)]
pub struct DigestAccumulator {
    hasher: blake3::Hasher,
    bytes: u64,
}

impl DigestAccumulator {
    pub fn new() -> DigestAccumulator {
        DigestAccumulator {
            hasher: blake3::Hasher::new(),
            bytes: 0,
        }
    }

    pub fn update(&mut self, data: &[u8]) {
        self.hasher.update(data);
        self.bytes = self.bytes.saturating_add(data.len() as u64);
    }

    pub fn finish(self) -> (String, u64) {
        (self.hasher.finalize().to_hex().to_string(), self.bytes)
    }

    pub fn bytes(&self) -> u64 {
        self.bytes
    }
}

impl Default for DigestAccumulator {
    fn default() -> Self {
        DigestAccumulator::new()
    }
}
