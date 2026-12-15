//! Bounded, session-only history of completed telemetry batches.
use crate::telemetry::Snapshot;
use std::{
    collections::VecDeque,
    fs::OpenOptions,
    io::Write,
    path::Path,
    time::{Duration, Instant},
};

const LIMIT: usize = 60;
const MAX_AGE: Duration = Duration::from_secs(3);

#[derive(Clone)]
pub struct Sample {
    pub at: Instant,
    pub cpu: Option<f64>,
    pub memory: Option<f64>,
    pub cores: Vec<Option<f64>>,
    /// Provider key and value for each temperature seen in this batch.
    pub temperatures: Vec<(String, Option<f64>)>,
}

#[derive(Default)]
pub struct History {
    samples: VecDeque<Sample>,
    last_batch: Option<Instant>,
}

impl History {
    pub fn record(&mut self, snapshot: &Snapshot, now: Instant) {
        let Some(at) = snapshot.updated_at else {
            return;
        };
        if !snapshot.ready || self.last_batch.is_some_and(|last| at <= last) || now.checked_duration_since(at).is_none_or(|age| age >= MAX_AGE) {
            return;
        }
        self.last_batch = Some(at);
        self.samples.push_back(Sample {
            at,
            cpu: (!snapshot.cores.is_empty() && snapshot.cpu_usage.is_finite()).then_some(snapshot.cpu_usage as f64),
            memory: (snapshot.memory_total > 0).then(|| snapshot.memory_used as f64 * 100.0 / snapshot.memory_total as f64),
            cores: snapshot.cores.iter().map(|v| v.is_finite().then_some(*v as f64)).collect(),
            temperatures: snapshot.temperatures.iter().map(|t| (t.key.clone(), t.celsius.filter(|v| v.is_finite()).map(f64::from))).collect(),
        });
        if self.samples.len() > LIMIT {
            self.samples.pop_front();
        }
    }
    pub fn clear(&mut self) {
        self.samples.clear();
    }
    pub fn len(&self) -> usize {
        self.samples.len()
    }
    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }
    pub fn samples(&self) -> impl Iterator<Item = &Sample> {
        self.samples.iter()
    }
}

fn write_csv(path: &Path, data: &str, subject: &str, subject_title: &str) -> Result<(), String> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path).map_err(|e| format!("Cannot create {subject} file: {e}"))?;
    file.write_all(data.as_bytes()).map_err(|e| format!("{subject_title} write failed; a partial file may remain: {e}"))
}

/// Export the retained window only. Empty fields represent unavailable readings.
pub fn export_csv(path: &Path, history: &History, origin: Instant) -> Result<(), String> {
    if history.is_empty() {
        return Err("No history samples to export.".into());
    }
    let mut data = String::from("elapsed_seconds,cpu_percent,memory_percent\n");
    for sample in history.samples() {
        let cpu = sample.cpu.map(|v| format!("{v:.3}")).unwrap_or_default();
        let memory = sample.memory.map(|v| format!("{v:.3}")).unwrap_or_default();
        data.push_str(&format!("{:.3},{cpu},{memory}\n", sample.at.saturating_duration_since(origin).as_secs_f64()));
    }
    write_csv(path, &data, "history", "History")
}

/// Split lines on missing samples or long collection gaps rather than inventing readings.
/// Uses the default 3 s gap (kept for internal callers and tests).
pub fn segments(history: &History, origin: Instant, value: impl Fn(&Sample) -> Option<f64>) -> Vec<Vec<[f64; 2]>> {
    segments_with_gap(history, origin, MAX_AGE, value)
}

/// Like [`segments`] but with an explicit gap. The caller passes roughly twice
/// its configured sampling interval, so a slow 5 s poll still draws a continuous
/// line instead of splitting every pair of samples into a one-point segment.
pub fn segments_with_gap(history: &History, origin: Instant, gap: Duration, value: impl Fn(&Sample) -> Option<f64>) -> Vec<Vec<[f64; 2]>> {
    let mut result: Vec<Vec<[f64; 2]>> = Vec::new();
    let mut current = Vec::new();
    let mut previous = None;
    for sample in history.samples() {
        if (previous.is_some_and(|at: Instant| sample.at.duration_since(at) >= gap) || value(sample).is_none()) && !current.is_empty() {
            result.push(std::mem::take(&mut current));
        }
        if let Some(v) = value(sample) {
            current.push([sample.at.saturating_duration_since(origin).as_secs_f64(), v]);
        }
        previous = Some(sample.at);
    }
    if !current.is_empty() {
        result.push(current);
    }
    result
}

pub fn range(history: &History, value: impl Fn(&Sample) -> Option<f64>) -> Option<(f64, f64, f64)> {
    let values: Vec<_> = history.samples().filter_map(value).collect();
    if values.is_empty() {
        return None;
    }
    Some((
        values.iter().copied().fold(f64::INFINITY, f64::min),
        values.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        values.iter().sum::<f64>() / values.len() as f64,
    ))
}

/// Sensor keys in first-seen order, so a graph appears without configuration.
pub fn temperature_keys(history: &History) -> Vec<String> {
    let mut keys: Vec<String> = Vec::new();
    for sample in history.samples() {
        for (key, _) in &sample.temperatures {
            if !keys.contains(key) {
                keys.push(key.clone());
            }
        }
    }
    keys
}

pub fn temperature_value(sample: &Sample, key: &str) -> Option<f64> {
    sample.temperatures.iter().find(|(candidate, _)| candidate == key).and_then(|(_, value)| *value)
}

/// CSV for one selected sensor. Sensor keys are quoted when required; a gap is
/// left blank rather than connected or filled with zero.
pub fn export_sensor_csv(path: &Path, history: &History, key: &str, origin: Instant) -> Result<(), String> {
    if history.is_empty() {
        return Err("No history samples to export.".into());
    }
    let mut data = String::from("elapsed_seconds,sensor,celsius\n");
    for sample in history.samples() {
        let value = temperature_value(sample, key).map(|v| format!("{v:.3}")).unwrap_or_default();
        data.push_str(&format!("{:.3},{},{value}\n", sample.at.saturating_duration_since(origin).as_secs_f64(), csv_field(key),));
    }
    write_csv(path, &data, "sensor history", "Sensor history")
}

/// Wide CSV: one column per temperature sensor, so all series can be compared
/// in a spreadsheet. Keys are quoted when needed; a missing sample is blank,
/// never zero or interpolated.
pub fn export_all_sensors_csv(path: &Path, history: &History, origin: Instant) -> Result<(), String> {
    if history.is_empty() {
        return Err("No history samples to export.".into());
    }
    let keys = temperature_keys(history);
    if keys.is_empty() {
        return Err("No temperature sensor was recorded yet.".into());
    }
    let mut data = String::from("elapsed_seconds");
    for key in &keys {
        data.push(',');
        data.push_str(&csv_field(key));
    }
    data.push('\n');
    for sample in history.samples() {
        data.push_str(&format!("{:.3}", sample.at.saturating_duration_since(origin).as_secs_f64()));
        for key in &keys {
            let value = temperature_value(sample, key).map(|v| format!("{v:.3}")).unwrap_or_default();
            data.push(',');
            data.push_str(&value);
        }
        data.push('\n');
    }
    write_csv(path, &data, "sensor history", "Sensor history")
}

/// Render one sensor series as a PNG line chart (1200x675, no new crates:
/// a stored-block zlib stream inside the standard PNG chunk framing).
pub fn sensor_chart_png(history: &History, key: &str, origin: Instant) -> Result<Vec<u8>, String> {
    let segs = segments(history, origin, |sample| temperature_value(sample, key));
    let points: Vec<[f64; 2]> = segs.iter().flatten().copied().filter(|p| p[0].is_finite() && p[1].is_finite()).collect();
    if points.len() < 2 {
        return Err("At least two samples of this sensor are needed for a chart.".into());
    }
    const W: usize = 1200;
    const H: usize = 675;
    const ML: usize = 70;
    const MR: usize = 20;
    const MT: usize = 30;
    const MB: usize = 50;
    let (pw, ph) = (W - ML - MR, H - MT - MB);
    let t_min = points.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
    let mut t_max = points.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max);
    if t_max <= t_min {
        t_max = t_min + 1.0;
    }
    let v_min = points.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
    let v_max = points.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max);
    let span = (v_max - v_min).max(1.0);
    let (lo, hi) = (v_min - span * 0.05, v_max + span * 0.05);
    let mut img = vec![255u8; W * H * 3];
    let px = |img: &mut Vec<u8>, x: i32, y: i32, rgb: [u8; 3]| {
        if x >= 0 && y >= 0 && (x as usize) < W && (y as usize) < H {
            let i = ((y as usize) * W + x as usize) * 3;
            img[i..i + 3].copy_from_slice(&rgb);
        }
    };
    // Horizontal gridlines with left tick marks (no text is rendered).
    for i in 0..=5u32 {
        let y = MT as i32 + (ph as i32) * i as i32 / 5;
        for a in 0..pw as i32 {
            px(&mut img, ML as i32 + a, y, [220, 220, 220]);
        }
        for a in 0..8 {
            px(&mut img, ML as i32 - 8 + a, y, [120, 120, 120]);
        }
    }
    // Plot border.
    for a in 0..=pw as i32 {
        px(&mut img, ML as i32 + a, MT as i32, [120, 120, 120]);
        px(&mut img, ML as i32 + a, (MT + ph) as i32, [120, 120, 120]);
    }
    for b in 0..=ph as i32 {
        px(&mut img, ML as i32, MT as i32 + b, [120, 120, 120]);
        px(&mut img, (ML + pw) as i32, MT as i32 + b, [120, 120, 120]);
    }
    let to_xy = |p: [f64; 2]| -> (i32, i32) {
        let x = ML as i32 + (((p[0] - t_min) / (t_max - t_min)) * pw as f64) as i32;
        let y = (MT + ph) as i32 - (((p[1] - lo) / (hi - lo)) * ph as f64) as i32;
        (x.clamp(ML as i32, (ML + pw) as i32), y.clamp(MT as i32, (MT + ph) as i32))
    };
    for seg in &segs {
        for pair in seg.windows(2) {
            let (x0, y0) = to_xy(pair[0]);
            let (x1, y1) = to_xy(pair[1]);
            let steps = (x1 - x0).abs().max((y1 - y0).abs()).max(1);
            for i in 0..=steps {
                let x = x0 + (x1 - x0) * i / steps;
                let y = y0 + (y1 - y0) * i / steps;
                px(&mut img, x, y, [0, 110, 110]);
                px(&mut img, x, y + 1, [0, 110, 110]);
            }
        }
    }
    // Raw scanlines (filter byte 0 per row) into a stored zlib stream.
    let mut raw = Vec::with_capacity(H * (1 + W * 3));
    for row in img.chunks(W * 3) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let mut zlib = vec![0x78u8, 0x01];
    let mut offset = 0usize;
    while offset < raw.len() {
        let end = (offset + 65535).min(raw.len());
        let block = &raw[offset..end];
        zlib.push(if end == raw.len() { 1 } else { 0 });
        zlib.extend_from_slice(&(block.len() as u16).to_le_bytes());
        zlib.extend_from_slice(&(!(block.len() as u16)).to_le_bytes());
        zlib.extend_from_slice(block);
        offset = end;
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());
    let mut png = Vec::new();
    png.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&(W as u32).to_be_bytes());
    ihdr.extend_from_slice(&(H as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    png.extend_from_slice(&png_chunk(b"IHDR", &ihdr));
    png.extend_from_slice(&png_chunk(b"IDAT", &zlib));
    png.extend_from_slice(&png_chunk(b"IEND", &[]));
    Ok(png)
}

/// Write the sensor chart PNG to a new file (never overwrites).
pub fn export_sensor_png(path: &Path, history: &History, key: &str, origin: Instant) -> Result<(), String> {
    let data = sensor_chart_png(history, key, origin)?;
    let mut file = OpenOptions::new().write(true).create_new(true).open(path).map_err(|e| format!("Cannot create chart file: {e}"))?;
    file.write_all(&data).map_err(|e| format!("Chart write failed; a partial file may remain: {e}"))
}

fn png_chunk(tag: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 12);
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(tag);
    out.extend_from_slice(data);
    let mut crc_input = Vec::with_capacity(4 + data.len());
    crc_input.extend_from_slice(tag);
    crc_input.extend_from_slice(data);
    out.extend_from_slice(&crc32(&crc_input).to_be_bytes());
    out
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 & (0u32.wrapping_sub(crc & 1)));
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for chunk in data.chunks(5552) {
        for &byte in chunk {
            a += u32::from(byte);
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    (b << 16) | a
}

fn csv_field(text: &str) -> String {
    if text.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telemetry::Temperature;
    fn snapshot(at: Instant) -> Snapshot {
        Snapshot { ready: true, updated_at: Some(at), cores: vec![1.0], cpu_usage: 0.0, memory_total: 100, memory_used: 50, ..Default::default() }
    }
    fn temperature(key: &str, label: &str, celsius: Option<f32>) -> Temperature {
        Temperature { key: key.into(), label: label.into(), source: "SMC", celsius, ..Default::default() }
    }
    fn temp_csv(tag: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "monitor-hub-{tag}-{}-{}.csv",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ))
    }
    #[test]
    fn records_batches_once_and_does_not_readd_after_reset() {
        let now = Instant::now();
        let mut h = History::default();
        let s = snapshot(now);
        h.record(&s, now);
        h.record(&s, now);
        assert_eq!(h.len(), 1);
        h.clear();
        h.record(&s, now);
        assert!(h.is_empty());
        h.record(&snapshot(now + Duration::from_secs(1)), now + Duration::from_secs(1));
        assert_eq!(h.len(), 1);
    }
    #[test]
    fn missing_and_stale_data_are_not_zero_or_connected() {
        let now = Instant::now();
        let mut h = History::default();
        h.record(&snapshot(now), now);
        let mut missing = snapshot(now + Duration::from_secs(1));
        missing.cores.clear();
        h.record(&missing, now + Duration::from_secs(1));
        h.record(&snapshot(now + Duration::from_secs(5)), now + Duration::from_secs(5));
        h.record(&snapshot(now + Duration::from_secs(6)), now + Duration::from_secs(10));
        assert_eq!(h.len(), 3);
        assert_eq!(segments(&h, now, |s| s.cpu).len(), 2);
        assert_eq!(range(&h, |s| s.cpu), Some((0.0, 0.0, 0.0)));
    }
    #[test]
    fn csv_preserves_missing_values_and_never_overwrites() {
        let now = Instant::now();
        let mut history = History::default();
        let mut sample = snapshot(now);
        sample.cores.clear();
        history.record(&sample, now);
        let path = temp_csv("history");
        export_csv(&path, &history, now).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(std::str::from_utf8(&bytes).unwrap(), "elapsed_seconds,cpu_percent,memory_percent\n0.000,,50.000\n");
        assert!(export_csv(&path, &history, now).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn sensor_history_keeps_missing_values_and_exports_one_sensor() {
        let now = Instant::now();
        let mut history = History::default();
        let mut sample = snapshot(now);
        sample.temperatures.push(temperature("TC0P", "CPU", Some(61.5)));
        sample.temperatures.push(temperature("TCSF", "Skin", Some(40.0)));
        history.record(&sample, now);
        let mut later = snapshot(now + Duration::from_secs(1));
        later.temperatures.push(temperature("TC0P", "CPU", None));
        history.record(&later, now + Duration::from_secs(1));
        assert_eq!(temperature_keys(&history), vec!["TC0P", "TCSF"]);
        assert_eq!(segments(&history, now, |s| temperature_value(s, "TC0P")).len(), 1);
        assert_eq!(range(&history, |s| temperature_value(s, "TC0P")), Some((61.5, 61.5, 61.5)));
        let path = temp_csv("sensor-history");
        export_sensor_csv(&path, &history, "TC0P", now).unwrap();
        assert_eq!(std::str::from_utf8(&std::fs::read(&path).unwrap()).unwrap(), "elapsed_seconds,sensor,celsius\n0.000,TC0P,61.500\n1.000,TC0P,\n");
        assert!(export_sensor_csv(&path, &history, "TC0P", now).is_err());
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn all_sensor_csv_has_one_column_each_and_keeps_gaps_blank() {
        let now = Instant::now();
        let mut history = History::default();
        let mut sample = snapshot(now);
        sample.temperatures.push(temperature("TC0P", "CPU", Some(61.5)));
        sample.temperatures.push(temperature("TCSF", "Skin", Some(40.0)));
        history.record(&sample, now);
        let mut later = snapshot(now + Duration::from_secs(1));
        later.temperatures.push(temperature("TC0P", "CPU", Some(63.0)));
        // TCSF missing in the second sample: blank, never zero.
        history.record(&later, now + Duration::from_secs(1));
        let path = temp_csv("all-sensors");
        export_all_sensors_csv(&path, &history, now).unwrap();
        assert_eq!(std::str::from_utf8(&std::fs::read(&path).unwrap()).unwrap(), "elapsed_seconds,TC0P,TCSF\n0.000,61.500,40.000\n1.000,63.000,\n");
        assert!(export_all_sensors_csv(&path, &history, now).is_err());
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn png_crc_and_adler_match_known_vectors() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b"IEND"), 0xAE42_6082);
        assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
        assert_eq!(adler32(b""), 1);
    }
    #[test]
    fn sensor_chart_png_has_valid_png_structure() {
        let now = Instant::now();
        let mut history = History::default();
        for (secs, value) in [(0u64, 60.0f32), (1, 66.0), (2, 63.0)] {
            let mut sample = snapshot(now + Duration::from_secs(secs));
            sample.temperatures.push(temperature("TC0P", "CPU", Some(value)));
            history.record(&sample, now + Duration::from_secs(secs));
        }
        let path = temp_csv("sensor-chart").with_extension("png");
        export_sensor_png(&path, &history, "TC0P", now).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(&bytes[..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
        assert_eq!(&bytes[12..16], b"IHDR");
        assert_eq!(u32::from_be_bytes(bytes[16..20].try_into().unwrap()), 1200);
        assert_eq!(u32::from_be_bytes(bytes[20..24].try_into().unwrap()), 675);
        assert!(bytes.windows(4).any(|w| w == b"IDAT"));
        assert!(bytes.windows(4).any(|w| w == b"IEND"));
        assert!(export_sensor_png(&path, &history, "TC0P", now).is_err(), "must never overwrite");
        assert!(export_sensor_png(&path, &history, "MISSING", now).is_err());
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn history_is_bounded() {
        let now = Instant::now();
        let mut h = History::default();
        for n in 0..100 {
            let at = now + Duration::from_secs(n);
            h.record(&snapshot(at), at);
        }
        assert_eq!(h.len(), 60);
    }
}
