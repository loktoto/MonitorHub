//! Modular UI layer for Monitor Hub.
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

use monitor_hub::{settings::Locale, stress::Kind};

/// Shared destinations for the sidebar and compact workspace tabs.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Workspace {
    Monitor,
    Hardware,
    Stress,
    Diagnostics,
}

impl Workspace {
    pub const ALL: [Self; 4] = [Self::Monitor, Self::Hardware, Self::Stress, Self::Diagnostics];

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

    pub fn localized_label(self, locale: Locale) -> &'static str {
        match self {
            Self::Monitor => locale.text(self.label(), "系統監控", "系统监控"),
            Self::Hardware => locale.text(self.label(), "硬件", "硬件"),
            Self::Stress => locale.text(self.label(), "壓力測試", "压力测试"),
            Self::Diagnostics => locale.text(self.label(), "診斷工具", "诊断工具"),
        }
    }

    pub fn localized_short_label(self, locale: Locale) -> &'static str {
        match self {
            Self::Monitor => locale.text(self.short_label(), "監控", "监控"),
            Self::Hardware => locale.text(self.short_label(), "硬件", "硬件"),
            Self::Stress => locale.text(self.short_label(), "壓測", "压测"),
            Self::Diagnostics => locale.text(self.short_label(), "工具", "工具"),
        }
    }

    pub fn pages(self) -> &'static [Page] {
        match self {
            Self::Monitor => &[Page::Overview, Page::Thermal],
            Self::Hardware => {
                &[Page::Details, Page::Cpu, Page::Gpu, Page::Memory, Page::Storage, Page::Motherboard, Page::Network, Page::Bluetooth, Page::Drivers]
            }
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

pub struct PageText {
    pub nav_label: &'static str,
    pub pill_label: &'static str,
    pub title: &'static str,
    pub subtitle: &'static str,
}

struct PageMeta {
    page: Page,
    label: &'static str,
    nav: &'static str,
    pill: &'static str,
    shortcut: &'static str,
    subtitle: &'static str,
    keywords: &'static str,
    hant_nav: &'static str,
    hans_nav: &'static str,
    hant_pill: &'static str,
    hans_pill: &'static str,
    hant_sub: &'static str,
    hans_sub: &'static str,
}

macro_rules! meta {
    ($page:ident => $label:expr, $nav:expr, $pill:expr, $key:expr, $sub:expr, $kw:expr, $hn:expr, $sn:expr, $hp:expr, $sp:expr, $hs:expr, $ss:expr) => {
        PageMeta {
            page: Page::$page,
            label: $label,
            nav: $nav,
            pill: $pill,
            shortcut: $key,
            subtitle: $sub,
            keywords: $kw,
            hant_nav: $hn,
            hans_nav: $sn,
            hant_pill: $hp,
            hans_pill: $sp,
            hant_sub: $hs,
            hans_sub: $ss,
        }
    };
}

const PAGE_META: [PageMeta; 15] = [
    meta!(Overview => "Overview", "Overview", "Overview", "1",
        "Select a reading to inspect its hardware or explore a sensor over time.", "live sensors dashboard home overview monitor tree",
        "系統總覽", "系统概览", "總覽", "概览",
        "選擇讀數以檢視硬件資料或感測器歷程。", "选择读数以查看硬件信息或传感器历史。"),
    meta!(Thermal => "Thermals / fans", "Thermals & Alerts", "Thermals", "6",
        "Thermal sensors, multi-series history graph, CSV export and advisory alerts.", "temperature hotspot fans acpi smc hwmon alert csv",
        "溫度與警報", "温度与警报", "溫度", "温度",
        "檢視溫度感測器與歷程圖、匯出 CSV 及設定警報。", "查看温度传感器及历史曲线、导出 CSV 和设置警报。"),
    meta!(Details => "Details", "System Summary", "Summary", "7",
        "Complete specification sheet collected from local read-only OS sources.", "specs summary system inventory hardware",
        "系統規格", "系统规格", "規格", "规格",
        "查看從本機作業系統收集的完整硬件規格。", "查看从本机操作系统收集的完整硬件规格。"),
    meta!(Cpu => "CPU", "Processor (CPU)", "CPU", "2",
        "Inspect processor clocks, core activity and stability.", "processor cores threads cache avx codename lithography clock frequency",
        "處理器（CPU）", "处理器（CPU）", "CPU", "CPU",
        "檢視處理器時脈、核心負載及穩定性。", "查看处理器频率、核心负载及稳定性。"),
    meta!(Gpu => "GPU", "Graphics (GPU)", "GPU", "3",
        "Inspect graphics adapters, driver details and compute capabilities.", "graphics video vram hotspot dx12 metal vulkan nvml nvapi pcie",
        "顯示卡（GPU）", "显卡（GPU）", "GPU", "GPU",
        "檢視顯示卡、驅動程式及運算功能。", "查看显卡、驱动程序及计算功能。"),
    meta!(Memory => "Memory", "Memory (DIMMs)", "RAM", "4",
        "Inspect installed memory, usage and pattern checks.", "ram dimm slots ddr4 ddr5 ecc channel rank model unified memory",
        "記憶體（DIMM）", "内存（DIMM）", "記憶體", "内存",
        "檢視已安裝記憶體、用量及測試。", "查看已安装的内存、用量及测试。"),
    meta!(Storage => "Storage", "Storage (SMART)", "Storage", "5",
        "Inspect drive health, volume capacity and read/write performance.", "ssd nvme hdd smart disk volume brand nand tlc slc qlc trim",
        "儲存裝置（SMART）", "存储设备（SMART）", "儲存", "存储",
        "檢查磁碟健康、容量及讀寫效能。", "检查磁盘健康、容量及读写性能。"),
    meta!(Motherboard => "Parts & board", "Board & Displays", "Board", "Shift+1",
        "Mainboard, chipset, BIOS/UEFI firmware, EDID displays, audio and board sensors.", "motherboard mainboard bios uefi board chipset edid monitor display chassis audio",
        "主機板與顯示器", "主板与显示器", "主機板", "主板",
        "檢視主機板、晶片組、BIOS/UEFI、顯示器、音訊及感測器。", "查看主板、芯片组、BIOS/UEFI、显示器、音频及传感器。"),
    meta!(Network => "Network / Wi-Fi", "Network & Wi-Fi", "Network", "Shift+3",
        "Physical network adapters, live RX/TX throughput and optional TCP reachability check.", "wifi ethernet tcp ping latency bandwidth mac adapter",
        "網絡與 Wi-Fi", "网络与 Wi-Fi", "網絡", "网络",
        "檢視網絡介面及即時流量，亦可測試 TCP 連線。", "查看网络接口及实时流量，也可测试 TCP 连接。"),
    meta!(Bluetooth => "Bluetooth", "Bluetooth", "BT", "Shift+4",
        "Read-only Bluetooth controller state and connected device inventory.", "bt wireless controller devices",
        "藍牙", "蓝牙", "藍牙", "蓝牙",
        "唯讀檢視藍牙控制器及已連接裝置。", "以只读方式查看蓝牙控制器及已连接设备。"),
    meta!(Drivers => "Drivers", "OS Drivers", "Drivers", "Shift+2",
        "Inspect installed drivers by device class and provider.", "driver store signed version provider",
        "系統驅動程式", "系统驱动程序", "驅動", "驱动",
        "按裝置類別及供應商檢視已安裝的驅動程式。", "按设备类别及供应商查看已安装的驱动程序。"),
    meta!(Tests => "Stress tests", "Stability checks", "Stress", "Shift+6",
        "Choose a workload and a stopping condition, then start your check.", "stress stability burnin alu fma shader memory verify",
        "壓力測試", "压力测试", "壓測", "压测",
        "選擇測試負載及停止條件，再啟動測試。", "选择测试负载及停止条件，再启动测试。"),
    meta!(Processes => "Processes", "Processes", "Processes", "8",
        "Find the processes using the most CPU or memory.", "running pid cpu memory usage processes",
        "程序", "进程", "程序", "进程",
        "找出使用最多處理器或記憶體資源的程序。", "找出占用 CPU 或内存资源最多的进程。"),
    meta!(Frames => "Frame analysis", "Frame Analysis", "Frames", "Shift+5",
        "Offline frame-time CSV analyzer (Avg FPS, 1% Low, P99).", "fps frametime p99 1% low csv capture",
        "影格分析", "帧时间分析", "影格", "帧时间",
        "離線分析影格時間 CSV（平均 FPS、1% Low、P99）。", "离线分析帧时间 CSV（平均 FPS、1% Low、P99）。"),
    meta!(Reports => "Reports", "Reports & Compare", "Reports", "9",
        "Export system inventory, run summaries, and compare session checks side by side.", "export json text summary compare runs",
        "報告與比較", "报告与比较", "報告", "报告",
        "匯出系統規格、測試摘要，或並排比較測試結果。", "导出系统规格、测试摘要，或并排比较测试结果。"),
];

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

    fn meta(self) -> &'static PageMeta {
        PAGE_META.iter().find(|meta| meta.page == self).expect("page metadata")
    }

    pub fn workspace(self) -> Workspace {
        match self {
            Self::Overview | Self::Thermal => Workspace::Monitor,
            Self::Details | Self::Cpu | Self::Gpu | Self::Memory | Self::Storage | Self::Motherboard | Self::Drivers | Self::Network | Self::Bluetooth => {
                Workspace::Hardware
            }
            Self::Tests => Workspace::Stress,
            Self::Processes | Self::Frames | Self::Reports => Workspace::Diagnostics,
        }
    }

    pub fn label(self) -> &'static str {
        self.meta().label
    }

    pub fn nav_label(self) -> &'static str {
        self.meta().nav
    }

    pub fn pill_label(self) -> &'static str {
        self.meta().pill
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Overview => "System overview",
            Self::Tests => "Stress Lab",
            _ => self.label(),
        }
    }

    pub fn shortcut(self) -> &'static str {
        self.meta().shortcut
    }

    pub fn subtitle(self) -> &'static str {
        self.meta().subtitle
    }

    pub fn localized(self, locale: Locale) -> PageText {
        let meta = self.meta();
        if locale == Locale::English {
            return PageText { nav_label: self.nav_label(), pill_label: self.pill_label(), title: self.title(), subtitle: self.subtitle() };
        }
        let nav_label = locale.text(meta.nav, meta.hant_nav, meta.hans_nav);
        let pill_label = locale.text(meta.pill, meta.hant_pill, meta.hans_pill);
        PageText { nav_label, pill_label, title: nav_label, subtitle: locale.text(meta.subtitle, meta.hant_sub, meta.hans_sub) }
    }

    pub fn from_label(label: &str) -> Option<Page> {
        let key = label.trim().to_ascii_lowercase();
        Some(match key.as_str() {
            "overview" | "home" | "monitor" | "all sensors" => Page::Overview,
            "cpu" | "processor" | "processor (cpu)" => Page::Cpu,
            "gpu" | "graphics" | "graphics (gpu)" => Page::Gpu,
            "memory" | "ram" | "memory (dimms)" => Page::Memory,
            "storage" | "disk" | "volumes" | "storage (smart)" => Page::Storage,
            "thermal" | "thermals" | "thermals / fans" | "fans" | "thermals & alerts" => Page::Thermal,
            "motherboard" | "board" | "parts" | "parts & board" | "board & displays" => Page::Motherboard,
            "drivers" | "os drivers" => Page::Drivers,
            "network" | "network / wi-fi" | "wifi" | "wi-fi" | "network & wi-fi" => Page::Network,
            "bluetooth" => Page::Bluetooth,
            "details" | "system summary" => Page::Details,
            "processes" => Page::Processes,
            "frames" | "frame analysis" => Page::Frames,
            "tests" | "stress tests" | "stress" | "stress lab" | "stress cockpit" | "stability checks" => Page::Tests,
            "reports" | "reports & compare" => Page::Reports,
            _ => return None,
        })
    }

    pub fn keywords(self) -> &'static str {
        self.meta().keywords
    }
}

pub const STRESS_KINDS: [(Kind, &str, &str, &str, &str); 8] = [
    (Kind::Cpu, "CPU Compute", "CPU 運算測試", "CPU 计算测试", "Multi-thread ALU / FMA / Blend verify"),
    (Kind::Gpu, "GPU Check", "GPU 測試", "GPU 测试", "Compute shader verification"),
    (Kind::Memory, "Memory", "記憶體測試", "内存测试", "Structured RAM byte-pattern verify"),
    (Kind::Disk, "File I/O", "檔案讀寫測試", "文件读写测试", "Owned scratch file readback"),
    (Kind::Combined, "Combined", "CPU 與記憶體組合測試", "CPU 与内存组合测试", "Combined CPU + RAM load"),
    (Kind::Vram, "VRAM", "VRAM 測試", "VRAM 测试", "GPU memory pattern readback verify"),
    (Kind::Power, "Power", "電源供應測試", "电源供应测试", "Maximum CPU + GPU power draw"),
    (Kind::Custom, "Combined+", "自訂組合測試", "自定义组合测试", "Any CPU/RAM/GPU/VRAM combination"),
];

pub fn kind_label(kind: Kind) -> &'static str {
    match kind {
        Kind::Cpu => "CPU compute",
        Kind::Gpu => "GPU check",
        Kind::Memory => "Memory patterns",
        Kind::Disk => "File I/O",
        Kind::Combined => "Combined CPU + memory",
        Kind::Vram => "VRAM memory",
        Kind::Power => "Power supply (CPU + GPU)",
        Kind::Custom => "Combined (custom)",
    }
}

pub fn localized_kind_label(kind: Kind, locale: Locale) -> &'static str {
    match kind {
        Kind::Cpu => locale.text("CPU compute", "CPU 運算驗證", "CPU 运算验证"),
        Kind::Gpu => locale.text("GPU check", "GPU 運算檢測", "GPU 运算检测"),
        Kind::Memory => locale.text("Memory patterns", "記憶體圖樣驗證", "内存图样验证"),
        Kind::Disk => locale.text("File I/O", "檔案讀寫驗證", "文件读写验证"),
        Kind::Combined => locale.text("Combined CPU + memory", "CPU + 記憶體綜合負載", "CPU + 内存综合负载"),
        Kind::Vram => locale.text("VRAM memory", "VRAM 記憶體驗證", "VRAM 内存验证"),
        Kind::Power => locale.text("Power supply (CPU + GPU)", "電源供應負載 (CPU + GPU)", "电源供应负载 (CPU + GPU)"),
        Kind::Custom => locale.text("Combined (custom)", "自訂組合負載", "自定义组合负载"),
    }
}

pub fn localized_domain_label(domain: monitor_hub::telemetry::HardwareDomain, locale: Locale) -> &'static str {
    use monitor_hub::telemetry::HardwareDomain as D;
    match domain {
        D::Cpu => "CPU",
        D::Gpu => "GPU",
        D::Memory => locale.text("Memory", "記憶體", "内存"),
        D::Storage => locale.text("Storage", "儲存裝置", "存储设备"),
        D::Motherboard => locale.text("Motherboard", "主機板", "主板"),
        D::Battery => locale.text("Battery", "電池", "电池"),
        D::Network => locale.text("Network", "網路", "网络"),
        D::Other => locale.text("System", "系統", "系统"),
    }
}
