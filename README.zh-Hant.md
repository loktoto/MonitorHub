<img src="assets/logo.svg" alt="Monitor Hub logo" width="72" height="72">

# Monitor Hub｜全能硬件監控與診斷工作台

[![Release](https://img.shields.io/github/v/release/loktoto/MonitorHub)](https://github.com/loktoto/MonitorHub/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/loktoto/MonitorHub/total)](https://github.com/loktoto/MonitorHub/releases)
[![CI](https://github.com/loktoto/MonitorHub/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/loktoto/MonitorHub/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

[English](README.md) · [简体中文](README.zh-Hans.md) · [文件索引](docs/README.md) · [使用情境與工具比較](docs/CHOOSING_A_TOOL.md)

Monitor Hub 是免費開源的原生硬件監控及診斷工作台。即時監控、硬件規格、溫度比較、手動穩定性測試及私隱友善報告，一個工具完成。採用 Rust／egui，在本機執行，無需帳戶或付費功能。

## 下載與使用

**[v1.1.1](https://github.com/loktoto/MonitorHub/releases/tag/v1.1.1)** 已發佈 Windows、macOS、Linux 的 x64／ARM64 六個免安裝套件，壓縮檔約 2.8–4.1 MB。

| 平台 | x64 | ARM64 |
| --- | --- | --- |
| Windows | [x64 ZIP](https://github.com/loktoto/MonitorHub/releases/download/v1.1.1/monitor-hub-windows-x64.zip) | [ARM64 ZIP](https://github.com/loktoto/MonitorHub/releases/download/v1.1.1/monitor-hub-windows-arm64.zip) |
| macOS | [Intel tar.gz](https://github.com/loktoto/MonitorHub/releases/download/v1.1.1/monitor-hub-macos-x64.tar.gz) | [Apple silicon tar.gz](https://github.com/loktoto/MonitorHub/releases/download/v1.1.1/monitor-hub-macos-arm64.tar.gz) |
| Linux | [x64 tar.gz](https://github.com/loktoto/MonitorHub/releases/download/v1.1.1/monitor-hub-linux-x64.tar.gz) | [ARM64 tar.gz](https://github.com/loktoto/MonitorHub/releases/download/v1.1.1/monitor-hub-linux-arm64.tar.gz) |

[SHA-256 驗證](https://github.com/loktoto/MonitorHub/releases/download/v1.1.1/SHA256SUMS.txt) · [發布清單](https://github.com/loktoto/MonitorHub/releases/download/v1.1.1/release-manifest.json) · [使用步驟](README.md#download)

## 為甚麼選擇 Monitor Hub？

跨平台一致操作、單一原生診斷工作流、無帳戶或付費門檻、本機資料處理、CLI 預設遮蔽敏感資料，以及明確標示未能取得的感應器讀數。

以下是最新 `main` 版本在 Windows x64／Ryzen 7 3700X＋RTX 2080 Ti 上的實機畫面（2026 年 12 月）：

[![Windows 完整監控](docs/images/monitor-hub/main/overview-full.png)](docs/SCREENSHOTS.md#current-main-build-december-2026)

[溫度分析](docs/images/monitor-hub/main/thermals.png) · [Stress Lab（未啟動）](docs/images/monitor-hub/main/stress-lab.png) · [CPU 專頁](docs/images/monitor-hub/main/cpu.png) · [GPU 專頁](docs/images/monitor-hub/main/gpu.png) · [Compact 精簡介面](docs/images/monitor-hub/main/overview-compact.png)

已發佈的 v1.0.1（Windows x64／AMD Ryzen 7 8745HS）畫面：

[![Windows 完整監控](docs/images/monitor-hub/v1.0.1/windows-ryzen/full-overview.jpg)](docs/SCREENSHOTS.md#v101-windows-x64-app-captures)

[Compact 精簡介面](docs/images/monitor-hub/v1.0.1/windows-ryzen/compact-overview.jpg) · [溫度分析](docs/images/monitor-hub/v1.0.1/windows-ryzen/thermals.jpg) · [Stress Lab（未啟動）](docs/images/monitor-hub/v1.0.1/windows-ryzen/stress-lab-idle.jpg) · [Intel macOS v1.0.0 實機畫面](docs/SCREENSHOTS.md#v100-intel-macos-app-captures) · [完整截圖集](docs/SCREENSHOTS.md)

畫面中的 CPU 負載為整機讀數，並非 Monitor Hub 本身的 CPU 使用率。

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
| Reports & CLI | 導覽及常用介面支援 **繁體中文／简体中文／English**、無介面 CLI 硬件稽核模式（`monitor-hub --export-system audit.json`）、脫敏系統報告、測試紀錄 CSV 與同次測試對比 |

套件未簽署及未公證，請驗證下載來源。開啟 Overview 查看即時讀數；需要時再手動啟動短時間測試並保持監察，異常時按 `Esc` 立即停止。測試通過不等於硬件認證。

[相容性](docs/COMPATIBILITY.md) · [測試狀態](docs/TESTING.md) · [使用指南](docs/USER_GUIDE.md) · [回報問題](https://github.com/loktoto/MonitorHub/issues/new/choose)

[工程架構](docs/architecture.md) · [CI](.github/workflows/ci.yml) · [發行流程](docs/RELEASING.md)

☕ [請作者飲杯咖啡](docs/support/README.md)（自願支持，不影響功能）
