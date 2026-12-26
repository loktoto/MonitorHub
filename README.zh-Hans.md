<img src="assets/logo.svg" alt="Monitor Hub logo" width="72" height="72">

# Monitor Hub｜全能硬件监控与诊断工作台

[![Release](https://img.shields.io/github/v/release/loktoto/MonitorHub)](https://github.com/loktoto/MonitorHub/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/loktoto/MonitorHub/total)](https://github.com/loktoto/MonitorHub/releases)
[![CI](https://github.com/loktoto/MonitorHub/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/loktoto/MonitorHub/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

[English](README.md) · [繁體中文](README.zh-Hant.md)

Monitor Hub 是一款本地运行的轻量级 Rust 桌面应用，按硬件模块严格分区展示实时遥测与完整规格：涵盖 CPU（每核温度、核心频率、架构制程、缓存与指令集）、GPU（核心与热点温度、显存颗粒与位宽、功耗电压与风扇转速）、内存（品牌、型号、通道模式、Rank 与频率电压）、存储（品牌、NAND 闪存类型 SLC/MLC/TLC/QLC、主控、实时温度与 NVMe S.M.A.R.T. 健康度）、主板芯片组与显示器 EDID、网络适配器以及手动稳定性测试与报告导出。

可在 Windows、macOS 与 Linux 构建。导航及常用界面支持 **简体中文 / 繁體中文 / English**，并提供无界面 CLI 硬件审计模式（`monitor-hub --export-system audit.json`），同时提供紧凑分栏与展开工作区模式。

以下是最新 `main` 版本在 Windows x64／Ryzen 7 3700X＋RTX 2080 Ti 上的实机画面（2026 年 12 月）：

[![Windows 完整监控](docs/images/monitor-hub/main/overview-full.png)](docs/SCREENSHOTS.md#current-main-build-december-2026)

[温度分析](docs/images/monitor-hub/main/thermals.png) · [Stress Lab（未启动）](docs/images/monitor-hub/main/stress-lab.png) · [CPU 专页](docs/images/monitor-hub/main/cpu.png) · [GPU 专页](docs/images/monitor-hub/main/gpu.png) · [Compact 紧凑界面](docs/images/monitor-hub/main/overview-compact.png)

已发布的 v1.0.1（Windows x64／AMD Ryzen 7 8745HS）画面：

[![Windows 完整监控](docs/images/monitor-hub/v1.0.1/windows-ryzen/full-overview.jpg)](docs/SCREENSHOTS.md#v101-windows-x64-app-captures)

[Compact 紧凑界面](docs/images/monitor-hub/v1.0.1/windows-ryzen/compact-overview.jpg) · [温度分析](docs/images/monitor-hub/v1.0.1/windows-ryzen/thermals.jpg) · [Stress Lab（未启动）](docs/images/monitor-hub/v1.0.1/windows-ryzen/stress-lab-idle.jpg) · [Intel macOS v1.0.0 实机画面](docs/SCREENSHOTS.md#v100-intel-macos-app-captures) · [完整截图集](docs/SCREENSHOTS.md)

画面中的 CPU 负载为整机读数，并非 Monitor Hub 本身的 CPU 使用率。

## 下载与使用

**[v1.2.0](https://github.com/loktoto/MonitorHub/releases/tag/v1.2.0)** 已发布 Windows、macOS、Linux 的 x64／ARM64 六个便携包，压缩文件约 3.5–5.4 MB。

| 平台 | x64 | ARM64 |
| --- | --- | --- |
| Windows | [x64 ZIP](https://github.com/loktoto/MonitorHub/releases/download/v1.2.0/monitor-hub-windows-x64.zip) | [ARM64 ZIP](https://github.com/loktoto/MonitorHub/releases/download/v1.2.0/monitor-hub-windows-arm64.zip) |
| macOS | [Intel tar.gz](https://github.com/loktoto/MonitorHub/releases/download/v1.2.0/monitor-hub-macos-x64.tar.gz) | [Apple silicon tar.gz](https://github.com/loktoto/MonitorHub/releases/download/v1.2.0/monitor-hub-macos-arm64.tar.gz) |
| Linux | [x64 tar.gz](https://github.com/loktoto/MonitorHub/releases/download/v1.2.0/monitor-hub-linux-x64.tar.gz) | [ARM64 tar.gz](https://github.com/loktoto/MonitorHub/releases/download/v1.2.0/monitor-hub-linux-arm64.tar.gz) |

[SHA-256 校验](https://github.com/loktoto/MonitorHub/releases/download/v1.2.0/SHA256SUMS.txt) · [发布清单](https://github.com/loktoto/MonitorHub/releases/download/v1.2.0/release-manifest.json) · [使用步骤](README.md#download)

## 为什么选择 Monitor Hub？

跨平台一致的原生诊断流程、无需付费或账户、本地处理数据、CLI 默认脱敏及防止覆盖、明确显示不可用传感器。

1. 下载对应便携包并核验校验和。软件未签名、未公证。
2. 打开 **Overview** 查看按硬件分类的传感器树与核心指标，按需进入 **CPU**、**GPU**、**Memory**、**Storage**、**Board**、**Network** 与 **Thermals** 查看完整详情。
3. 在 **Stress Lab** 手动运行短时稳定性检查并全程监控；异常时可随时按 `Esc` 停止。
4. 在 **Reports** 导出系统报告或 CSV，分享前建议保留敏感信息脱敏选项。

稳定性检查通过不等于硬件认证；磁盘写入测试会消耗闪存寿命，高温自动停止仅为辅助保护。

[为什么使用 Monitor Hub？](README.md#why-monitor-hub) · [文档索引](docs/README.md) · [兼容性](docs/COMPATIBILITY.md) · [测试状态](docs/TESTING.md) · [反馈](https://github.com/loktoto/MonitorHub/issues/new/choose) · [自愿支持](docs/support/README.md)

[工程架构](docs/architecture.md) · [CI](.github/workflows/ci.yml) · [发布流程](docs/RELEASING.md)
