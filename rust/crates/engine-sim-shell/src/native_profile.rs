//! Opt-in native-loop diagnostics. No samples, keys or script state are changed.
//! Timings overlap async worker work; GDI submission is not physical display FPS.
#![cfg_attr(not(windows), allow(dead_code))]
use std::io::{BufWriter, Write};
use std::time::{Duration, Instant};

pub const STAGES: [&str; 8] = [
    "input",
    "physics",
    "audio_collect_write",
    "end_render_audio",
    "history_pose",
    "draw",
    "gdi_present",
    "pace",
];

pub struct NativeProfile {
    writer: BufWriter<std::fs::File>,
    opened: Instant,
    duration: Duration,
    rows: usize,
    previous_start: Option<Instant>,
}
pub struct FrameProfile {
    started: Instant,
    last: Instant,
    stages: [f64; 8],
}
impl FrameProfile {
    pub fn mark(&mut self, index: usize) {
        let now = Instant::now();
        self.stages[index] = (now - self.last).as_secs_f64() * 1000.;
        self.last = now;
    }
}
impl NativeProfile {
    pub fn from_env() -> Result<Option<Self>, String> {
        let Some(path) = std::env::var_os("ENGINE_SIM_NATIVE_PROFILE") else {
            return Ok(None);
        };
        let seconds = std::env::var("ENGINE_SIM_PROFILE_SECONDS")
            .unwrap_or_else(|_| "45".into())
            .parse::<u64>()
            .map_err(|_| "ENGINE_SIM_PROFILE_SECONDS must be 10..120")?;
        if !(10..=120).contains(&seconds) {
            return Err("ENGINE_SIM_PROFILE_SECONDS must be 10..120".into());
        }
        // Refuse to overwrite previous evidence or an unrelated file.
        let file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(|e| format!("native profile: {e}"))?;
        let mut writer = BufWriter::with_capacity(65536, file);
        write!(writer, "frame,elapsed_ms,frame_interval_ms").map_err(|e| e.to_string())?;
        for stage in STAGES {
            write!(writer, ",{stage}_ms").map_err(|e| e.to_string())?;
        }
        writeln!(
            writer,
            ",total_ms,steps,audio_read,audio_accepted,device_queue_samples"
        )
        .map_err(|e| e.to_string())?;
        Ok(Some(Self {
            writer,
            opened: Instant::now(),
            duration: Duration::from_secs(seconds),
            rows: 0,
            previous_start: None,
        }))
    }
    pub fn finished(&self) -> bool {
        self.opened.elapsed() >= self.duration || self.rows >= 36_000
    }
    pub fn begin(&self, started: Instant) -> FrameProfile {
        FrameProfile {
            started,
            last: started,
            stages: [0.; 8],
        }
    }
    pub fn record(
        &mut self,
        frame: FrameProfile,
        steps: usize,
        read: usize,
        accepted: usize,
        queue: usize,
    ) -> Result<(), String> {
        // Snapshot before CSV formatting/writing so observer I/O is not called
        // application work. Start-to-start intervals still include that cost.
        let total_ms = frame.started.elapsed().as_secs_f64() * 1000.;
        let interval_ms = self.previous_start.map_or(0., |previous| {
            (frame.started - previous).as_secs_f64() * 1000.
        });
        self.previous_start = Some(frame.started);
        write!(
            self.writer,
            "{},{:.6},{interval_ms:.6}",
            self.rows,
            self.opened.elapsed().as_secs_f64() * 1000.
        )
        .map_err(|e| e.to_string())?;
        for value in frame.stages {
            write!(self.writer, ",{value:.6}").map_err(|e| e.to_string())?;
        }
        writeln!(
            self.writer,
            ",{total_ms:.6},{steps},{read},{accepted},{queue}"
        )
        .map_err(|e| e.to_string())?;
        self.rows += 1;
        // Bounded evidence loss on crash/kill, not a per-frame disk flush.
        if self.rows % 60 == 0 {
            self.flush()?;
        }
        Ok(())
    }
    pub fn flush(&mut self) -> Result<(), String> {
        self.writer.flush().map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn csv_stages_and_counters_are_unambiguous() {
        let path =
            std::env::temp_dir().join(format!("engine-native-profile-{}.csv", std::process::id()));
        let opened = Instant::now();
        let mut profile = NativeProfile {
            writer: BufWriter::new(std::fs::File::create(&path).unwrap()),
            opened,
            duration: Duration::from_secs(120),
            rows: 0,
            previous_start: None,
        };
        let mut frame = profile.begin(opened);
        for index in 0..STAGES.len() {
            frame.mark(index);
        }
        profile.record(frame, 800, 735, 700, 4096).unwrap();
        profile.flush().unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let values: Vec<_> = text.trim().split(',').collect();
        assert_eq!(values.len(), 16);
        assert_eq!(&values[12..], &["800", "735", "700", "4096"]);
        for value in &values[1..12] {
            assert!(value.parse::<f64>().unwrap().is_finite());
        }
        assert!(!profile.finished());
        profile.rows = 36_000;
        assert!(profile.finished());
        drop(profile);
        std::fs::remove_file(path).unwrap();
    }
}
