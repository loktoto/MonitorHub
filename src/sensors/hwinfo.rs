//! Read-only integration with optional local Windows sensor registry & shared-memory bus.
//!
//! Uses neutral provenance labels (`Sensor Bus`) and strictly classifies every
//! reading into its owning [`HardwareDomain`].

use super::{classify_domain, is_hotspot_label, HardwareDomain, Sensor, Unit};
use std::collections::BTreeMap;

const SOURCE: &str = "Sensor Bus";

fn is_cpu_core_label(device: &str, label: &str) -> bool {
    let dev_cpu =
        device.starts_with("CPU [#") || classify_domain(device, label, "") == HardwareDomain::Cpu;
    if !dev_cpu {
        return false;
    }
    let lower = label.to_ascii_lowercase();
    if lower.contains("distance to tjmax") || lower.contains("limit") || lower.contains("throttl") {
        return false;
    }
    if lower.contains("tctl") || lower.contains("tdie") || lower.contains("ccd") {
        return true;
    }
    [
        "Core ", "P-Core ", "E-Core ", "Core #", "P-Core #", "E-Core #",
    ]
    .iter()
    .any(|prefix| {
        label.strip_prefix(prefix).is_some_and(|n| {
            let n = n.trim_start_matches('#');
            let (id, qualifier) = n.split_once(' ').unwrap_or((n, ""));
            id.parse::<u32>().is_ok()
                && matches!(qualifier, "" | "(P-core)" | "(E-core)" | "(Tdie)")
        })
    })
}

fn decode(rows: impl IntoIterator<Item = (String, String, String)>) -> Vec<Sensor> {
    let mut sensors = BTreeMap::new();
    for (device, label, formatted) in rows {
        let device = device.trim();
        let label = label.trim();
        if [device, label]
            .iter()
            .any(|s| s.is_empty() || s.len() > 512 || s.chars().any(char::is_control))
            || label.to_ascii_lowercase().contains("distance to tjmax")
        {
            continue;
        }
        let formatted = formatted.trim();
        let (number, unit, factor, fahrenheit) = if let Some(s) = formatted.strip_suffix("°C") {
            (s, Unit::Celsius, 1.0_f32, false)
        } else if let Some(s) = formatted.strip_suffix("°F") {
            (s, Unit::Celsius, 1.0_f32, true)
        } else if let Some(s) = formatted.strip_suffix("RPM") {
            (s, Unit::Rpm, 1.0_f32, false)
        } else if let Some(s) = formatted.strip_suffix("mV") {
            (s, Unit::Volts, 0.001_f32, false)
        } else if let Some(s) = formatted.strip_suffix('V') {
            (s, Unit::Volts, 1.0_f32, false)
        } else if let Some(s) = formatted.strip_suffix('W') {
            (s, Unit::Watts, 1.0_f32, false)
        } else if let Some(s) = formatted.strip_suffix("MHz") {
            (s, Unit::Mhz, 1.0_f32, false)
        } else if let Some(s) = formatted.strip_suffix("GHz") {
            (s, Unit::Mhz, 1000.0_f32, false)
        } else if let Some(s) = formatted.strip_suffix('%') {
            (s, Unit::Percent, 1.0_f32, false)
        } else {
            continue;
        };
        let value = number
            .trim()
            .replace(',', ".")
            .parse::<f32>()
            .ok()
            .map(|n| {
                if fahrenheit {
                    (n - 32.0) * 5.0 / 9.0
                } else {
                    n * factor
                }
            })
            .filter(|n| {
                n.is_finite()
                    && match unit {
                        Unit::Celsius => (-20.0..=150.0).contains(n),
                        Unit::Rpm => (0.0..=20_000.0).contains(n),
                        Unit::Volts => (0.0..=25.0).contains(n),
                        Unit::Watts => (0.0..=2_000.0).contains(n),
                        Unit::Mhz => (0.0..=12_000.0).contains(n),
                        Unit::Percent => (0.0..=100.0).contains(n),
                        Unit::Flag => (0.0..=1.0).contains(n),
                    }
            });
        let key = format!("bus:{unit:?}:{}:{device}/{label}", device.len());
        let domain = classify_domain(device, label, &key);
        let cpu_core = unit == Unit::Celsius && is_cpu_core_label(device, label);
        let hot_spot = unit == Unit::Celsius && is_hotspot_label(label);
        let sensor = Sensor {
            key: key.clone(),
            label: label.to_owned(),
            source: SOURCE,
            domain,
            device: device.to_owned(),
            value,
            unit,
            cpu_core,
            hot_spot,
        };
        sensors
            .entry(key)
            .and_modify(|row| *row = None)
            .or_insert(Some(sensor));
    }
    sensors.into_values().flatten().collect()
}

#[cfg(target_os = "windows")]
pub(crate) fn sample(enabled: bool) -> (super::ExternalThermals, Vec<Sensor>) {
    use super::ExternalThermals;
    use winreg::{enums::*, RegKey};

    if !enabled {
        return (ExternalThermals::Disabled, Vec::new());
    }
    // 1. Check read-only shared memory sensor bus if published on this machine.
    if let Some(rows) = read_shared_memory() {
        if !rows.is_empty() {
            return (ExternalThermals::Connected, rows);
        }
    }
    // 2. Fallback to read-only registry telemetry table.
    for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        let key = RegKey::predef(hive)
            .open_subkey_with_flags(r"SOFTWARE\HWiNFO64\VSB", KEY_READ | KEY_WOW64_64KEY);
        if let Some(rows) = key.ok().and_then(|key| read_key(&key)) {
            return (ExternalThermals::Connected, rows);
        }
    }
    (ExternalThermals::Unavailable, Vec::new())
}

/// Read standard local shared-memory sensor table (read-only `FILE_MAP_READ`)
/// when a local hardware monitoring daemon exports it.
#[cfg(target_os = "windows")]
fn read_shared_memory() -> Option<Vec<Sensor>> {
    use std::ffi::c_void;

    const FILE_MAP_READ: u32 = 0x0004;
    const SIG_SENSOR_BUS: u32 = 0x5369_5748; // little-endian header signature

    #[link(name = "kernel32")]
    extern "system" {
        fn OpenFileMappingW(access: u32, inherit: i32, name: *const u16) -> *mut c_void;
        fn MapViewOfFile(
            mapping: *mut c_void,
            access: u32,
            off_hi: u32,
            off_lo: u32,
            bytes: usize,
        ) -> *const c_void;
        fn UnmapViewOfFile(ptr: *const c_void) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }

    let mut handle = std::ptr::null_mut();
    for name in ["Global\\HWiNFO_SENS_SM2", "Local\\HWiNFO_SENS_SM2"] {
        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        let h = unsafe { OpenFileMappingW(FILE_MAP_READ, 0, wide.as_ptr()) };
        if !h.is_null() {
            handle = h;
            break;
        }
    }
    if handle.is_null() {
        return None;
    }

    // Map header first (44 bytes)
    let hdr_ptr = unsafe { MapViewOfFile(handle, FILE_MAP_READ, 0, 0, 44) };
    if hdr_ptr.is_null() {
        unsafe { CloseHandle(handle) };
        return None;
    }
    let hdr = unsafe { std::slice::from_raw_parts(hdr_ptr as *const u8, 44) };
    let u32_at = |buf: &[u8], off: usize| -> u32 {
        u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
    };
    let sig = u32_at(hdr, 0);
    let sensor_off = u32_at(hdr, 20) as usize;
    let sensor_sz = u32_at(hdr, 24) as usize;
    let sensor_cnt = u32_at(hdr, 28) as usize;
    let read_off = u32_at(hdr, 32) as usize;
    let read_sz = u32_at(hdr, 36) as usize;
    let read_cnt = u32_at(hdr, 40) as usize;
    unsafe { UnmapViewOfFile(hdr_ptr) };

    let total_size = read_off
        .checked_add(read_sz.checked_mul(read_cnt)?)?
        .max(sensor_off.checked_add(sensor_sz.checked_mul(sensor_cnt)?)?);
    if sig != SIG_SENSOR_BUS
        || sensor_sz < 264
        || read_sz < 312
        || sensor_cnt > 1024
        || read_cnt > 8192
        || total_size > 16 * 1024 * 1024
    {
        unsafe { CloseHandle(handle) };
        return None;
    }

    let view_ptr = unsafe { MapViewOfFile(handle, FILE_MAP_READ, 0, 0, total_size) };
    if view_ptr.is_null() {
        unsafe { CloseHandle(handle) };
        return None;
    }
    let bytes = unsafe { std::slice::from_raw_parts(view_ptr as *const u8, total_size) };

    let cstr = |slice: &[u8]| -> String {
        let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
        String::from_utf8_lossy(&slice[..end]).trim().to_owned()
    };

    let mut device_names = Vec::with_capacity(sensor_cnt);
    for i in 0..sensor_cnt {
        let base = sensor_off + i * sensor_sz;
        if base + 264 > bytes.len() {
            break;
        }
        // dwSensorID (4), dwSensorInst (4), szSensorNameOrig[128], szSensorNameUser[128]
        let user = cstr(&bytes[base + 136..base + 264]);
        let orig = cstr(&bytes[base + 8..base + 136]);
        device_names.push(if user.is_empty() { orig } else { user });
    }

    let mut out = Vec::new();
    for i in 0..read_cnt {
        let base = read_off + i * read_sz;
        if base + 312 > bytes.len() {
            break;
        }
        // tReading (4): 1=Temp, 2=Volt, 3=Fan, 4=Current, 5=Power, 6=Clock, 7=Usage
        let rtype = u32_at(bytes, base);
        let sensor_idx = u32_at(bytes, base + 4) as usize;
        let unit = match rtype {
            1 => Unit::Celsius,
            2 => Unit::Volts,
            3 => Unit::Rpm,
            5 => Unit::Watts,
            6 => Unit::Mhz,
            7 => Unit::Percent,
            _ => continue,
        };
        let label_orig = cstr(&bytes[base + 12..base + 140]);
        let label_user = cstr(&bytes[base + 140..base + 268]);
        let label = if label_user.is_empty() {
            label_orig
        } else {
            label_user
        };
        if label.is_empty() || label.to_ascii_lowercase().contains("distance to tjmax") {
            continue;
        }
        let val_f64 = f64::from_le_bytes([
            bytes[base + 284],
            bytes[base + 285],
            bytes[base + 286],
            bytes[base + 287],
            bytes[base + 288],
            bytes[base + 289],
            bytes[base + 290],
            bytes[base + 291],
        ]);
        let value = (val_f64.is_finite())
            .then_some(val_f64 as f32)
            .filter(|v| match unit {
                Unit::Celsius => (-20.0..=150.0).contains(v),
                Unit::Rpm => (0.0..=20_000.0).contains(v),
                Unit::Volts => (0.0..=25.0).contains(v),
                Unit::Watts => (0.0..=2_000.0).contains(v),
                Unit::Mhz => (0.0..=12_000.0).contains(v),
                Unit::Percent => (0.0..=100.0).contains(v),
                Unit::Flag => (0.0..=1.0).contains(v),
            });
        let device = device_names
            .get(sensor_idx)
            .cloned()
            .unwrap_or_else(|| "System".into());
        let key = format!("smbus:{unit:?}:{sensor_idx}:{label}");
        let domain = classify_domain(&device, &label, &key);
        let cpu_core = unit == Unit::Celsius && is_cpu_core_label(&device, &label);
        let hot_spot = unit == Unit::Celsius && is_hotspot_label(&label);
        out.push(Sensor {
            key,
            label,
            source: SOURCE,
            domain,
            device,
            value,
            unit,
            cpu_core,
            hot_spot,
        });
    }

    unsafe {
        UnmapViewOfFile(view_ptr);
        CloseHandle(handle);
    }
    Some(out)
}

#[cfg(target_os = "windows")]
fn read_key(key: &winreg::RegKey) -> Option<Vec<Sensor>> {
    use std::time::UNIX_EPOCH;
    use winreg::RegKeyMetadata;

    const UNIX_EPOCH_TICKS: u64 = 116_444_736_000_000_000;
    const TICKS_PER_SECOND: u64 = 10_000_000;
    let ticks = |info: &RegKeyMetadata| {
        (u64::from(info.last_write_time.dwHighDateTime) << 32)
            | u64::from(info.last_write_time.dwLowDateTime)
    };
    let initial = key.query_info().ok()?;
    let written = ticks(&initial).checked_sub(UNIX_EPOCH_TICKS)?;
    let now = UNIX_EPOCH.elapsed().ok()?.as_nanos() / 100;
    if now.abs_diff(u128::from(written)) > u128::from(30 * TICKS_PER_SECOND)
        || !(1..=16_384).contains(&initial.values)
        || initial.max_value_len > 4096
        || initial.max_value_name_len > 128
    {
        return None;
    }

    let mut values = std::collections::HashMap::new();
    for entry in key.enum_values().take(initial.values as usize) {
        let (name, raw) = entry.ok()?;
        if let Ok(value) = winreg::types::FromRegValue::from_reg_value(&raw) {
            values.insert(name, value);
        }
    }
    if ticks(&key.query_info().ok()?) != ticks(&initial) {
        return None;
    }
    Some(decode(values.iter().filter_map(
        |(name, device): (&String, &String)| {
            let index = name.strip_prefix("Sensor")?;
            index.parse::<u32>().ok()?;
            let label = values.get(&format!("Label{index}"))?;
            let reading = values.get(&format!("Value{index}"))?;
            Some((device.clone(), label.clone(), reading.clone()))
        },
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn physical_core_package_ccd_and_fan_keep_distinct_identities_and_domains() {
        let rows = decode(
            [
                ("CPU [#0]: Intel", "Core 0 (P-core)", "113 °F"),
                ("CPU [#1]: AMD", "Core 0", "52,5 °C"),
                ("CPU [#1]: AMD", "CPU (Tctl/Tdie)", "58 °C"),
                ("CPU [#1]: AMD", "CPU CCD1 (Tdie)", "55 °C"),
                ("CPU [#1]: AMD", "Core 1 Distance to TjMAX", "55 °C"),
                ("GPU [#0]: NVIDIA RTX", "GPU Hot Spot", "66 °C"),
                ("Board", "Fan 2", "1200 RPM"),
                ("CPU [#0]: Intel", "Core 1", "4.3 GHz"),
            ]
            .map(|(d, l, v)| (d.to_owned(), l.to_owned(), v.to_owned())),
        );
        assert_eq!(rows.len(), 7);
        let cores: Vec<_> = rows.iter().filter(|s| s.cpu_core).collect();
        assert_eq!(cores.len(), 4);
        assert!(cores.iter().all(|s| s.domain == HardwareDomain::Cpu));
        assert!(cores.iter().any(|s| s.value == Some(45.0)));
        assert!(cores.iter().any(|s| s.value == Some(52.5)));
        let gpu = rows.iter().find(|s| s.hot_spot).unwrap();
        assert_eq!(gpu.domain, HardwareDomain::Gpu);
        assert_eq!(gpu.source, "Sensor Bus");
        assert!(!gpu.key.to_ascii_lowercase().contains("hwinfo"));
        let fan = rows.iter().find(|s| s.unit == Unit::Rpm).unwrap();
        assert_eq!(fan.value, Some(1200.0));
        assert_eq!(fan.domain, HardwareDomain::Motherboard);
        let clk = rows.iter().find(|s| s.unit == Unit::Mhz).unwrap();
        assert_eq!(clk.value, Some(4300.0));
    }

    #[test]
    fn ambiguous_labels_and_implausible_values_do_not_generate_measurements() {
        let rows = decode(
            [
                ("Board", "System", "42 °C"),
                ("Board", "System", "43 °C"),
                ("Board", "VRM", "300 °C"),
            ]
            .map(|(d, l, v)| (d.to_owned(), l.to_owned(), v.to_owned())),
        );
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].label, "VRM");
        assert_eq!(rows[0].value, None);
        assert_eq!(rows[0].domain, HardwareDomain::Motherboard);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn reads_a_sparse_registry_export_without_using_the_real_gadget_key() {
        use std::time::UNIX_EPOCH;
        use winreg::{enums::HKEY_CURRENT_USER, RegKey};

        let hive = RegKey::predef(HKEY_CURRENT_USER);
        let path = format!(
            "Software\\MonitorHubTest-{}-{}",
            std::process::id(),
            UNIX_EPOCH.elapsed().unwrap().as_nanos()
        );
        let readings = (|| {
            let (key, _) = hive.create_subkey(&path)?;
            key.set_value("Sensor12", &"CPU [#0]: Test chip")?;
            key.set_value("Label12", &"Core 1")?;
            key.set_value("Value12", &"49 °C")?;
            key.set_value("Sensor100", &"Board")?;
            key.set_value("Label100", &"Fan")?;
            key.set_value("Value100", &"1510 RPM")?;
            Ok::<_, std::io::Error>(read_key(&key))
        })();
        hive.delete_subkey(&path).unwrap();
        let readings = readings.unwrap().unwrap();
        assert!(readings.iter().any(|s| s.cpu_core && s.value == Some(49.0)));
        assert!(readings
            .iter()
            .any(|s| s.unit == Unit::Rpm && s.value == Some(1510.0)));
    }
}
