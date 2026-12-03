//! Modular UI layer for Hardware Hub.
//!
//! Organized by functional purpose:
//! - `theme`: Design tokens, semantic palette, formatters, dark titlebar
//! - `widgets`: Liquid-fill CPU tiles, multi-DIMM visualizer, sensor range bars,
//!   circular gauges, virtualized tables, and accessible status chips
//! - `shell`: Compact/Expanded window modes, responsive navigation, Ctrl+K palette,
//!   top toolbar, status bar, and Floating Monitor HUD
//! - `monitor`: Live hardware-domain sensor tree + trend inspector & Thermals view
//! - `hardware`: Deep per-component inspection views (CPU, GPU, Memory, Storage, Board, Network)
//! - `stress_lab`: Supervised Stress Lab (5m–24h / Continuous / Pass-count) cockpit
//! - `diagnostics`: Processes, Frame-time CSV Analysis, Reports & Run Comparison

pub mod diagnostics;
pub mod hardware;
pub mod monitor;
pub mod shell;
pub mod stress_lab;
pub mod theme;
pub mod widgets;

use hardware_hub::stress::Kind;

/// Shared destinations for the sidebar and compact workspace tabs.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Workspace {
    Monitor,
    Hardware,
    Stress,
    Diagnostics,
}

impl Workspace {
    pub const ALL: [Self; 4] = [
        Self::Monitor,
        Self::Hardware,
        Self::Stress,
        Self::Diagnostics,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Monitor => "Monitoring",
            Self::Hardware => "Hardware",
            Self::Stress => "Stress Lab",
            Self::Diagnostics => "Diagnostics",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Monitor => "Monitor",
            Self::Hardware => "Hardware",
            Self::Stress => "Stress",
            Self::Diagnostics => "Tools",
        }
    }

    pub fn default_page(self) -> Page {
        match self {
            Self::Monitor => Page::Overview,
            Self::Hardware => Page::Cpu,
            Self::Stress => Page::Tests,
            Self::Diagnostics => Page::Processes,
        }
    }

    pub fn pages(self) -> &'static [Page] {
        match self {
            Self::Monitor => &[Page::Overview, Page::Thermal],
            Self::Hardware => &[
                Page::Details,
                Page::Cpu,
                Page::Gpu,
                Page::Memory,
                Page::Storage,
                Page::Motherboard,
                Page::Network,
                Page::Bluetooth,
                Page::Drivers,
            ],
            Self::Stress => &[Page::Tests],
            Self::Diagnostics => &[Page::Processes, Page::Frames, Page::Reports],
        }
    }
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Page {
    Overview,
    Cpu,
    Gpu,
    Memory,
    Storage,
    Thermal,
    Motherboard,
    Drivers,
    Network,
    Bluetooth,
    Details,
    Processes,
    Frames,
    Tests,
    Reports,
}

impl Page {
    pub const ALL: [Self; 15] = [
        Self::Overview,
        Self::Thermal,
        Self::Details,
        Self::Cpu,
        Self::Gpu,
        Self::Memory,
        Self::Storage,
        Self::Motherboard,
        Self::Network,
        Self::Bluetooth,
        Self::Drivers,
        Self::Tests,
        Self::Processes,
        Self::Frames,
        Self::Reports,
    ];

    pub fn workspace(self) -> Workspace {
        match self {
            Self::Overview | Self::Thermal => Workspace::Monitor,
            Self::Details
            | Self::Cpu
            | Self::Gpu
            | Self::Memory
            | Self::Storage
            | Self::Motherboard
            | Self::Drivers
            | Self::Network
            | Self::Bluetooth => Workspace::Hardware,
            Self::Tests => Workspace::Stress,
            Self::Processes | Self::Frames | Self::Reports => Workspace::Diagnostics,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Cpu => "CPU",
            Self::Gpu => "GPU",
            Self::Memory => "Memory",
            Self::Storage => "Storage",
            Self::Thermal => "Thermals / fans",
            Self::Motherboard => "Parts & board",
            Self::Drivers => "Drivers",
            Self::Network => "Network / Wi-Fi",
            Self::Bluetooth => "Bluetooth",
            Self::Details => "Details",
            Self::Processes => "Processes",
            Self::Frames => "Frame analysis",
            Self::Tests => "Stress tests",
            Self::Reports => "Reports",
        }
    }

    pub fn nav_label(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Thermal => "Thermals & Alerts",
            Self::Details => "System Summary",
            Self::Cpu => "Processor (CPU)",
            Self::Gpu => "Graphics (GPU)",
            Self::Memory => "Memory (DIMMs)",
            Self::Storage => "Storage (SMART)",
            Self::Motherboard => "Board & Displays",
            Self::Drivers => "OS Drivers",
            Self::Network => "Network & Wi-Fi",
            Self::Bluetooth => "Bluetooth",
            Self::Processes => "Processes",
            Self::Frames => "Frame Analysis",
            Self::Tests => "Stability checks",
            Self::Reports => "Reports & Compare",
        }
    }

    pub fn pill_label(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Thermal => "Thermals",
            Self::Details => "Summary",
            Self::Cpu => "CPU",
            Self::Gpu => "GPU",
            Self::Memory => "RAM",
            Self::Storage => "Storage",
            Self::Motherboard => "Board",
            Self::Drivers => "Drivers",
            Self::Network => "Network",
            Self::Bluetooth => "BT",
            Self::Processes => "Processes",
            Self::Frames => "Frames",
            Self::Tests => "Stress",
            Self::Reports => "Reports",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Overview => "System overview",
            Self::Tests => "Stress Lab",
            _ => self.label(),
        }
    }

    pub fn shortcut(self) -> &'static str {
        match self {
            Self::Overview => "1",
            Self::Cpu => "2",
            Self::Gpu => "3",
            Self::Memory => "4",
            Self::Storage => "5",
            Self::Thermal => "6",
            Self::Details => "7",
            Self::Processes => "8",
            Self::Reports => "9",
            Self::Motherboard => "Shift+1",
            Self::Drivers => "Shift+2",
            Self::Network => "Shift+3",
            Self::Bluetooth => "Shift+4",
            Self::Frames => "Shift+5",
            Self::Tests => "Shift+6",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Self::Overview => {
                "Select a reading to inspect its hardware or explore a sensor over time."
            }
            Self::Cpu => "Inspect processor clocks, core activity and stability.",
            Self::Gpu => "Inspect graphics adapters, driver details and compute capabilities.",
            Self::Memory => "Inspect installed memory, usage and pattern checks.",
            Self::Storage => "Inspect drive health, volume capacity and read/write performance.",
            Self::Thermal => {
                "Thermal sensors, multi-series history graph, CSV export and advisory alerts."
            }
            Self::Motherboard => {
                "Mainboard, chipset, BIOS/UEFI firmware, EDID displays, audio and board sensors."
            }
            Self::Drivers => "Inspect installed drivers by device class and provider.",
            Self::Network => {
                "Physical network adapters, live RX/TX throughput and optional TCP reachability check."
            }
            Self::Bluetooth => {
                "Read-only Bluetooth controller state and connected device inventory."
            }
            Self::Details => {
                "Complete specification sheet collected from local read-only OS sources."
            }
            Self::Processes => "Find the processes using the most CPU or memory.",
            Self::Frames => "Offline frame-time CSV analyzer (Avg FPS, 1% Low, P99).",
            Self::Tests => "Choose a workload and a stopping condition, then start your check.",
            Self::Reports => {
                "Export system inventory, run summaries, and compare session checks side by side."
            }
        }
    }

    pub fn from_label(label: &str) -> Option<Page> {
        let key = label.trim().to_ascii_lowercase();
        Some(match key.as_str() {
            "overview" | "home" | "monitor" | "all sensors" => Page::Overview,
            "cpu" | "processor" | "processor (cpu)" => Page::Cpu,
            "gpu" | "graphics" | "graphics (gpu)" => Page::Gpu,
            "memory" | "ram" | "memory (dimms)" => Page::Memory,
            "storage" | "disk" | "volumes" | "storage (smart)" => Page::Storage,
            "thermal" | "thermals" | "thermals / fans" | "fans" | "thermals & alerts" => {
                Page::Thermal
            }
            "motherboard" | "board" | "parts" | "parts & board" | "board & displays" => {
                Page::Motherboard
            }
            "drivers" | "os drivers" => Page::Drivers,
            "network" | "network / wi-fi" | "wifi" | "wi-fi" | "network & wi-fi" => Page::Network,
            "bluetooth" => Page::Bluetooth,
            "details" | "system summary" => Page::Details,
            "processes" => Page::Processes,
            "frames" | "frame analysis" => Page::Frames,
            "tests" | "stress tests" | "stress" | "stress lab" | "stress cockpit"
            | "stability checks" => Page::Tests,
            "reports" | "reports & compare" => Page::Reports,
            _ => return None,
        })
    }

    pub fn keywords(self) -> &'static str {
        match self {
            Self::Overview => "live sensors dashboard home overview monitor tree",
            Self::Cpu => "processor cores threads cache avx codename lithography clock frequency",
            Self::Gpu => "graphics video vram hotspot dx12 metal vulkan nvml nvapi pcie",
            Self::Memory => "ram dimm slots ddr4 ddr5 ecc channel rank model unified memory",
            Self::Storage => "ssd nvme hdd smart disk volume brand nand tlc slc qlc trim",
            Self::Thermal => "temperature hotspot fans acpi smc hwmon alert csv",
            Self::Motherboard => "bios uefi board chipset edid monitor display chassis audio",
            Self::Drivers => "driver store signed version provider",
            Self::Network => "wifi ethernet tcp ping latency bandwidth mac adapter",
            Self::Bluetooth => "bt wireless controller devices",
            Self::Details => "specs summary system inventory hardware",
            Self::Processes => "running pid cpu memory usage processes",
            Self::Frames => "fps frametime p99 1% low csv capture",
            Self::Tests => "stress stability burnin alu fma shader memory verify",
            Self::Reports => "export json text summary compare runs",
        }
    }
}

pub const STRESS_KINDS: [(Kind, &str, &str); 5] = [
    (
        Kind::Cpu,
        "CPU Compute",
        "Multi-thread ALU / FMA / Blend verify",
    ),
    (Kind::Gpu, "GPU Check", "Compute shader verification"),
    (Kind::Memory, "Memory", "Structured RAM byte-pattern verify"),
    (Kind::Disk, "File I/O", "Owned scratch file readback"),
    (Kind::Combined, "Combined", "Combined CPU + RAM load"),
];

pub fn kind_label(kind: Kind) -> &'static str {
    match kind {
        Kind::Cpu => "CPU compute",
        Kind::Gpu => "GPU check",
        Kind::Memory => "Memory patterns",
        Kind::Disk => "File I/O",
        Kind::Combined => "Combined CPU + memory",
    }
}
