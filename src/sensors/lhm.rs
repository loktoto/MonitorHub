//! Read-only integration with a local loopback HTTP JSON sensor feed (`127.0.0.1:<port>/data.json`).
//!
//! Uses neutral provenance labels (`Local Feed`) and strictly classifies every
//! reading into its owning [`HardwareDomain`].

use super::{classify_domain, is_hotspot_label, Sensor, Unit};
use serde::Deserialize;
use std::collections::BTreeMap;

pub(super) const SOURCE: &str = "Local Feed";
const MAX_FEED_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct Node {
    text: String,
    sensor_id: String,
    #[serde(rename = "Type")]
    sensor_type: String,
    raw_value: serde_json::Value,
    value: String,
    children: Vec<Node>,
}

fn decode(bytes: &[u8]) -> Option<Vec<Sensor>> {
    if bytes.len() as u64 > MAX_FEED_BYTES {
        return None;
    }
    let root: Node = serde_json::from_slice(bytes).ok()?;
    if root.children.is_empty() {
        return None;
    }
    let mut rows = BTreeMap::new();
    let mut pending: Vec<(String, Node)> = root
        .children
        .into_iter()
        .map(|n| (String::new(), n))
        .collect();
    while let Some((parent_device, node)) = pending.pop() {
        let next_device = if !node.children.is_empty()
            && !matches!(
                node.text.as_str(),
                "Temperatures"
                    | "Fans"
                    | "Voltages"
                    | "Powers"
                    | "Clocks"
                    | "Load"
                    | "Controls"
                    | "Data"
                    | "Levels"
                    | "Factors"
                    | "Throughput"
            )
            && !node.text.is_empty()
        {
            node.text.clone()
        } else {
            parent_device.clone()
        };
        for child in node.children {
            pending.push((next_device.clone(), child));
        }

        let id = node.sensor_id.trim();
        if !id.starts_with('/') || id.len() > 256 || id.chars().any(char::is_control) {
            continue;
        }
        let Some((path, index)) = id.rsplit_once('/') else {
            continue;
        };
        if index.parse::<u32>().is_err() {
            continue;
        }
        let unit = if path.ends_with("/temperature")
            && (node.sensor_type.is_empty() || node.sensor_type == "Temperature")
        {
            Unit::Celsius
        } else if path.ends_with("/fan")
            && (node.sensor_type.is_empty() || node.sensor_type == "Fan")
        {
            Unit::Rpm
        } else if path.ends_with("/voltage")
            && (node.sensor_type.is_empty() || node.sensor_type == "Voltage")
        {
            Unit::Volts
        } else if path.ends_with("/power")
            && (node.sensor_type.is_empty() || node.sensor_type == "Power")
        {
            Unit::Watts
        } else if path.ends_with("/clock")
            && (node.sensor_type.is_empty() || node.sensor_type == "Clock")
        {
            Unit::Mhz
        } else if (path.ends_with("/load") || path.ends_with("/control"))
            && (node.sensor_type.is_empty()
                || node.sensor_type == "Load"
                || node.sensor_type == "Control")
        {
            Unit::Percent
        } else {
            continue;
        };
        if node.text.to_ascii_lowercase().contains("distance to tjmax") {
            continue;
        }
        let label: String = node
            .text
            .trim()
            .chars()
            .filter(|ch| !ch.is_control())
            .take(120)
            .collect();
        if label.is_empty() {
            continue;
        }
        let value = node
            .raw_value
            .as_f64()
            .map(|v| v as f32)
            .or_else(|| {
                node.raw_value
                    .as_str()
                    .and_then(|value| parse_unit(value, unit, true))
            })
            .or_else(|| parse_unit(&node.value, unit, false))
            .filter(|v| {
                v.is_finite()
                    && match unit {
                        Unit::Celsius => (-20.0..=150.0).contains(v),
                        Unit::Rpm => (0.0..=20_000.0).contains(v),
                        Unit::Volts => (0.0..=25.0).contains(v),
                        Unit::Watts => (0.0..=2_000.0).contains(v),
                        Unit::Mhz => (0.0..=12_000.0).contains(v),
                        Unit::Percent => (0.0..=100.0).contains(v),
                        Unit::Flag => (0.0..=1.0).contains(v),
                    }
            });
        let key = format!("feed:{id}");
        let domain = classify_domain(&parent_device, &label, id);
        let sensor = Sensor {
            key: key.clone(),
            cpu_core: unit == Unit::Celsius && is_cpu_core_channel(id, &label),
            hot_spot: unit == Unit::Celsius && is_hotspot_label(&label),
            label,
            source: SOURCE,
            domain,
            device: if parent_device.is_empty() {
                domain.label().to_owned()
            } else {
                parent_device
            },
            value,
            unit,
        };
        rows.entry(key)
            .and_modify(|slot| *slot = None)
            .or_insert(Some(sensor));
    }
    let mut rows: Vec<_> = rows.into_values().flatten().collect();
    rows.sort_by(|a, b| channel_order(&a.key).cmp(&channel_order(&b.key)));
    Some(rows)
}

fn parse_unit(text: &str, unit: Unit, plain: bool) -> Option<f32> {
    match unit {
        Unit::Celsius => parse_celsius(text, plain),
        Unit::Rpm => parse_suffix(text, "RPM", plain),
        Unit::Volts => parse_suffix(text, "V", plain),
        Unit::Watts => parse_suffix(text, "W", plain),
        Unit::Mhz => parse_suffix(text, "MHz", plain),
        Unit::Percent => parse_suffix(text, "%", plain),
        Unit::Flag => parse_suffix(text, "", plain),
    }
}

fn parse_celsius(text: &str, plain: bool) -> Option<f32> {
    let text = text.trim();
    let number = |text: &str| text.trim().replace(',', ".").parse::<f32>().ok();
    if let Some(value) = text.strip_suffix("°C") {
        number(value)
    } else if let Some(value) = text.strip_suffix("°F") {
        number(value).map(|v| (v - 32.0) * 5.0 / 9.0)
    } else if plain {
        number(text)
    } else {
        None
    }
}

fn parse_suffix(text: &str, suffix: &str, plain: bool) -> Option<f32> {
    let text = text.trim();
    let number = |text: &str| text.trim().replace(',', ".").parse::<f32>().ok();
    if let Some(value) = text.strip_suffix(suffix) {
        number(value)
    } else if plain {
        number(text)
    } else {
        None
    }
}

fn channel_order(key: &str) -> (&str, u32) {
    key.rsplit_once('/').map_or((key, 0), |(device, channel)| {
        (device, channel.parse().unwrap_or(u32::MAX))
    })
}

pub(crate) fn is_cpu_core_channel(id: &str, label: &str) -> bool {
    let cpu = id.starts_with("/intelcpu/") || id.starts_with("/amdcpu/");
    if !cpu {
        return false;
    }
    let lower = label.to_ascii_lowercase();
    if lower.contains("tctl") || lower.contains("tdie") || lower.contains("ccd") {
        return true;
    }
    let label = label.strip_prefix("CPU ").unwrap_or(label);
    label == "Core"
        || ["Core #", "P-Core #", "E-Core #", "Core "]
            .iter()
            .any(|prefix| {
                label
                    .strip_prefix(prefix)
                    .is_some_and(|tail| tail.parse::<u32>().is_ok())
            })
}

#[cfg(target_os = "windows")]
pub(crate) struct Feed {
    last_port: u16,
    retry_at: std::time::Instant,
}

#[cfg(target_os = "windows")]
impl Feed {
    pub(crate) fn new() -> Self {
        Self {
            last_port: 0,
            retry_at: std::time::Instant::now(),
        }
    }

    pub(crate) fn sample(&mut self, port: u16) -> (super::ExternalThermals, Vec<Sensor>) {
        use super::ExternalThermals;
        use std::time::{Duration, Instant};
        let changed = self.last_port != port;
        self.last_port = port;
        if port == 0 {
            return (ExternalThermals::Disabled, Vec::new());
        }
        if changed || Instant::now() >= self.retry_at {
            if let Some(rows) = self.read(port) {
                self.retry_at = Instant::now();
                return (ExternalThermals::Connected, rows);
            }
            self.retry_at = Instant::now() + Duration::from_secs(3);
        }
        (ExternalThermals::Unavailable, Vec::new())
    }

    fn read(&self, port: u16) -> Option<Vec<Sensor>> {
        use std::io::{Read, Write};
        use std::net::{Ipv4Addr, SocketAddr, TcpStream};
        use std::time::Duration;

        let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let timeout = Duration::from_millis(350);
        let mut stream = TcpStream::connect_timeout(&addr, timeout).ok()?;
        let _ = stream.set_read_timeout(Some(timeout));
        let _ = stream.set_write_timeout(Some(timeout));
        let req = format!(
            "GET /data.json HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\nAccept: application/json\r\n\r\n"
        );
        stream.write_all(req.as_bytes()).ok()?;

        let mut raw = Vec::new();
        let mut chunk = [0u8; 8192];
        let limit = MAX_FEED_BYTES as usize + 16_384;
        loop {
            match stream.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    if raw.len().saturating_add(n) > limit {
                        return None;
                    }
                    raw.extend_from_slice(&chunk[..n]);
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => return None,
            }
        }
        let body = extract_http_200_body(&raw)?;
        decode(&body)
    }
}

#[cfg(any(target_os = "windows", test))]
fn extract_http_200_body(raw: &[u8]) -> Option<Vec<u8>> {
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n")?;
    let header_text = std::str::from_utf8(&raw[..split]).ok()?;
    let status_line = header_text.lines().next()?;
    let code = status_line.split_whitespace().nth(1)?;
    if code != "200" {
        return None;
    }
    let body = &raw[split + 4..];
    let is_chunked = header_text.lines().any(|line| {
        let lower = line.to_ascii_lowercase();
        lower.starts_with("transfer-encoding:") && lower.contains("chunked")
    });
    if !is_chunked {
        return (body.len() as u64 <= MAX_FEED_BYTES).then(|| body.to_vec());
    }
    // Decode HTTP/1.1 chunked transfer encoding cleanly within MAX_FEED_BYTES.
    let mut out = Vec::new();
    let mut rest = body;
    loop {
        let crlf = rest.windows(2).position(|w| w == b"\r\n")?;
        let size_str = std::str::from_utf8(&rest[..crlf])
            .ok()?
            .split(';')
            .next()?
            .trim();
        let size = usize::from_str_radix(size_str, 16).ok()?;
        rest = &rest[crlf + 2..];
        if size == 0 {
            break;
        }
        if rest.len() < size + 2 || (out.len() + size) as u64 > MAX_FEED_BYTES {
            return None;
        }
        out.extend_from_slice(&rest[..size]);
        rest = &rest[size + 2..];
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::super::HardwareDomain;
    use super::*;

    const EXAMPLE: &str = r#"{"Text":"Hardware","Children":[{"Text":"Computer","Children":[
        {"Text":"CPU Core #1","Type":"Temperature","SensorId":"/intelcpu/0/temperature/2","RawValue":"53,25 °C"},
        {"Text":"Core #1","Type":"Temperature","SensorId":"/intelcpu/1/temperature/2","RawValue":59.0},
        {"Text":"Core #2 Distance to TjMax","Type":"Temperature","SensorId":"/intelcpu/0/temperature/3","RawValue":47.0},
        {"Text":"Core Average","Type":"Temperature","SensorId":"/intelcpu/0/temperature/1","RawValue":55.0},
        {"Text":"CPU Package","Type":"Temperature","SensorId":"/intelcpu/0/temperature/0","RawValue":750.0},
        {"Text":"E-Core #4","SensorId":"/intelcpu/0/temperature/5","Value":"50,5 °C"},
        {"Text":"Core #0","SensorId":"/amdcpu/0/temperature/9","RawValue":null,"Value":"-"},
        {"Text":"GPU Hot Spot","Type":"Temperature","SensorId":"/gpu-nvidia/0/temperature/1","RawValue":66.5},
        {"Text":"Board","Type":"Fan","SensorId":"/lpc/it8688e/fan/0","RawValue":900.0},
        {"Text":"CPU Package","Type":"Power","SensorId":"/amdcpu/0/power/0","RawValue":65.2}
    ]}]}"#;

    #[test]
    fn extracts_plain_and_chunked_http_200_bodies() {
        let plain = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}";
        let chunked = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\n{}\r\n0\r\n\r\n";
        assert_eq!(
            extract_http_200_body(plain).as_deref(),
            Some(b"{}".as_slice())
        );
        assert_eq!(
            extract_http_200_body(chunked).as_deref(),
            Some(b"{}".as_slice())
        );
    }

    #[test]
    fn ignores_non_successful_local_feed_response() {
        assert_eq!(
            extract_http_200_body(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n"),
            None
        );
    }

    #[test]
    fn decodes_distinct_cores_domains_and_preserves_unavailable_values() {
        let rows = decode(EXAMPLE.as_bytes()).unwrap();
        assert_eq!(rows.len(), 9);
        let core_values: Vec<_> = rows
            .iter()
            .filter(|row| row.cpu_core)
            .map(|row| row.value)
            .collect();
        assert_eq!(core_values, [None, Some(53.25), Some(50.5), Some(59.0)]);
        assert!(rows.iter().all(|row| row.source == "Local Feed"));
        assert!(rows.iter().all(|row| !row.key.contains("lhm")));
        let gpu = rows.iter().find(|r| r.hot_spot).unwrap();
        assert_eq!(gpu.domain, HardwareDomain::Gpu);
        assert_eq!(gpu.value, Some(66.5));
        let pwr = rows.iter().find(|r| r.unit == Unit::Watts).unwrap();
        assert_eq!(pwr.domain, HardwareDomain::Cpu);
        assert_eq!(pwr.value, Some(65.2));
        assert!(rows.iter().any(|row| row.unit == Unit::Rpm
            && row.value == Some(900.0)
            && row.domain == HardwareDomain::Motherboard));
    }

    #[test]
    fn rejects_ambiguous_identifiers_and_unrelated_json() {
        assert!(decode(b"{}").is_none());
        assert!(decode(b"{").is_none());
        let rows = decode(
            br#"{"Children":[
            {"Text":"Core #1","SensorId":"/intelcpu/0/temperature/2","RawValue":46},
            {"Text":"Core #2","SensorId":"/intelcpu/0/temperature/2","RawValue":56}
        ]}"#,
        )
        .unwrap();
        assert!(rows.is_empty());
    }

    #[test]
    fn parses_formatted_release_values() {
        assert_eq!(parse_celsius("42.5 °C", true), Some(42.5));
        assert_eq!(parse_celsius("104.0 °F", false), Some(40.0));
        assert_eq!(parse_celsius("42,5", true), Some(42.5));
        assert_eq!(parse_celsius("42,5", false), None);
        assert_eq!(parse_celsius("-", true), None);
        assert!(is_cpu_core_channel("/intelcpu/0/temperature/0", "CPU Core"));
        assert!(is_cpu_core_channel(
            "/amdcpu/0/temperature/2",
            "Core (Tctl/Tdie)"
        ));
        assert!(is_cpu_core_channel(
            "/amdcpu/0/temperature/3",
            "CCD1 (Tdie)"
        ));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn requests_the_local_feed_and_rejects_redirects() {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        use std::time::Duration;

        for redirect in [false, true] {
            let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
            let port = listener.local_addr().unwrap().port();
            let server = std::thread::spawn(move || {
                let (mut client, peer) = listener.accept().unwrap();
                assert!(peer.ip().is_loopback());
                client
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") && request.len() < 2048 {
                    let mut byte = [0];
                    client.read_exact(&mut byte).unwrap();
                    request.push(byte[0]);
                }
                assert!(request.starts_with(b"GET /data.json HTTP/1.1\r\n"));
                if redirect {
                    client.write_all(b"HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:1/\r\nContent-Length: 0\r\n\r\n").unwrap();
                } else {
                    write!(
                        client,
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
                        EXAMPLE.len()
                    )
                    .unwrap();
                    client.write_all(EXAMPLE.as_bytes()).unwrap();
                }
            });
            let (status, readings) = Feed::new().sample(port);
            server.join().unwrap();
            assert_eq!(
                status,
                if redirect {
                    super::super::ExternalThermals::Unavailable
                } else {
                    super::super::ExternalThermals::Connected
                }
            );
            assert_eq!(readings.len(), if redirect { 0 } else { 9 });
        }
    }
}
