# OCCT 功能對照（Monitor Hub）

[文件首頁](README.md)

## 方法

[REA](https://github.com/morluto/rea) 同 [Craft Anything](https://github.com/storytold/craft-anything)
都係俾人逆向研究同重現軟件功能嘅工具。今次跟佢哋嘅 clean-room 方法做：

1. **抽功能清單**：由 OCCT 公開行為同官方功能描述，逐項列出佢有咩測試同監察功能。
2. **逐項對照**：同 Monitor Hub 而家有嘅嘢對照（`src/stress.rs`、`src/ui/stress_lab.rs`、感測器層）。
3. **缺嘅自己重寫**：冇嗰啲用 Rust 原創實作加入 Monitor Hub；冇抄 OCCT 嘅程式碼或者 binary，UI 亦唔會出現 competitor 品牌名（有測試把關）。

狀態符號：✓ 已有（Monitor Hub 原生實作）　◐ 等效覆蓋（機制唔同，效果相同或更嚴）　✗ 未做

## 對照表

| OCCT 功能 | Monitor Hub 對應 | 狀態 |
| --- | --- | --- |
| CPU:OCCT（可變工作量、資料集大小、執行緒揀選） | CPU 測試：Blend / Integer verify / FloatFMA / VectorFMA，`DatasetSize`（Small/Medium/Large），workers 可揀 1 / 半數 / 全部邏輯核心或滑桿 | ✓ |
| CPU:Linpack（高熱量最大功耗、指令集揀選） | Linpack workload：FP64 矩陣乘法 + 每個輸出元素嘅 golden checksum 驗證；VectorFMA 喺支援 AVX2/FMA 嘅 CPU 用 AVX2 kernel（runtime 偵測），否則用同等 scalar 數學 | ✓ / ◐（Rust stable 未有 AVX-512 intrinsic，未有原生 AVX-512 kernel） |
| GPU:3D（渲染壓力 + 錯誤偵測） | GPU verified compute：每 dispatch 逐字讀回驗證（比幀像素抽檢更嚴）；冇另外複製一套渲染路徑 | ◐ |
| GPU:Memtest / VRAM 測試 | VRAM sweep：pattern buffers 同時持有（64 MiB chunks），總量可手動揀 16 MiB–16 GiB，或開「Full VRAM sweep」用專用 VRAM 減 staging/預留後嘅大部份容量；每 sweep 逐塊寫 pattern 再逐字讀回，出錯報 global word index/expected/actual；會先檢查總量+staging 是否 fit dedicated VRAM | ✓（RTX 2080 Ti 22,528 MiB 實測：手動 512 MiB 0.46s 通過、全掃 21,120 MiB 6.9s 通過，0 mismatch；非 Windows 全掃視乎 adapter 有冇報 dedicated VRAM） |
| RAM / Memory 測試 | Memory patterns ×4（Alternating、Checkerboard、WalkingZero、PseudoRandom），按可用 RAM 安全百分比定大小，Timed/Continuous/Passes 三種模式 | ✓ |
| Power Supply（CPU+GPU 同時最大功耗） | Power 檢查：CPU（可用 Linpack）+ GPU 同時跑，結果 merge，GPU 冇 adapter 就明確回 Unavailable | ✓（新加入；RTX 2080 Ti 實測 0 錯誤） |
| Combined CPU+RAM | Combined（CPU + Memory 同時行） | ✓ |
| 即時監察圖（溫度/電壓/風扇/功耗/時脈、min/max/avg） | Overview / Thermals / History：per-core 溫度時脈、GPU 功耗電壓限制、session 統計；電壓視乎 provider（PawnIO/NVML/NVAPI/ADL/PDH）有冇提供 | ✓ |
| 過熱/電壓自動停止、錯誤提示音 | Thermal auto-stop（連續新取樣超限先停）＋ Stop on first error 開關（新加入）；提示音 ✗（故意唔做，改用 FAILED 報告＋log） | ✓ / ✗ |
| 錯誤定位報告 | ErrorDetail：pass、offset、expected vs actual（記憶體／檔案），GPU 報到 word index；每 run 保留頭 8 項詳情並計總數 | ✓ |
| 延遲開始 / 排程 | Delayed start 0–3600 秒（新加入，開始前可取消）；日曆排程 ✗ | ✓ / ✗ |
| 測試時間 1 分鐘至 24 小時／無限 | Timed 1 秒–24 小時、Continuous（直到停止/Esc）、Pass count | ✓ |
| Memory Latency & Bandwidth 基準 | `monitor_hub::latency::measure()` + CLI `monitor-hub --latency-bench [--json]`：32 KiB–64 MiB 工作集嘅 pointer-chase latency（ns/access）同循序讀取頻寬（MiB/s） | ✓（新加入；CLI 輸出，無新增 GUI panel） |
| 報告匯出（PNG/HTML/TXT/JSON/CSV）同 Certificate | Text/JSON 報告、單次 run 嘅 certificate 文字摘要、CSV telemetry recorder + history CSV；PNG 圖表匯出／HTML certificate ✗ | ◐ |
| Throttling 偵測 | GPU 頁顯示 NVML throttle reasons；溫度／功耗限制一併顯示 | ✓（視乎 provider） |
| 多 GPU 同時測試 | 每次跑揀一個 adapter（GPU/VRAM/Power）；多 adapter 同時跑 ✗ | ◐ |
| 感測器引擎（HWiNFO shared 等） | PawnIO CPU/Super-I/O、NVML、NVAPI、AMD ADL2、PDH、DXGI、sysinfo、hwmon（Linux）、SMC（macOS），另有 HWiNFO gadget / LibreHardwareMonitor feed 開關 | ✓ |

## 點用新功能

- **Stress Lab**（`Page::Tests`）：模式列有 CPU、GPU、Memory、File I/O、CPU + RAM、VRAM、Power。
  - VRAM：揀 GPU adapter，拉「VRAM MiB」滑桿（16–16384，對數刻度），或開「Full VRAM sweep」。
  - Power：CPU workload（建議 Linpack）+ GPU load 同時跑。
  - CPU 測試下面有「Data set」揀 Small/Medium/Large（影響 Blend 緩衝同 Linpack 矩陣大小）。
  - 面板底部有「Stop on first error」開關同「Delayed start」秒數。
- **Benchmark（CLI）**：

  ```sh
  monitor-hub --latency-bench          # 人讀表格
  monitor-hub --latency-bench --json   # JSON
  ```

## 已知邊界

- VRAM 上限 16 GiB（手動）／專用 VRAM 減預留後嘅「Full VRAM sweep」；pattern buffers 全部同時持有，另加一個 64 MiB staging chunk，所以總需求係掃描量加 staging。
- Power 用 in-process GPU 路徑（唔經隔離 worker process）；GPU/VRAM 本身經 worker process 跑，driver 崩潰唔會拖死主程式。
- AVX-512：未有原生 kernel；CPU 支援 AVX2/FMA 時 VectorFMA/Linpack 已經係向量化高功耗路徑。
- 安全限制保持不變：記憶體測試最多用可用 RAM 75%、檔案測試有寫入上限、全部測試可隨時 Esc 停止。
