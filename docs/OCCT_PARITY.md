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
| CPU:Linpack（高熱量最大功耗、指令集揀選） | Linpack workload：FP64 矩陣乘法 + 每個輸出元素嘅 golden checksum 驗證；VectorFMA 喺支援 AVX-512 嘅 CPU 用 AVX-512 kernel（8×f64，runtime 偵測，Rust 1.89 stable intrinsics），其次 AVX2，否則 scalar | ✓ / ◐（矩陣尺寸 64/128/256，唔係 OCCT 嗰種 2–4 GB Intel Linpack 設定） |
| GPU:3D（渲染壓力 + 錯誤偵測） | 3D Render（GPU intensity 揀選）：D3D11（Windows）／wgpu pixel-shader fullscreen triangle render-to-texture 1024×1024，steps 週期 8→64→256→1024 adaptive 負載，每 round 逐像素讀回同 CPU 整數 hash 逐字驗證（比幀像素抽檢更嚴）；另有 Adaptive verified compute。Unreal 引擎本身正式 descope（見下），畫面 artefact 目視檢測唔聲稱覆蓋 | ◐（RTX 2080 Ti 實測 105 rounds/3s、0 mismatch，覆蓋全部 steps phases） |
| GPU:Memtest / VRAM 測試 | VRAM sweep：pattern buffers 同時持有（64 MiB chunks），總量可手動揀 16 MiB–16 GiB，或開「Full VRAM sweep」用專用 VRAM 減 staging/預留後嘅大部份容量；每 sweep 逐塊寫 pattern 再逐字讀回，出錯報 global word index/expected/actual；會先檢查總量+staging 是否 fit dedicated VRAM | ✓（RTX 2080 Ti 22,528 MiB 實測：手動 512 MiB 0.46s 通過、全掃 21,120 MiB 6.9s 通過，0 mismatch；非 Windows 全掃視乎 adapter 有冇報 dedicated VRAM） |
| RAM / Memory 測試 | Memory patterns ×16（Alternating、Checkerboard、WalkingZero、WalkingOne、Solid 00/FF、AddressWords、PseudoRandom、MarchingOnes、MarchingZeros、AlternatingBytes、RampBytes、DescendingRamp、AddressInverse、StrideWords、HashedWords、WalkingZero16），每款 fill/mismatch/byte 三路有自動一致性測試；可揀「Custom pattern sequence」自訂組合順序做 preset（存入 settings `memory_preset`，匯出報告亦包含序列）；按可用 RAM 安全百分比定大小，Timed/Continuous/Passes 三種模式 | ✓（16 blocks；OCCT 原生有 16 個模組化 blocks 嘅概念，我哋係 16 款原創演算法） |
| Power Supply（CPU+GPU 同時最大功耗） | Power 檢查：CPU（可用 Linpack）+ GPU 同時跑，結果 merge，GPU 冇 adapter 就明確回 Unavailable | ✓（新加入；RTX 2080 Ti 實測 0 錯誤） |
| Combined（固定組合 + 任意組合） | Combined = CPU + RAM；Power = CPU + GPU；另外有 `Kind::Custom`「Combined+」：CPU／RAM／GPU／VRAM 任選至少兩項同時並行跑，各自保留安全上限同驗證，結果合併 | ✓（RTX 2080 Ti + Ryzen 實測 CPU+RAM+GPU 三系統 2s：587,885 rounds + 240 passes + 26,756 dispatches，0 錯誤） |
| 即時監察圖（溫度/電壓/風扇/功耗/時脈、min/max/avg） | Overview / Thermals / History：per-core 溫度時脈、GPU 功耗電壓限制、session 統計；電壓視乎 provider（PawnIO/NVML/NVAPI/ADL/PDH）有冇提供 | ✓ |
| 過熱/電壓自動停止、錯誤提示音 | Thermal auto-stop（連續新取樣超限先停）＋ Stop on first error 開關；錯誤完成時 Windows 提示音（MessageBeep），其他平台以 FAILED 報告＋log 提示 | ✓ |
| 錯誤定位報告 | ErrorDetail：pass、offset、expected vs actual（記憶體／檔案），GPU 報到 word index；每 run 保留頭 8 項詳情並計總數 | ✓ |
| 延遲開始 / 排程 | Delayed start 0–86400 秒（24 小時，開始前可取消）＋「Start at」排程：`HH:MM`（下一個該時刻）或 `YYYY-MM-DD HH:MM`（指定日期，根基於本機時間，驗證日期合法性如 2 月 30 日會被拒） | ✓ |
| 測試時間 1 分鐘至 24 小時／無限 | Timed 1 秒–24 小時、Continuous（直到停止/Esc）、Pass count | ✓ |
| 延遲/頻寬 + CPU Benchmark | `monitor-hub --latency-bench`（別名 `--memory-bench`）：32 KiB–64 MiB pointer-chase latency 同循序頻寬；`--cpu-bench`：IntegerVerify/FloatFMA/Linpack 各 2 秒 deterministic rounds/s（--json 可機讀） | ✓（CLI；GUI 面板內的 rounds/s 同既有） |
| 報告匯出（PNG/HTML/TXT/JSON/CSV）同 Certificate | Text/JSON 報告、文字 certificate、HTML certificate（路徑 .html 副檔名，含 verdict 色帶）、CSV telemetry recorder + history CSV；Thermals 頁可匯出已選感測器嘅 PNG 線圖（1200×675，PNG encoder 內置、無新 dependency；圖內不渲染文字，座標軸有刻度線） | ◐ |
| Throttling 偵測 | GPU 頁顯示 NVML throttle reasons；溫度／功耗限制一併顯示 | ✓（視乎 provider） |
| 多 GPU 同時測試 | GPU／VRAM／Power 揀「All GPUs simultaneously」：每部 hardware adapter 一條 thread 平行跑同一 verified dispatch／VRAM sweep，結果合併（units 加總、第一個 mismatch 保留）；software adapter 唔計。得一部 hardware GPU 時自動行單 adapter 路徑（本機 RTX 2080 Ti + Microsoft Basic Render 實測：hardware=1，flag 行單卡路徑完成 34,988 dispatches；雙卡真並行未有雙卡機可驗） | ✓ / ◐（雙卡硬件驗證待有雙卡機） |
| System Tuning（超頻/電壓調整） | Monitor Hub 係 read-only 監察設計，唔寫 voltage/clock（見 COMPATIBILITY）；時脈、功耗上限、throttling 原因照常顯示。刻意唔做超頻寫入 | ✗（By design） |
| 感測器引擎（HWiNFO shared 等） | PawnIO CPU/Super-I/O、NVML、NVAPI、AMD ADL2、PDH、DXGI、sysinfo、hwmon（Linux）、SMC（macOS），另有 HWiNFO gadget / LibreHardwareMonitor feed 開關 | ✓ |

## 點用新功能

- **Stress Lab**（`Page::Tests`）：模式列有 CPU、GPU、Memory、File I/O、CPU + RAM、VRAM、Power、Combined+（自訂組合）。
  - VRAM：揀 GPU adapter，拉「VRAM MiB」滑桿（16–16384，對數刻度），或開「Full VRAM sweep」。
  - Power：CPU workload（建議 Linpack）+ GPU load 同時跑。
  - CPU 測試下面有「Data set」揀 Small/Medium/Large（影響 Blend 緩衝同 Linpack 矩陣大小）。
  - 面板底部有「Stop on first error」開關、「Delayed start」秒數同「Start at (HH:MM 或 YYYY-MM-DD HH:MM)」排程。
- **Benchmark（CLI）**：

  ```sh
  monitor-hub --latency-bench          # 人讀表格
  monitor-hub --latency-bench --json   # JSON
  ```

## 已知邊界

- VRAM 上限 16 GiB（手動）／專用 VRAM 減預留後嘅「Full VRAM sweep」；pattern buffers 全部同時持有，另加一個 64 MiB staging chunk，所以總需求係掃描量加 staging。
- Power 用 in-process GPU 路徑（唔經隔離 worker process）；GPU/VRAM 本身經 worker process 跑，driver 崩潰唔會拖死主程式。
- AVX-512：Rust 1.89 stable intrinsics 已實作 VectorFMA AVX-512 路徑（runtime 偵測、scalar/AVX2 fallback 結果一致，有 `vector_fma_matches_scalar_body_on_this_cpu` 測試喺有 AVX-512 嘅機自動行該路徑驗證）；本機 Zen 2 探測 `avx512f=false`，執行路徑只做到編譯驗證，未能喺本機量度。
- 安全限制保持不變：記憶體測試最多用可用 RAM 75%、檔案測試有寫入上限、全部測試可隨時 Esc 停止。

## 正式決策（Descope 記錄，2026-12-16）

### Unreal 3D Adaptive 渲染測試 — Descope（唔實作）
更新（2026-12-16 同日稍後）：已實作自製 D3D11／wgpu pixel-shader render-to-texture adaptive 測試（deterministic readback verification）；Unreal 引擎本身仍然 descope，理由不變。


理由：Unreal Engine 屬 proprietary，有授權同再分發限制，唔可以亦唔應該打包入本 MIT 開源 repo；自製 pixel-shader 渲染路徑本質上係 compute 換皮，對錯誤偵測冇超越現有「逐字讀回驗證」（比幀像素抽檢更嚴）。我哋提供 Adaptive dynamic verified compute（動態 dispatch 大細＋transient spike＋每 dispatch 讀回驗證，RTX 2080 Ti 實測 16,447 dispatches/s、0 錯誤）。畫面 artefact 目視檢測唔聲稱覆蓋。重開條件：有可再分發嘅渲染引擎授權、且目標用戶明確需要畫面 artefact 檢測。

### System Tuning 寫入（超頻／電壓調整）— Descope（By design）

理由：產品定位係 read-only 監察（README 同 COMPATIBILITY 明示唔做 clock/voltage tuning）；超頻寫入要靠各供應商 MSR／API，差異大，誤寫可致系統不穩甚至硬件風險，冇安全嘅通用實作。替代提供：時脈、功耗上限、電壓（provider 提供時）、throttling 原因同 PawnIO 唯讀感測。重開條件：限定型號、備份／回滾機制同風險確認流程設計完成先考慮。

### AVX-512／雙 GPU 硬件驗證狀態

- AVX-512 kernel 已實作（runtime 偵測、Rust 1.89 stable intrinsics；CI minimum-rust 1.89 check 已通過）。等效性測試 `vector_fma_matches_scalar_body_on_this_cpu` 會印出探測結果（`avx512f=…`）並喺任何有 AVX-512 嘅機器自動行該路徑；CI test job 亦有專屬 probe step。本機 Zen 2 實測 `avx512f=false`（AVX2 路徑結果一致）；GitHub hosted runner 未公開 CPU flags，未能由 run 結論反推路徑。要完全關閉此項：喺有 AVX-512 嘅機器跑該測試並確認 log 印 `avx512f=true` 同測試通過。
- 雙 GPU 平行路徑已實作（merge 邏輯有單元測試）；本機只有 1 部 hardware GPU（＋software adapter），multi-flag 行 fallback 單卡路徑完成 34,988 dispatches。要完全關閉此項：喺雙 hardware GPU 機器開「All GPUs simultaneously」跑一次並確認兩部卡同時有 dispatch 記錄。

