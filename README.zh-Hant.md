# Monitor Hub｜全能硬件監控與診斷工作台

[English](README.md) · [简体中文](README.zh-Hans.md)

Monitor Hub 是一款本機運行的輕量級 Rust 桌面應用，採用 Carbon 介面並依硬件子系統嚴格分區，提供完整實時監控、硬件規格檢視、手動穩定性檢查、磁碟基準測試與報告匯出，支援 Windows、macOS 及 Linux。

下載方式與建置指引請參閱 [英文首頁](README.md#get-started)。

以下係 Monitor Hub 喺 macOS 嘅實機截圖。

![監控畫面](docs/images/monitor-hub/overview.jpg)

| 功能 | 用途 |
| --- | --- |
| Overview | 依硬件分組的即時感測器樹（CPU / GPU / 記憶體 / 儲存 / 主機板）、核心指標與即時圖表檢視 |
| CPU | 每核溫度、即時加速時脈、微架構與製程、L1/L2/L3 快取、完整指令集與執行緒負載 |
| GPU | 核心與熱點（Hot Spot）溫度、風扇轉速與佔空比、電壓功耗、時脈、顯存規格（GDDR6/位寬/顆粒廠牌）與 PCIe 通道 |
| Memory | 記憶體品牌、型號料號、通道模式（Dual/Quad）、Rank（1R/2R）、時脈、電壓、ECC 與插槽拓撲 |
| Storage | 硬碟品牌、NAND 顆粒架構（SLC/MLC/TLC/QLC）、主控、即時溫度、免管理員 NVMe S.M.A.R.T. 健康度（壽命/寫入量 TBW/通電時數）與基準測試 |
| Board & Network | 主機板與晶片組、BIOS/UEFI、EDID 顯示器尺寸與廠牌、音效裝置、實體網卡、即時流量與 TCP 連線檢查 |
| Thermals | 依硬件分區之最高／最低／平均數值、最多四組感測器疊圖比較、持續高溫警報與 CSV 匯出 |
| Stress Lab | 手動啟動 CPU、記憶體、隔離 GPU 運算、檔案 I/O 及綜合穩定性驗證 |
| Frame analysis | 匯入相容的幀時間 CSV，分析平均 FPS、1% Low 與第 99 百分位幀時間 |
| Reports & CLI | 完整支援 **繁體中文／简体中文／English** 介面、無介面 CLI 硬件稽核模式（`monitor-hub --export-system audit.json`）、脫敏系統報告、測試紀錄 CSV 與同次測試對比 |

目前 [v1.0.0](https://github.com/loktoto/MonitorHub/releases/tag/v1.0.0) 只提供 Windows x64 免安裝套件；macOS、Linux 及 Windows ARM64 請按 [建置指南](docs/DEVELOPMENT.md) 由原始碼編譯。開啟 Overview 查看即時讀數；需要時再手動啟動短時間測試並保持監察，異常時按 `Esc` 立即停止。測試通過不等於硬件認證。

[相容性](docs/COMPATIBILITY.md) · [測試狀態](docs/TESTING.md) · [使用指南](docs/USER_GUIDE.md) · [回報問題](https://github.com/loktoto/MonitorHub/issues/new/choose)

☕ [請作者飲杯咖啡](docs/support/README.md)（自願支持，不影響功能）
