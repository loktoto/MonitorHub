# Hardware Hub｜硬件監控與測試工具

[English](README.md) · [简体中文](README.zh-Hans.md)

Hardware Hub 是以 Rust 開發的本機桌面工具，結合硬件監控、系統規格、溫度歷史、手動穩定性檢查及報告匯出。支援 Windows、macOS 及 Linux 的開發預覽，實際感測器支援因設備及驅動而異。介面目前以英文為主。

**目前並非正式發行版本。** [V2 原始碼](https://github.com/loktoto/All-in-one-monitor-testing-hub/tree/2e0561494d2a2db54f7778e580d30acca67b5a62)；預覽下載與建置方法請看 [英文首頁](README.md#get-started)。

![監控畫面](https://github.com/loktoto/All-in-one-monitor-testing-hub/blob/2e0561494d2a2db54f7778e580d30acca67b5a62/shots-final/overview.png?raw=true)

| 功能 | 用途 |
| --- | --- |
| Overview | 即時 CPU、RAM、GPU 及可取得的溫度 |
| Details / Hardware | 處理器、顯示卡、記憶體、磁碟及系統資訊 |
| Thermals | 感測器最高、最低、平均、歷史及警告 |
| Stress Lab | 手動 CPU、RAM、GPU 及 CPU + RAM 正確性檢查 |
| Storage | 檔案讀寫驗證、速度測試、選用 SMART 資訊 |
| Frame analysis | 匯入 PresentMon CSV 分析幀時間 |
| Reports | 匯出報告、CSV 及比較本次結果 |

先下載對應系統的預覽，或者按 [建置指南](docs/DEVELOPMENT.md) 編譯。開啟 Overview，查看即時數據；需要時才手動啟動短時間測試。測試期間保持監察，異常時停止。匯出報告前移除私人資訊。測試通過不等於硬件認證。

[詳細英文操作手冊](https://github.com/loktoto/All-in-one-monitor-testing-hub/blob/2e0561494d2a2db54f7778e580d30acca67b5a62/README.md) · [相容性](docs/COMPATIBILITY.md) · [測試狀態](docs/TESTING.md) · [回報問題](https://github.com/loktoto/All-in-one-monitor-testing-hub/issues/new/choose)

☕ [請作者飲杯咖啡](docs/support/README.md)（自願支持，不影響功能）
