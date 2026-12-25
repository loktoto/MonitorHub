//! Local system hardware inventory and telemetry report export.
//!
//! Renders the complete hardware inventory plus a live sensor snapshot grouped
//! by hardware domain. Text and JSON are written locally and existing files are
//! never replaced. `redact` omits serials, MACs, paths, and
//! connected-device names so the result is safer to share.

use crate::{report::Format, specs::SystemSpecs, telemetry::Snapshot};
use std::{
    fs::OpenOptions,
    io::Write,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

struct Row {
    label: String,
    value: String,
}

fn row(label: impl Into<String>, value: impl Into<String>) -> Row {
    Row { label: label.into(), value: value.into() }
}

fn available<T: ToString>(value: Option<T>) -> String {
    value.map(|v| v.to_string()).unwrap_or_else(|| "unavailable".into())
}

fn fixed(value: Option<f32>, precision: usize) -> String {
    value.map(|v| format!("{v:.precision$}")).unwrap_or_else(|| "unavailable".into())
}

fn with(parts: &mut Vec<String>, cond: bool, text: impl FnOnce() -> String) {
    if cond {
        parts.push(text());
    }
}

fn maybe<T>(parts: &mut Vec<String>, value: Option<T>, text: impl FnOnce(T) -> String) {
    if let Some(v) = value {
        parts.push(text(v));
    }
}

fn add(detail: &mut String, cond: bool, text: impl FnOnce() -> String) {
    if cond {
        detail.push_str(&text());
    }
}

fn maybe_into<T>(detail: &mut String, value: Option<T>, text: impl FnOnce(T) -> String) {
    if let Some(v) = value {
        detail.push_str(&text(v));
    }
}

/// Storage utilization sensors embed `mount_point()` in both their provider key
/// (`storage:space:00:<mount>`) and label (`Space (<mount>)`). Hide that local
/// path when `redact` is enabled, matching `Volume` rows.
fn redact_sensor_key(key: &str, redact: bool) -> String {
    if redact {
        if let Some(rest) = key.strip_prefix("storage:space:") {
            if let Some(colon) = rest.find(':') {
                return format!("storage:space:{}:redacted", &rest[..colon]);
            }
        }
    }
    key.to_owned()
}

fn redact_sensor_label(label: &str, redact: bool) -> String {
    if redact {
        if let Some(mount) = label.strip_prefix("Space (").and_then(|rest| rest.strip_suffix(')')) {
            if mount.starts_with('/') || mount.starts_with('\\') || mount.as_bytes().get(1) == Some(&b':') {
                return "Space (redacted)".to_owned();
            }
        }
    }
    label.to_owned()
}

fn text_rows(specs: &SystemSpecs, snapshot: &Snapshot, redact: bool) -> Vec<(&'static str, Vec<Row>)> {
    let value = |text: &str| if text.trim().is_empty() { "unavailable".to_owned() } else { text.to_owned() };
    let cpu = &specs.cpu;

    let system = vec![
        row("Model", value(&specs.model_name)),
        row("Model identifier", value(&specs.model_id)),
        row("OS", format!("{} {}", specs.os_name, specs.os_version).trim().to_owned()),
        row("Kernel", value(&specs.kernel)),
        row("Firmware", value(&specs.firmware)),
        row("Board vendor", value(&specs.board_vendor)),
        row("Board model", value(&specs.board_model)),
        row("Board chipset", value(&specs.board_chipset)),
        row("Board version", value(&specs.board_version)),
        row("Chassis", value(&specs.chassis)),
        row("Board identifier", if redact { "redacted".into() } else { value(specs.board_id.as_deref().unwrap_or("")) }),
        row("Sources", value(&specs.sources)),
    ];

    let mut processor = vec![
        row("Name", value(&cpu.name)),
        row("Vendor", value(&cpu.vendor)),
        row("Architecture", value(&cpu.architecture)),
        row("Codename", value(&cpu.codename)),
        row("Lithography", value(&cpu.lithography)),
        row("Family / description", value(&cpu.description)),
        row("Socket", value(&cpu.socket)),
        row("Stepping", value(&cpu.stepping)),
        row("Reference clock (BCLK)", cpu.ext_clock_mhz.map(|m| format!("{m} MHz")).unwrap_or_else(|| "unavailable".into())),
        row("Cores (physical / logical)", format!("{} / {}", available(cpu.physical_cores.map(u64::from)), available(cpu.logical_cores.map(u64::from)))),
        row("Clock (base / max)", format!("{} / {} MHz", available(cpu.base_mhz), available(cpu.max_mhz))),
        row("Cache L1I / L1D / L2 / L3", [cpu.l1_instruction_bytes, cpu.l1_data_bytes, cpu.l2_bytes, cpu.l3_bytes].map(available).join(" / ")),
        row("Clock at collection", format!("{} MHz", available(cpu.current_mhz))),
        row("Instruction sets", value(&cpu.instructions)),
        row(
            "Virtualization (firmware)",
            cpu.virtualization.map(|enabled| if enabled { "enabled" } else { "not enabled" }.to_owned()).unwrap_or_else(|| "unavailable".into()),
        ),
        row("Processor ID", if redact { "redacted".into() } else { value(&cpu.processor_id) }),
        row(
            "Live CPU load",
            if snapshot.cores.is_empty() { "unavailable".into() } else { format!("{:.0}% across {} logical cores", snapshot.cpu_usage, snapshot.cores.len()) },
        ),
    ];
    if let (Some(performance), Some(efficiency)) = (cpu.performance_cores, cpu.efficiency_cores) {
        processor.push(row("Performance / efficiency cores", format!("{performance} / {efficiency}")));
    }

    let mut memory = vec![
        row("Installed", format!("{} bytes", available(specs.memory.total_bytes))),
        row("In use", if snapshot.memory_total > 0 { format!("{} / {} bytes", snapshot.memory_used, snapshot.memory_total) } else { "unavailable".into() }),
        row("Slots (used / total)", format!("{} / {}", available(specs.memory.slots_used.map(u64::from)), available(specs.memory.slots_total.map(u64::from)))),
        row("Maximum capacity", format!("{} bytes", available(specs.memory.max_capacity_bytes))),
        row("Channel topology", value(&specs.memory.channel_mode)),
        row("ECC / upgradeable", format!("{} / {}", available(specs.memory.ecc), available(specs.memory.upgradeable))),
    ];
    for module in &specs.memory.modules {
        let mut parts = vec![module.display_slot(0), value(&module.kind), available(module.size_bytes), format!("rated {}", available(module.speed_mhz))];
        maybe(&mut parts, module.configured_mhz, |v| format!("running {v} MT/s"));
        maybe(&mut parts, module.rank, |v| format!("{v}R"));
        with(&mut parts, !module.form_factor.is_empty(), || module.form_factor.clone());
        maybe(&mut parts, module.configured_voltage_mv, |v| format!("{:.3} V", v as f64 / 1000.0));
        if let (Some(data), Some(total)) = (module.data_width, module.total_width) {
            parts.push(format!("{data}/{total}-bit bus"));
        }
        with(&mut parts, !module.manufacturer.is_empty(), || module.manufacturer.clone());
        with(&mut parts, !module.part_number.is_empty(), || format!("part {}", module.part_number));
        with(&mut parts, !redact && !module.serial.is_empty(), || format!("serial {}", module.serial));
        memory.push(row("Module", parts.join(" · ")));
    }

    let mut graphics: Vec<Row> = specs
        .graphics
        .iter()
        .map(|gpu| {
            let mut parts = vec![
                value(&gpu.name),
                value(&gpu.chipset),
                value(&gpu.device_id),
                format!("VRAM {}", available(gpu.vram_bytes)),
                format!("bus {}", value(&gpu.bus)),
            ];
            with(&mut parts, !gpu.driver.is_empty(), || format!("driver {}", gpu.driver));
            let mut detail = parts.join(" · ");
            add(&mut detail, !gpu.driver_date.is_empty(), || format!(" ({})", gpu.driver_date));
            add(&mut detail, !gpu.bios.is_empty(), || format!(" · BIOS {}", gpu.bios));
            add(&mut detail, !gpu.status.is_empty(), || format!(" · {}", gpu.status));
            row("Adapter", detail)
        })
        .collect();
    graphics.push(row("OS driver", value(&specs.gpu_driver)));
    graphics.push(row("Driver date", value(&specs.gpu_driver_date)));
    graphics.push(row("Display mode", value(&specs.display)));
    for g in &snapshot.gpu_telemetry {
        if g.software {
            continue;
        }
        let mut parts = Vec::new();
        with(&mut parts, !g.architecture.is_empty(), || g.architecture.clone());
        maybe(&mut parts, g.cuda_cores, |cores| format!("{cores} CUDA cores"));
        with(&mut parts, !g.vram_type.is_empty(), || {
            let mut mem = g.vram_type.clone();
            maybe_into(&mut mem, g.vram_bus_width, |bw| format!(" {bw}-bit"));
            add(&mut mem, !g.vram_vendor.is_empty(), || format!(" ({})", g.vram_vendor));
            mem
        });
        maybe(&mut parts, g.temp_core_c, |c| format!("Core {c:.1} °C"));
        maybe(&mut parts, g.temp_hotspot_c, |hs| format!("Hot Spot {hs:.1} °C"));
        maybe(&mut parts, g.power_draw_w, |w| format!("{w:.1} W"));
        maybe(&mut parts, g.voltage_mv, |mv| format!("{mv:.0} mV"));
        if let (Some(gen), Some(width)) = (g.pcie_gen_current, g.pcie_width_current) {
            parts.push(format!("PCIe Gen{gen} x{width}"));
        }
        if !parts.is_empty() {
            graphics.push(row(format!("Live telemetry ({})", g.name), parts.join(" · ")));
        }
    }
    for gpu in &snapshot.gpus {
        graphics.push(row("Sensor source", format!("{} · {}", gpu.name, gpu.detail)));
    }

    let mut displays: Vec<Row> = specs
        .monitors
        .iter()
        .map(|monitor| {
            let mut detail = format!("{} · {}", value(&monitor.manufacturer), value(&monitor.model));
            add(&mut detail, !redact && !monitor.serial.is_empty(), || format!(" · serial {}", monitor.serial));
            maybe_into(&mut detail, monitor.year, |year| format!(" · {year}{}", monitor.week.map(|week| format!(" week {week}")).unwrap_or_default()));
            row("Display", detail)
        })
        .collect();
    if displays.is_empty() {
        displays.push(row("Display", "unavailable"));
    }

    let mut drivers: Vec<Row> = specs
        .drivers
        .iter()
        .map(|driver| {
            let name = if redact { "redacted".to_owned() } else { value(&driver.name) };
            let signed = match driver.signed {
                Some(true) => "signed",
                Some(false) => "unsigned",
                None => "signature unknown",
            };
            row("Driver", format!("{} · {} · version {} · {} · {}", name, value(&driver.class_name), value(&driver.version), value(&driver.provider), signed))
        })
        .collect();
    if drivers.is_empty() {
        drivers.push(row("Driver", "unavailable"));
    }

    let mut storage: Vec<Row> = specs
        .drives
        .iter()
        .map(|drive| {
            let brand = if drive.brand.is_empty() { String::new() } else { format!("{} · ", drive.brand) };
            let mut detail = format!("{}{} · {} · {} · SMART {}", brand, value(&drive.model), value(&drive.protocol), value(&drive.link), value(&drive.smart));
            add(&mut detail, !drive.nand_type.is_empty(), || format!(" · NAND {}", drive.nand_type));
            add(&mut detail, !drive.controller.is_empty(), || format!(" · controller {}", drive.controller));
            add(&mut detail, !drive.dram_cache.is_empty(), || format!(" · cache {}", drive.dram_cache));
            maybe_into(&mut detail, drive.trim, |trim| if trim { " · TRIM on" } else { " · TRIM off" }.into());
            add(&mut detail, !drive.firmware.is_empty(), || format!(" · firmware {}", drive.firmware));
            if let Some(h) = &drive.health {
                maybe_into(&mut detail, h.health_percent(), |hp| format!(" · health {hp}%"));
                maybe_into(&mut detail, h.data_written_bytes, |w| format!(" · written {:.1} TB", w as f64 / 1e12));
                maybe_into(&mut detail, h.power_on_hours, |hrs| format!(" · {hrs} power-on hours"));
            }
            add(&mut detail, !redact && !drive.serial.is_empty(), || format!(" · serial {}", drive.serial));
            row("Drive", detail)
        })
        .collect();
    for volume in &specs.volumes {
        let mount = if redact { "redacted".to_string() } else { value(&volume.mount) };
        storage.push(row("Volume", format!("{mount} · {} · {} · SMART {}", value(&volume.media), value(&volume.protocol), value(&volume.smart))));
    }
    for disk in &snapshot.disks {
        storage.push(row(
            "Live volume",
            format!("{} used / {} total bytes · read {} · written {}", disk.total.saturating_sub(disk.available), disk.total, disk.read, disk.written),
        ));
    }

    let mut sensors: Vec<Row> = snapshot
        .temperatures
        .iter()
        .map(|t| {
            let v = |n| fixed(n, 1);
            row(
                format!("{} ({} · {})", redact_sensor_label(&t.label, redact), t.source, redact_sensor_key(&t.key, redact)),
                format!("now {} · min {} · max {} · avg {} °C", v(t.celsius), v(t.min), v(t.max), v(t.average)),
            )
        })
        .collect();
    sensors.extend(snapshot.fans.iter().map(|f| {
        let v = |n| fixed(n, 0);
        row(
            format!("{} ({})", redact_sensor_label(&f.label, redact), redact_sensor_key(&f.key, redact)),
            format!("now {} · min {} · max {} RPM", v(f.rpm), v(f.min), v(f.max)),
        )
    }));
    sensors.extend(snapshot.metrics.iter().map(|m| {
        let fmt_val = |v: Option<f32>| -> String {
            match v {
                Some(n) if m.unit == "V" => format!("{n:.3}"),
                Some(n) if m.unit == "W" => format!("{n:.2}"),
                Some(n) if m.unit == "flag" => if n >= 0.5 { "1 (Active)" } else { "0 (Clear)" }.into(),
                Some(n) => format!("{n:.0}"),
                None => "unavailable".into(),
            }
        };
        let suffix = if m.unit == "flag" || m.unit.is_empty() { String::new() } else { format!(" {}", m.unit) };
        row(
            format!("[{}] {} ({} · {})", m.domain.label(), redact_sensor_label(&m.label, redact), m.source, redact_sensor_key(&m.key, redact)),
            format!("now {} · min {} · max {}{}", fmt_val(m.value), fmt_val(m.min), fmt_val(m.max), suffix),
        )
    }));

    let mut connectivity = Vec::new();
    if !redact {
        if let Some(wifi) = &specs.wifi_interface {
            connectivity.push(row("Wi-Fi interface", wifi.clone()));
        }
        if let Some(bluetooth) = &specs.bluetooth {
            let state = available(bluetooth.state);
            connectivity.push(row("Bluetooth", format!("state {} · {} · {}", state, value(&bluetooth.transport), value(&bluetooth.chipset))));
            if let Some(devices) = &bluetooth.connected_devices {
                connectivity.push(row("Connected devices", devices.join(", ")));
            }
        }
    }
    for network in &snapshot.networks {
        let name = if redact { "redacted".to_string() } else { network.name.clone() };
        connectivity.push(row("Interface", format!("{name} · received {} · sent {} bytes", network.received, network.transmitted)));
    }

    let limitations = specs.unavailable.iter().map(|item| row("Limit", item.clone())).collect();

    vec![
        ("System", system),
        ("Processor", processor),
        ("Memory", memory),
        ("Graphics", graphics),
        ("Displays", displays),
        ("Drivers", drivers),
        ("Storage", storage),
        ("Sensors", sensors),
        ("Connectivity", connectivity),
        ("Disclosure and limits", limitations),
    ]
}

pub fn render(specs: &SystemSpecs, snapshot: &Snapshot, format: Format, redact: bool) -> Vec<u8> {
    let sections = text_rows(specs, snapshot, redact);
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs().to_string()).unwrap_or_else(|_| "unknown".into());
    match format {
        Format::Text => {
            let mut out = format!("Monitor Hub system report · v{} · Unix {stamp}\n\n", env!("CARGO_PKG_VERSION"));
            for (heading, rows) in &sections {
                out.push_str(&format!("[{heading}]\n"));
                for item in rows {
                    out.push_str(&format!("  {}: {}\n", item.label, item.value));
                }
                out.push('\n');
            }
            out.into_bytes()
        }
        Format::Json => {
            let mut map = serde_json::Map::new();
            map.insert("schema_version".into(), serde_json::json!(1));
            map.insert("app_version".into(), serde_json::json!(env!("CARGO_PKG_VERSION")));
            map.insert("unix_time".into(), serde_json::json!(stamp));
            for (heading, rows) in &sections {
                let mut values = serde_json::Map::new();
                let mut counts: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
                for item in rows {
                    let count = counts.entry(item.label.as_str()).or_insert(0);
                    *count += 1;
                    let mut key = if *count == 1 { item.label.clone() } else { format!("{} ({})", item.label, *count) };
                    let mut suffix = *count;
                    while values.contains_key(&key) {
                        suffix += 1;
                        key = format!("{} ({})", item.label, suffix);
                    }
                    values.insert(key, serde_json::json!(item.value));
                }
                map.insert(heading.to_string(), serde_json::json!(values));
            }
            serde_json::to_vec_pretty(&serde_json::Value::Object(map)).unwrap_or_else(|_| b"{\"error\":\"serialisation failed\"}".to_vec())
        }
    }
}

pub fn export(path: &Path, specs: &SystemSpecs, snapshot: &Snapshot, format: Format, redact: bool) -> Result<(), String> {
    let data = render(specs, snapshot, format, redact);
    let mut file = OpenOptions::new().write(true).create_new(true).open(path).map_err(|e| format!("Cannot create system report: {e}"))?;
    file.write_all(&data).map_err(|e| format!("System report write failed; a partial file may remain: {e}"))
}

/// An empty GUI destination uses the app's reports folder, not the process cwd.
/// Explicit paths keep their existing behavior and never overwrite files.
pub fn export_from_gui(
    input: &str,
    config_dir: Option<&Path>,
    specs: &SystemSpecs,
    snapshot: &Snapshot,
    format: Format,
    redact: bool,
) -> Result<PathBuf, String> {
    let path = if input.trim().is_empty() {
        let base = config_dir.filter(|p| p.is_absolute()).ok_or("No default report folder is available. Enter an absolute output path.")?;
        let reports = base.join("reports");
        std::fs::create_dir_all(&reports).map_err(|e| format!("Cannot create the report folder: {e}"))?;
        reports.join(match format {
            Format::Text => "monitor-hub-system.txt",
            Format::Json => "monitor-hub-system.json",
        })
    } else {
        PathBuf::from(input)
    };
    export(&path, specs, snapshot, format, redact)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_exports_specs_and_never_overwrites() {
        let dir =
            std::env::temp_dir().join(format!("hub-system-report-{}-{}", std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir(&dir).unwrap();
        let mut specs = SystemSpecs::default();
        specs.cpu.name = "Test CPU".into();
        specs.cpu.socket = "LGA1700".into();
        let path = dir.join("system.json");
        export(&path, &specs, &Snapshot::default(), Format::Json, false).unwrap();
        let json: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(json["Processor"]["Name"], "Test CPU");
        assert_eq!(json["Processor"]["Socket"], "LGA1700");
        assert!(export(&path, &specs, &Snapshot::default(), Format::Text, false).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn gui_system_report_defaults_are_absolute_and_preserve_existing_files() {
        let dir = std::env::temp_dir().join(format!(
            "hub-gui-system-report-{}-{}",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()
        ));
        let config = dir.join("isolated-config");
        let specs = SystemSpecs::default();
        let snapshot = Snapshot::default();
        for (format, name) in [(Format::Text, "monitor-hub-system.txt"), (Format::Json, "monitor-hub-system.json")] {
            let path = export_from_gui("", Some(&config), &specs, &snapshot, format, true).unwrap();
            assert_eq!(path, config.join("reports").join(name));
            let before = std::fs::read(&path).unwrap();
            assert!(!before.is_empty());
            assert!(export_from_gui("", Some(&config), &specs, &snapshot, format, true).is_err());
            assert_eq!(std::fs::read(&path).unwrap(), before);
        }
        assert!(export_from_gui("", None, &specs, &snapshot, Format::Text, true).is_err());
        assert!(export_from_gui("", Some(Path::new("relative")), &specs, &snapshot, Format::Text, true).is_err());
        let explicit = dir.join("chosen.txt");
        assert_eq!(export_from_gui(explicit.to_str().unwrap(), None, &specs, &snapshot, Format::Text, true).unwrap(), explicit);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn redaction_removes_identifiers() {
        let mut specs = SystemSpecs::default();
        specs.volumes.push(crate::specs::VolumeHealth { mount: "C:\\Users\\loktoto".into(), smart: "Healthy".into(), ..Default::default() });
        specs.memory.modules.push(crate::specs::MemoryModule { serial: "ABCD-1234".into(), ..Default::default() });
        let text = String::from_utf8(render(&specs, &Snapshot::default(), Format::Text, true)).unwrap();
        assert!(!text.contains("ABCD-1234"));
        assert!(!text.contains("C:\\Users"));
        let plain = String::from_utf8(render(&specs, &Snapshot::default(), Format::Text, false)).unwrap();
        assert!(plain.contains("ABCD-1234"));
        assert!(plain.contains("C:\\Users"));
    }

    #[test]
    fn json_keeps_every_row_even_when_labels_repeat() {
        use crate::sensors::HardwareDomain;
        use crate::telemetry::{Disk, MetricReading, Network};

        let mut specs = SystemSpecs::default();
        specs.cpu.name = "Test CPU".into();
        for i in 0..3 {
            specs.volumes.push(crate::specs::VolumeHealth { mount: format!("/Volumes/Disk{i}"), smart: "Healthy".into(), ..Default::default() });
            specs.drives.push(crate::specs::DriveSpec { model: format!("Model-{i}"), ..Default::default() });
            specs.monitors.push(crate::specs::MonitorSpec { model: format!("Display-{i}"), ..Default::default() });
        }
        specs.memory.modules.push(crate::specs::MemoryModule { part_number: "PART-A".into(), ..Default::default() });
        specs.memory.modules.push(crate::specs::MemoryModule { part_number: "PART-B".into(), ..Default::default() });

        let snapshot = Snapshot {
            networks: (0..4).map(|i| Network { name: format!("en{i}"), received: 1000 + i, transmitted: 2000 + i }).collect(),
            disks: (0..3)
                .map(|i| Disk { mount: format!("/Volumes/Disk{i}"), total: 1000, available: 500, read: 10 + i, written: 20 + i, ..Default::default() })
                .collect(),
            metrics: vec![MetricReading {
                key: "storage:space:00:/Volumes/Disk0".into(),
                label: "Space (/Volumes/Disk0)".into(),
                source: "OS",
                domain: HardwareDomain::Storage,
                device: "Disk".into(),
                value: Some(50.0),
                min: None,
                max: None,
                unit: "%",
            }],
            ..Default::default()
        };

        let bytes = render(&specs, &snapshot, Format::Json, false);
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();

        assert_eq!(json["Processor"]["Name"], "Test CPU");
        assert_eq!(json["Connectivity"].as_object().unwrap().len(), 4);
        let iface_vals: Vec<&str> = json["Connectivity"].as_object().unwrap().values().filter_map(|v| v.as_str()).filter(|s| s.starts_with("en")).collect();
        assert_eq!(iface_vals.len(), 4, "every network interface row must survive JSON serialization");

        assert!(json["Storage"]["Volume"].as_str().unwrap().contains("/Volumes/Disk"));
        let vol_count = json["Storage"].as_object().unwrap().keys().filter(|k| k.starts_with("Volume")).count();
        assert_eq!(vol_count, 3);
        let live_count = json["Storage"].as_object().unwrap().keys().filter(|k| k.starts_with("Live volume")).count();
        assert_eq!(live_count, 3);
        let module_count = json["Memory"].as_object().unwrap().keys().filter(|k| k.starts_with("Module")).count();
        assert_eq!(module_count, 2);
        let display_count = json["Displays"].as_object().unwrap().keys().filter(|k| k.starts_with("Display")).count();
        assert_eq!(display_count, 3);
    }

    #[test]
    fn redaction_hides_mount_paths_in_sensor_labels_and_keys_for_text_and_json() {
        use crate::sensors::HardwareDomain;
        use crate::telemetry::MetricReading;

        let mut specs = SystemSpecs::default();
        specs.volumes.push(crate::specs::VolumeHealth { mount: "/Users/alice/SecretMount".into(), smart: "Healthy".into(), ..Default::default() });
        let mut snapshot = Snapshot::default();
        for (i, mount) in ["/Users/alice/SecretMount", "C:\\Users\\alice\\SecretMount"].iter().enumerate() {
            snapshot.metrics.push(MetricReading {
                key: format!("storage:space:{i:02}:{mount}"),
                label: format!("Space ({mount})"),
                source: "OS",
                domain: HardwareDomain::Storage,
                device: "External".into(),
                value: Some(42.0),
                min: Some(40.0),
                max: Some(45.0),
                unit: "%",
            });
        }

        for format in [Format::Text, Format::Json] {
            let searchable = |bytes: &[u8]| match format {
                Format::Text => String::from_utf8(bytes.to_vec()).unwrap(),
                Format::Json => serde_json::from_slice::<serde_json::Value>(bytes).unwrap().to_string().replace("\\\\", "\\"),
            };
            let redacted = searchable(&render(&specs, &snapshot, format, true));
            assert!(!redacted.contains("alice"), "redacted {format:?} report leaked user path: {redacted}");
            assert!(!redacted.contains("SecretMount"), "redacted {format:?} report leaked mount point: {redacted}");
            assert!(redacted.contains("Space (redacted)"));
            assert!(redacted.contains("storage:space:00:redacted"));
            assert!(redacted.contains("storage:space:01:redacted"));

            let plain = searchable(&render(&specs, &snapshot, format, false));
            assert!(plain.contains("/Users/alice/SecretMount"), "unredacted {format:?} report should keep mount paths");
            assert!(plain.contains("C:\\Users\\alice\\SecretMount"));
        }
    }
}
