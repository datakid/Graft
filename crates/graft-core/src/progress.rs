#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transfer {
    pub total_bytes: u64,
    pub written_bytes: u64,
    pub verified_bytes: u64,
    pub started_millis: u64,
    pub now_millis: u64,
    pub current_partition: u32,
    pub chunk_bytes: u64,
}

impl Transfer {
    pub fn new(total_bytes: u64, chunk_bytes: u64) -> Transfer {
        Transfer {
            total_bytes,
            written_bytes: 0,
            verified_bytes: 0,
            started_millis: 0,
            now_millis: 0,
            current_partition: 0,
            chunk_bytes,
        }
    }

    pub fn advance_written(&mut self, bytes: u64) {
        self.written_bytes = self
            .written_bytes
            .saturating_add(bytes)
            .min(self.total_bytes);
    }

    pub fn advance_verified(&mut self, bytes: u64) {
        self.verified_bytes = self
            .verified_bytes
            .saturating_add(bytes)
            .min(self.total_bytes);
    }

    pub fn write_fraction(&self) -> f64 {
        if self.total_bytes == 0 {
            return 1.0;
        }
        (self.written_bytes as f64 / self.total_bytes as f64).clamp(0.0, 1.0)
    }

    pub fn verify_fraction(&self) -> f64 {
        if self.total_bytes == 0 {
            return 1.0;
        }
        (self.verified_bytes as f64 / self.total_bytes as f64).clamp(0.0, 1.0)
    }

    pub fn elapsed_millis(&self) -> u64 {
        self.now_millis.saturating_sub(self.started_millis)
    }

    pub fn bytes_per_second(&self) -> f64 {
        let millis = self.elapsed_millis();
        if millis == 0 {
            return 0.0;
        }
        self.written_bytes as f64 * 1000.0 / millis as f64
    }

    pub fn remaining_bytes(&self) -> u64 {
        self.total_bytes.saturating_sub(self.written_bytes)
    }

    pub fn eta_millis(&self) -> Option<u64> {
        let rate = self.bytes_per_second();
        if rate <= 0.0 {
            return None;
        }
        Some((self.remaining_bytes() as f64 / rate * 1000.0) as u64)
    }

    pub fn render_progress_bar(&self, width: usize) -> String {
        let fraction = if self.verified_bytes > 0 {
            self.verify_fraction()
        } else {
            self.write_fraction()
        };
        let filled = ((fraction * width as f64).round() as usize).min(width);
        let mut out = String::with_capacity(width + 2);
        for index in 0..width {
            out.push(if index < filled { '#' } else { '.' });
        }
        out
    }

    pub fn render_summary(&self) -> String {
        let eta = match self.eta_millis() {
            Some(millis) => format_duration(millis),
            None => "--".to_string(),
        };
        format!(
            "{} / {} written · {:.1} MiB/s · elapsed {} · remaining {}",
            format_bytes(self.written_bytes),
            format_bytes(self.total_bytes),
            self.bytes_per_second() / (1024.0 * 1024.0),
            format_duration(self.elapsed_millis()),
            eta
        )
    }
}

pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64;
    let mut unit = 0usize;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    format!("{:.2} {}", value, UNITS[unit])
}

pub fn format_duration(millis: u64) -> String {
    let total_seconds = millis / 1000;
    let hours = total_seconds / 3600;
    let minutes = (total_seconds % 3600) / 60;
    let seconds = total_seconds % 60;
    if hours > 0 {
        format!("{hours}h {:02}m", minutes)
    } else if minutes > 0 {
        format!("{minutes}m {:02}s", seconds)
    } else {
        format!("{seconds}s")
    }
}
