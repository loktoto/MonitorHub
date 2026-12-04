//! Zero-admin native Windows storage IOCTL probe (`IOCTL_STORAGE_QUERY_PROPERTY`).
//!
//! Reads directly from `\\.\PhysicalDriveN` with metadata-only access (`dwDesiredAccess = 0`):
//! - Live drive temperatures + warning/critical thresholds (`StorageDeviceTemperatureProperty`)
//! - Full NVMe S.M.A.R.T. / Health Information Log (`NVME_LOG_PAGE_HEALTH_INFO` = 0x02):
//!   composite temp, thermal sensors 1–8, health %, wear %, available spare & threshold,
//!   total data read/written (TBW), power-on hours, power cycles, unsafe shutdowns,
//!   media errors, critical warning flags.
//! - TRIM support (`StorageDeviceTrimProperty`)
//! - Solid-state vs mechanical seek penalty (`StorageDeviceSeekPenaltyProperty`)
//! - Device identity (`StorageDeviceProperty`: vendor, product, revision, serial, bus type).

use serde::{Deserialize, Serialize};

#[cfg(any(target_os = "windows", test))]
const STORAGE_PROTOCOL_HEADER_SIZE: usize = 8;
#[cfg(any(target_os = "windows", test))]
const STORAGE_PROTOCOL_DATA_SIZE: usize = 40;
#[cfg(any(target_os = "windows", test))]
const NVME_HEALTH_LOG_SIZE: usize = 512;
#[cfg(any(target_os = "windows", test))]
const PROTOCOL_TYPE_NVME: u32 = 3;
#[cfg(any(target_os = "windows", test))]
const NVME_DATA_TYPE_LOG_PAGE: u32 = 2;

/// Live & health telemetry read directly from a physical storage drive.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DriveLiveHealth {
    pub device_index: u32,
    pub model: String,
    pub vendor: String,
    pub firmware: String,
    pub serial: String,
    pub trim_enabled: Option<bool>,
    pub solid_state: Option<bool>,
    /// Composite / primary drive temperature in Celsius.
    pub temperature_c: Option<f32>,
    /// Additional thermal sensors (e.g. NVMe controller / NAND sensors 1..8).
    pub extra_temps_c: Vec<(String, f32)>,
    pub warning_temp_c: Option<i16>,
    pub critical_temp_c: Option<i16>,
    /// Percentage of rated endurance used (0..=100+). Health remaining = 100 - wear.
    pub percentage_used: Option<u8>,
    pub available_spare: Option<u8>,
    pub available_spare_threshold: Option<u8>,
    pub data_read_bytes: Option<u64>,
    pub data_written_bytes: Option<u64>,
    pub power_cycles: Option<u64>,
    pub power_on_hours: Option<u64>,
    pub unsafe_shutdowns: Option<u64>,
    pub media_errors: Option<u64>,
    pub critical_warning: Option<u8>,
}

impl DriveLiveHealth {
    /// Derived remaining health percentage (`100 - percentage_used`, clamped 0..=100).
    pub fn health_percent(&self) -> Option<u8> {
        self.percentage_used.map(|used| 100u8.saturating_sub(used))
    }
}

/// Parse a 512-byte NVMe SMART / Health Information Log (Log Page 0x02).
pub fn parse_nvme_health_log(raw: &[u8], out: &mut DriveLiveHealth) -> bool {
    if raw.len() < 216 {
        return false;
    }
    let u16_le = |off: usize| u16::from_le_bytes([raw[off], raw[off + 1]]);
    let u64_le = |off: usize| {
        u64::from_le_bytes([
            raw[off],
            raw[off + 1],
            raw[off + 2],
            raw[off + 3],
            raw[off + 4],
            raw[off + 5],
            raw[off + 6],
            raw[off + 7],
        ])
    };

    out.critical_warning = Some(raw[0]);
    let comp_k = u16_le(1);
    if comp_k > 200 && comp_k < 500 {
        out.temperature_c = Some(comp_k as f32 - 273.15);
    }
    let avail_spare = raw[3];
    if avail_spare <= 100 {
        out.available_spare = Some(avail_spare);
    }
    let spare_thresh = raw[4];
    if spare_thresh <= 100 {
        out.available_spare_threshold = Some(spare_thresh);
    }
    out.percentage_used = Some(raw[5]);
    // NVMe Data Units are in 1000 * 512 bytes = 512,000 bytes per unit.
    out.data_read_bytes = Some(u64_le(32).saturating_mul(512_000));
    out.data_written_bytes = Some(u64_le(48).saturating_mul(512_000));
    out.power_cycles = Some(u64_le(112));
    out.power_on_hours = Some(u64_le(128));
    out.unsafe_shutdowns = Some(u64_le(144));
    out.media_errors = Some(u64_le(160));

    // Temperature Sensors 1..=8 at offsets 200..216 (each u16 in Kelvin)
    out.extra_temps_c.clear();
    for i in 0..8 {
        let tk = u16_le(200 + i * 2);
        if tk > 200 && tk < 500 {
            let c = tk as f32 - 273.15;
            out.extra_temps_c.push((format!("Sensor {}", i + 1), c));
        }
    }
    true
}

#[cfg(any(target_os = "windows", test))]
fn parse_nvme_health_descriptor(raw: &[u8], out: &mut DriveLiveHealth) -> Option<()> {
    let descriptor_size = STORAGE_PROTOCOL_HEADER_SIZE + STORAGE_PROTOCOL_DATA_SIZE;
    let u32_at = |offset| {
        raw.get(offset..offset + 4)
            .and_then(|field| <[u8; 4]>::try_from(field).ok())
            .map(u32::from_le_bytes)
    };
    if u32_at(0)? as usize != descriptor_size
        || u32_at(4)? as usize != descriptor_size
        || u32_at(8)? != PROTOCOL_TYPE_NVME
        || u32_at(12)? != NVME_DATA_TYPE_LOG_PAGE
    {
        return None;
    }
    let offset = u32_at(24)? as usize;
    let length = u32_at(28)? as usize;
    if offset < STORAGE_PROTOCOL_DATA_SIZE || length < NVME_HEALTH_LOG_SIZE {
        return None;
    }
    let start = STORAGE_PROTOCOL_HEADER_SIZE.checked_add(offset)?;
    let end = start.checked_add(length)?;
    let payload = raw.get(start..end)?;
    parse_nvme_health_log(payload, out).then_some(())
}

#[cfg(any(target_os = "windows", test))]
fn parse_storage_temperature_descriptor(raw: &[u8], out: &mut DriveLiveHealth) -> Option<()> {
    const HEADER_SIZE: usize = 24;
    const INFO_SIZE: usize = 16;
    let header = raw.get(..HEADER_SIZE)?;
    let version = u32::from_le_bytes(header[..4].try_into().ok()?) as usize;
    let size = u32::from_le_bytes(header[4..8].try_into().ok()?) as usize;
    let count = u16::from_le_bytes(header[12..14].try_into().ok()?) as usize;
    if version < HEADER_SIZE || size < version || size > raw.len() {
        return None;
    }
    let entries = raw.get(HEADER_SIZE..HEADER_SIZE + count * INFO_SIZE)?;
    if HEADER_SIZE + entries.len() > size {
        return None;
    }

    let critical = i16::from_le_bytes(header[8..10].try_into().ok()?);
    let warning = i16::from_le_bytes(header[10..12].try_into().ok()?);
    out.critical_temp_c = (30..=125).contains(&critical).then_some(critical);
    out.warning_temp_c = (30..=125).contains(&warning).then_some(warning);
    for entry in entries.as_chunks::<INFO_SIZE>().0 {
        let index = u16::from_le_bytes([entry[0], entry[1]]);
        let temp = i16::from_le_bytes([entry[2], entry[3]]);
        if (-20..=150).contains(&temp) {
            if index == 0 {
                out.temperature_c = Some(f32::from(temp));
            } else {
                out.extra_temps_c
                    .push((format!("Sensor {index}"), f32::from(temp)));
            }
        }
    }
    Some(())
}

#[cfg(target_os = "windows")]
mod imp {
    use super::{
        parse_nvme_health_descriptor, parse_storage_temperature_descriptor, DriveLiveHealth,
        NVME_DATA_TYPE_LOG_PAGE, NVME_HEALTH_LOG_SIZE, PROTOCOL_TYPE_NVME,
        STORAGE_PROTOCOL_DATA_SIZE, STORAGE_PROTOCOL_HEADER_SIZE,
    };
    use std::ffi::c_void;

    const FILE_SHARE_READ: u32 = 1;
    const FILE_SHARE_WRITE: u32 = 2;
    const OPEN_EXISTING: u32 = 3;
    const IOCTL_STORAGE_QUERY_PROPERTY: u32 = 0x002D_1400;
    // STORAGE_PROPERTY_ID values from winioctl.h for device queries.
    const STORAGE_DEVICE_PROTOCOL_SPECIFIC_PROPERTY: u32 = 50;
    const STORAGE_DEVICE_TEMPERATURE_PROPERTY: u32 = 52;
    const NVME_LOG_PAGE_HEALTH_INFO: u32 = 2;
    const INVALID_HANDLE: isize = -1;

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateFileW(
            name: *const u16,
            access: u32,
            share: u32,
            sec: *const c_void,
            disp: u32,
            flags: u32,
            tmpl: *mut c_void,
        ) -> *mut c_void;
        fn DeviceIoControl(
            handle: *mut c_void,
            code: u32,
            in_buf: *const u8,
            in_len: u32,
            out_buf: *mut u8,
            out_len: u32,
            bytes_returned: *mut u32,
            overlapped: *mut c_void,
        ) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }

    pub fn probe_all() -> Vec<DriveLiveHealth> {
        let mut out = Vec::new();
        // Probe up to 16 physical drives (fast: missing handles fail in microseconds).
        for index in 0..16u32 {
            if let Some(drive) = probe_one(index) {
                out.push(drive);
            }
        }
        out
    }

    fn probe_one(index: u32) -> Option<DriveLiveHealth> {
        let path: Vec<u16> = format!(r"\\.\PhysicalDrive{index}")
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let handle = unsafe {
            CreateFileW(
                path.as_ptr(),
                0, // metadata-only read access (no admin required)
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                std::ptr::null(),
                OPEN_EXISTING,
                0,
                std::ptr::null_mut(),
            )
        };
        if handle.is_null() || handle as isize == INVALID_HANDLE {
            return None;
        }

        let mut health = DriveLiveHealth {
            device_index: index,
            ..Default::default()
        };

        let mut out_buf = vec![0u8; 1024];
        let mut ret = 0u32;

        // 1. StorageDeviceProperty (0) -> vendor, product, revision, serial
        let mut q_dev = [0u8; 12];
        q_dev[0..4].copy_from_slice(&0u32.to_le_bytes());
        let ok_dev = unsafe {
            DeviceIoControl(
                handle,
                IOCTL_STORAGE_QUERY_PROPERTY,
                q_dev.as_ptr(),
                q_dev.len() as u32,
                out_buf.as_mut_ptr(),
                out_buf.len() as u32,
                &mut ret,
                std::ptr::null_mut(),
            ) != 0
        };
        if ok_dev && ret >= 36 {
            let slice = &out_buf[..ret as usize];
            let u32_at = |off: usize| {
                u32::from_le_bytes([slice[off], slice[off + 1], slice[off + 2], slice[off + 3]])
                    as usize
            };
            let read_cstr = |off: usize| -> String {
                if off == 0 || off >= slice.len() {
                    return String::new();
                }
                let sub = &slice[off..];
                let end = sub.iter().position(|&b| b == 0).unwrap_or(sub.len());
                String::from_utf8_lossy(&sub[..end]).trim().to_owned()
            };
            health.vendor = read_cstr(u32_at(12));
            health.model = read_cstr(u32_at(16));
            health.firmware = read_cstr(u32_at(20));
            health.serial = read_cstr(u32_at(24));
        }

        // 2. StorageDeviceSeekPenaltyProperty (7)
        let mut q_seek = [0u8; 12];
        q_seek[0..4].copy_from_slice(&7u32.to_le_bytes());
        if unsafe {
            DeviceIoControl(
                handle,
                IOCTL_STORAGE_QUERY_PROPERTY,
                q_seek.as_ptr(),
                q_seek.len() as u32,
                out_buf.as_mut_ptr(),
                out_buf.len() as u32,
                &mut ret,
                std::ptr::null_mut(),
            ) != 0
        } && ret >= 9
        {
            health.solid_state = Some(out_buf[8] == 0);
        }

        // 3. StorageDeviceTrimProperty (8)
        let mut q_trim = [0u8; 12];
        q_trim[0..4].copy_from_slice(&8u32.to_le_bytes());
        if unsafe {
            DeviceIoControl(
                handle,
                IOCTL_STORAGE_QUERY_PROPERTY,
                q_trim.as_ptr(),
                q_trim.len() as u32,
                out_buf.as_mut_ptr(),
                out_buf.len() as u32,
                &mut ret,
                std::ptr::null_mut(),
            ) != 0
        } && ret >= 9
        {
            health.trim_enabled = Some(out_buf[8] != 0);
        }

        // 4. StorageDeviceTemperatureProperty
        let mut q_temp = [0u8; 12];
        q_temp[0..4].copy_from_slice(&STORAGE_DEVICE_TEMPERATURE_PROPERTY.to_le_bytes());
        if unsafe {
            DeviceIoControl(
                handle,
                IOCTL_STORAGE_QUERY_PROPERTY,
                q_temp.as_ptr(),
                q_temp.len() as u32,
                out_buf.as_mut_ptr(),
                out_buf.len() as u32,
                &mut ret,
                std::ptr::null_mut(),
            ) != 0
        } {
            let raw = out_buf.get(..ret as usize).unwrap_or_default();
            let _ = parse_storage_temperature_descriptor(raw, &mut health);
        }

        // 5. NVMe SMART / Health Information Log.
        let mut nvme =
            [0u8; STORAGE_PROTOCOL_HEADER_SIZE + STORAGE_PROTOCOL_DATA_SIZE + NVME_HEALTH_LOG_SIZE];
        nvme[0..4].copy_from_slice(&STORAGE_DEVICE_PROTOCOL_SPECIFIC_PROPERTY.to_le_bytes());
        nvme[8..12].copy_from_slice(&PROTOCOL_TYPE_NVME.to_le_bytes());
        nvme[12..16].copy_from_slice(&NVME_DATA_TYPE_LOG_PAGE.to_le_bytes());
        nvme[16..20].copy_from_slice(&NVME_LOG_PAGE_HEALTH_INFO.to_le_bytes());
        nvme[24..28].copy_from_slice(&(STORAGE_PROTOCOL_DATA_SIZE as u32).to_le_bytes());
        nvme[28..32].copy_from_slice(&(NVME_HEALTH_LOG_SIZE as u32).to_le_bytes());
        // The IOCTL accepts one shared property-query/descriptor buffer.
        let nvme_buffer = nvme.as_mut_ptr();
        if unsafe {
            DeviceIoControl(
                handle,
                IOCTL_STORAGE_QUERY_PROPERTY,
                nvme_buffer,
                nvme.len() as u32,
                nvme_buffer,
                nvme.len() as u32,
                &mut ret,
                std::ptr::null_mut(),
            ) != 0
        } {
            let raw = nvme.get(..ret as usize).unwrap_or_default();
            let _ = parse_nvme_health_descriptor(raw, &mut health);
        }

        unsafe { CloseHandle(handle) };
        Some(health)
    }
}

#[cfg(target_os = "windows")]
pub use imp::probe_all;

#[cfg(not(target_os = "windows"))]
pub fn probe_all() -> Vec<DriveLiveHealth> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nvme_descriptor_uses_declared_payload_and_rejects_truncation() {
        let offset = 48u32;
        let start = STORAGE_PROTOCOL_HEADER_SIZE + offset as usize;
        let mut raw = vec![0u8; start + NVME_HEALTH_LOG_SIZE];
        for (field, value) in [
            (0, 48),
            (4, 48),
            (8, PROTOCOL_TYPE_NVME),
            (12, NVME_DATA_TYPE_LOG_PAGE),
            (24, offset),
            (28, NVME_HEALTH_LOG_SIZE as u32),
        ] {
            raw[field..field + 4].copy_from_slice(&value.to_le_bytes());
        }
        raw[start + 1..start + 3].copy_from_slice(&322u16.to_le_bytes());
        raw[start + 5] = 6;

        let mut health = DriveLiveHealth::default();
        assert!(parse_nvme_health_descriptor(&raw[..raw.len() - 1], &mut health).is_none());
        assert_eq!(health.percentage_used, None);
        assert!(parse_nvme_health_descriptor(&raw, &mut health).is_some());
        assert_eq!(health.health_percent(), Some(94));
        assert!((health.temperature_c.unwrap() - 48.85).abs() < 0.05);

        raw[24..28].copy_from_slice(&32u32.to_le_bytes());
        assert!(parse_nvme_health_descriptor(&raw, &mut health).is_none());
    }

    #[test]
    fn storage_temperature_uses_sensor_identity_and_validates_reported_size() {
        let mut raw = [0u8; 56];
        raw[0..4].copy_from_slice(&40u32.to_le_bytes());
        raw[4..8].copy_from_slice(&56u32.to_le_bytes());
        raw[8..10].copy_from_slice(&100i16.to_le_bytes());
        raw[10..12].copy_from_slice(&85i16.to_le_bytes());
        raw[12..14].copy_from_slice(&2u16.to_le_bytes());
        raw[24..26].copy_from_slice(&3u16.to_le_bytes());
        raw[26..28].copy_from_slice(&57i16.to_le_bytes());
        raw[42..44].copy_from_slice(&45i16.to_le_bytes());

        let mut health = DriveLiveHealth::default();
        assert!(parse_storage_temperature_descriptor(&raw[..55], &mut health).is_none());
        assert_eq!(health.temperature_c, None);
        assert!(parse_storage_temperature_descriptor(&raw, &mut health).is_some());
        assert_eq!(health.temperature_c, Some(45.0));
        assert_eq!(health.extra_temps_c, [("Sensor 3".into(), 57.0)]);
        assert_eq!(health.critical_temp_c, Some(100));
        assert_eq!(health.warning_temp_c, Some(85));
    }

    #[test]
    fn parses_nvme_smart_log_page_accurately() {
        let mut raw = vec![0u8; 512];
        raw[0] = 0; // critical warning
        raw[1..3].copy_from_slice(&322u16.to_le_bytes()); // 48.85 C
        raw[3] = 100; // available spare
        raw[4] = 10; // spare threshold
        raw[5] = 6; // percentage used -> 94% remaining
        raw[32..40].copy_from_slice(&1000u64.to_le_bytes());
        raw[48..56].copy_from_slice(&500u64.to_le_bytes());
        raw[112..120].copy_from_slice(&123u64.to_le_bytes());
        raw[128..136].copy_from_slice(&4567u64.to_le_bytes());
        raw[144..152].copy_from_slice(&9u64.to_le_bytes());
        raw[160..168].copy_from_slice(&0u64.to_le_bytes());
        raw[200..202].copy_from_slice(&325u16.to_le_bytes()); // Sensor 1 = 51.85 C

        let mut health = DriveLiveHealth::default();
        assert!(parse_nvme_health_log(&raw, &mut health));
        assert!((health.temperature_c.unwrap() - 48.85).abs() < 0.05);
        assert_eq!(health.health_percent(), Some(94));
        assert_eq!(health.available_spare, Some(100));
        assert_eq!(health.available_spare_threshold, Some(10));
        assert_eq!(health.data_read_bytes, Some(512_000_000));
        assert_eq!(health.data_written_bytes, Some(256_000_000));
        assert_eq!(health.power_cycles, Some(123));
        assert_eq!(health.power_on_hours, Some(4567));
        assert_eq!(health.unsafe_shutdowns, Some(9));
        assert_eq!(health.media_errors, Some(0));
        assert_eq!(health.extra_temps_c.len(), 1);
    }
}
