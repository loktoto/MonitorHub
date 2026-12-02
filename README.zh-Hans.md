# Hardware Hub｜硬件监控与测试工具

[English](README.md) · [繁體中文](README.zh-Hant.md)

Hardware Hub 是本地 Rust 桌面应用，用于实时监控 CPU、GPU、内存、磁盘及可用温度传感器，查看硬件规格，进行手动稳定性检查、存储测试、PresentMon CSV 帧时间分析并导出报告。

Windows、macOS 和 Linux 均有开发预览支持；界面主要为英文，传感器覆盖取决于设备、驱动和系统权限。目前尚无正式发行版。

![监控界面](https://github.com/loktoto/All-in-one-monitor-testing-hub/blob/2e0561494d2a2db54f7778e580d30acca67b5a62/shots-final/overview.png?raw=true)

1. 从[英文首页](README.md#get-started)选择对应系统的预览，或按[开发指南](docs/DEVELOPMENT.md)从源码构建。
2. 打开 Overview 查看实时数据，按需进入 Thermals、Details 等页面。
3. 在 Stress Lab 手动运行短时测试并全程监控；异常时停止。
4. 在 Reports 导出报告，分享前检查并遮盖私人信息。

检查通过不等于硬件认证。磁盘测试会消耗写入寿命，高温自动停止不是硬件保护。

[功能介绍](README.md#what-you-can-do) · [兼容性](docs/COMPATIBILITY.md) · [测试状态](docs/TESTING.md) · [反馈](https://github.com/loktoto/All-in-one-monitor-testing-hub/issues/new/choose) · [自愿支持](docs/support/README.md)
