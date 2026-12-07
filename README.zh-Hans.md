# Monitor Hub｜全能硬件监控与诊断工作台

[English](README.md) · [繁體中文](README.zh-Hant.md)

Monitor Hub 是一款本地运行的轻量级 Rust 桌面应用，按硬件模块严格分区展示实时遥测与完整规格：涵盖 CPU（每核温度、核心频率、架构制程、缓存与指令集）、GPU（核心与热点温度、显存颗粒与位宽、功耗电压与风扇转速）、内存（品牌、型号、通道模式、Rank 与频率电压）、存储（品牌、NAND 闪存类型 SLC/MLC/TLC/QLC、主控、实时温度与 NVMe S.M.A.R.T. 健康度）、主板芯片组与显示器 EDID、网络适配器、帧时间 CSV 分析以及手动稳定性测试与报告导出。

可在 Windows、macOS 与 Linux 构建。导航及常用界面支持 **简体中文 / 繁體中文 / English**，并提供无界面 CLI 硬件审计模式（`monitor-hub --export-system audit.json`），同时提供紧凑分栏与展开工作区模式。

下图为 Monitor Hub 在 macOS 上的实机截图。

![监控界面](docs/images/monitor-hub/v1.0.0/macos-intel/full-overview.png)

1. 目前 [v1.0.0](https://github.com/loktoto/MonitorHub/releases/tag/v1.0.0) 只提供 Windows x64 便携包；macOS、Linux 和 Windows ARM64 请按[开发指南](docs/DEVELOPMENT.md)从源码构建。
2. 打开 **Overview** 查看按硬件分类的传感器树与核心指标，按需进入 **CPU**、**GPU**、**Memory**、**Storage**、**Board**、**Network** 与 **Thermals** 查看完整详情。
3. 在 **Stress Lab** 手动运行短时稳定性检查并全程监控；异常时可随时按 `Esc` 停止。
4. 在 **Reports** 导出系统报告或 CSV，分享前建议保留敏感信息脱敏选项。

稳定性检查通过不等于硬件认证；磁盘写入测试会消耗闪存寿命，高温自动停止仅为辅助保护。

[为什么使用 Monitor Hub？](README.md#why-monitor-hub) · [文档索引](docs/README.md) · [兼容性](docs/COMPATIBILITY.md) · [测试状态](docs/TESTING.md) · [反馈](https://github.com/loktoto/MonitorHub/issues/new/choose) · [自愿支持](docs/support/README.md)
