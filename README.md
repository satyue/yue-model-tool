# Yue Model Tool

Yue Model Tool 是一個為了**更方便地編譯（訓練）YOLO 視覺模型**而創造出來的工具。

以往用 Roboflow 資料集訓練 YOLO 模型，要自己解壓縮、修 `data.yaml` 的相對路徑、
在命令列拼 `yolo detect train ...` 指令、盯著終端機看輸出，訓練完再去
`runs/` 目錄裡翻 `best.pt`。Yue Model Tool 把這一整套流程收進一個
本機 Web UI：上傳資料集和基底模型、選好參數、按一個按鈕，剩下的交給它。

它是 Rust 寫的單一執行檔，在前台命令視窗運行，瀏覽器開 Web UI 操作。
不需要架伺服器、不需要資料庫，資料全部留在自己的電腦上。

## 執行環境與套件需求

以下針對**已編譯好的版本**：不需要安裝 Rust、不需要編譯，
拿到執行檔就能跑。真正需要準備的只有訓練用的 Python 環境。

### 必要

| 項目 | 說明 |
|---|---|
| 作業系統 | Windows / Linux（壓縮包內附兩平台的已編譯執行檔） |
| 瀏覽器 | 任何現代瀏覽器，用來開 Web UI |
| Python | 3.8 以上（訓練功能需要；只開 UI、上傳檔案不需要） |
| Ultralytics | `yolo` 指令的來源，安裝方式見下 |

安裝 Ultralytics（會連同 PyTorch 一起裝好）：

```
pip install ultralytics
```

裝好後 `yolo` 指令會出現在 PATH 裡，工具會直接呼叫它訓練；
如果 `yolo` 不在 PATH（例如裝在虛擬環境裡沒啟用），工具會自動退回
用 `python` 執行 Ultralytics API，效果等價。也可以用環境變數明確指定：

- `YUE_MODEL_TOOL_YOLO`：`yolo` 執行檔的完整路徑
- `YUE_MODEL_TOOL_PYTHON`：`python` 執行檔的完整路徑

### 選配（GPU 加速）

- **NVIDIA 顯示卡 + 驅動程式**：驅動裝好後 `nvidia-smi` 會在 PATH 裡，
  工具啟動時靠它偵測 GPU 型號與 VRAM，自動算出參數上限，
  `device` 下拉選單也會出現 GPU 選項。
- **CUDA 版 PyTorch**：`pip install ultralytics` 在 Windows 預設裝的是
  CPU 版 PyTorch；想真的用 GPU 訓練，要另外依 PyTorch 官網指示
  安裝對應 CUDA 版本的 PyTorch。
- 沒有 GPU 也能用，訓練走 CPU，功能完整，只是速度較慢。

### 其他

- 工具只綁 `127.0.0.1:7878`，外部連不進來；port 被占用時可用
  環境變數 `YUE_MODEL_TOOL_PORT` 換一個。
- 基底模型（如 `yolo11n.pt`）與 Roboflow 資料集壓縮包需自行準備上傳，
  工具不會自動下載。
- 所有資料存在使用者目錄的 `.yue-model-tool/` 底下，請預留足夠磁碟空間
  給資料集、訓練輸出與成品模型。

## 快速開始

1. 執行編譯好的程式：Windows 用壓縮包根目錄的
   `yue-model-tool-windows-x86_64.exe`（雙擊或在命令視窗執行），
   Linux 用 `target/release/yue-model-tool-linux-x86_64`。它是前台運行，
   命令視窗會印出偵測到的硬體與 Web UI 網址，`Ctrl+C` 結束。
2. 瀏覽器開 **http://127.0.0.1:7878**。
3. **資源管理 → 資料集**：上傳 Roboflow 匯出的 YOLO 格式壓縮包
   （`.zip` / `.tar.gz` / `.tgz`）。壓縮包本身會被存起來，
   檔名自動用**上傳時間**命名（例如 `20261218-174600.zip`），
   列表顯示不含副檔名。
4. **資源管理 → YOLO 基底模型**：上傳基底模型（`.pt` 或 `.yaml`），
   可以自己取名字（例如把 `yolo11n.pt` 存成「yolo11n-官方」）。
5. **執行模型訓練**：選資料集與基底模型，調整參數
   （`epochs` / `batch` / `imgsz` / `device`），按「開始訓練」。
   沒選齊兩樣、或正在訓練中時，按鈕會自動禁用。
6. **模型成品**：訓練完成後模型會出現在這裡，點一下即可下載 `.pt`。

## 功能特色

- **一鍵訓練**：解壓縮、修路徑、組指令、收集成品全部自動，
  不用再手動打 `yolo detect train ...`。
- **即時輸出與進度條**：訓練進程的輸出即時顯示在頁面容器裡，
  進度條依步驟推進（解壓縮 → 檢查 data.yaml → 啟動 → 訓練中
  依 epoch 比例 → 收集成品）。
- **訓練鎖**：後台用狀態變數＋鎖檔擋住第二個訓練請求，
  不會同時跑兩個訓練把資源吃爆。
- **取消訓練**：訓練中可隨時取消，整個訓練進程樹會被終止並釋放鎖，
  可以馬上改參數重跑；訓練中按 `Ctrl+C` 結束主程式也會一併清理，
  不會留下佔用 GPU / CPU 的孤兒程序。
- **參數上限自動運算**：啟動時偵測這台電腦的 GPU VRAM、RAM 與 CPU，
  自動算出 `batch` / `imgsz` 的安全上限，搬到其他電腦也會重新計算，
  不用改設定。`device` 只列真的存在的裝置，不會送出不存在的 `device=0`。
  超過上限的值會自動夾回上限內，每個參數下方都標了目前的上限。
- **data.yaml 路徑修正**：Roboflow 的 `../train/images` 這類相對路徑
  換位置就容易失效，工具會改寫成絕對路徑後再訓練。
- **安全的解壓縮**：擋 zip slip 等路徑穿越攻擊。
- **Floating 介面**：懸浮式側邊選單與內容卡片、Ocean Blue 配色，
  版面會依視窗寬度自動調整（窄螢幕切換為頂部導覽列與單欄排版）。

## 後台實際做的事

收到訓練指令後，後台會：

1. 把選定的資料集壓縮包解壓到 `~/.yue-model-tool/tmp/train-<時間>/`。
2. 找出 `data.yaml`，把 `train` / `val` / `test` 改寫成絕對路徑，
   另存為 `data.yue.yaml`。
3. 組指令並以子進程執行（不經過 shell，參數逐個傳遞）：
   ```
   yolo detect train data=<...>/data.yue.yaml model=<基底模型路徑> \
       epochs=30 batch=8 imgsz=640 device=0 \
       project=~/.yue-model-tool/runs name=train-<時間> exist_ok=True
   ```
   PATH 裡沒有 `yolo` 時，改用等效的 Python API：
   ```python
   from ultralytics import YOLO
   YOLO(model).train(data=..., epochs=..., batch=..., imgsz=...,
                     device=..., project=..., name=..., exist_ok=True)
   ```
4. 訓練成功後把 `runs/train-<時間>/weights/best.pt` 複製到
   `products/<資料集>__<基底模型>__<時間>.pt`，清掉 tmp 解壓目錄。

## 資料目錄

全部在使用者目錄底下的 `.yue-model-tool/`：

```
~/.yue-model-tool/
├── datasets/      資料集壓縮包（上傳時間命名）
├── base-models/   YOLO 基底模型（自訂命名）
├── products/      訓練成品（可下載）
├── runs/          Ultralytics 訓練輸出（曲線圖、last.pt 等，保留不刪）
├── tmp/           訓練時解壓的臨時目錄（訓練結束自動清除）
└── training.lock  訓練進行中才存在的鎖檔
```

## 參數上限的計算方式

- 用 `nvidia-smi` 抓每張 NVIDIA GPU 的 VRAM 總量與可用量，
  用 sysinfo 抓 RAM 與 CPU 核心數；命令視窗啟動時會印出偵測結果。
- `batch` / `imgsz` 上限依「可用記憶體預算」換算：
  預算 = 可用 VRAM × 88%（CPU 則是可用 RAM × 50%），
  扣掉固定開銷（CUDA context + 模型/梯度/最佳化器，依基底模型檔案大小加成）後，
  每張圖的記憶體以 imgsz² × 0.0011 MB 估算。
  改 imgsz 會重算 batch 上限、改 batch 會重算 imgsz 上限，
  選了比較大的基底模型也會即時下修。
- `epochs` 不受硬體限制，上限 10000；`batch` 填 `-1` 是 Ultralytics
  的自動模式，不受上限夾制。
- 這是保留安全邊際的估算，實際用量還看模型架構與資料集；
  若訓練仍 OOM，把 batch 調小或改 `-1` 即可。
- 目前只偵測 NVIDIA GPU；AMD / Intel 獨顯會以 CPU / RAM 估算。

## 常見問題

**按下訓練就失敗，log 說找不到 yolo / ultralytics**
還沒安裝訓練環境，執行 `pip install ultralytics` 後重開工具；
或用 `YUE_MODEL_TOOL_YOLO` / `YUE_MODEL_TOOL_PYTHON` 指定正確路徑。

**有 NVIDIA GPU，但 device 下拉只有 CPU**
確認驅動已安裝且 `nvidia-smi` 能在命令視窗直接執行；
工具是在啟動時偵測的，裝好驅動後要重開工具。

**device 選了 GPU，訓練卻還是跑 CPU 或報錯**
多半是 PyTorch 裝到 CPU 版。依 PyTorch 官網指示安裝 CUDA 版 PyTorch，
再重新啟動訓練。

**提示訓練鎖存在、無法開始訓練**
如果程式曾在訓練中被強制關閉，`~/.yue-model-tool/training.lock`
可能殘留。確定沒有訓練在跑之後，手動刪掉它就能再訓練。

**7878 port 被占用**
用環境變數換 port，例如 PowerShell：
`$env:YUE_MODEL_TOOL_PORT=8080`，再啟動程式。

## 授權

本專案採用 [Apache License 2.0](LICENSE) 授權。你可以自由使用、修改、
散布本工具（包含商業用途），但散布時必須附上授權條款全文、
保留原有的版權與歸屬聲明，並標示你修改過的檔案；
本工具以「現況」（AS IS）提供，不附任何擔保。
完整條款見專案根目錄的 `LICENSE` 檔案。

Copyright 2026 Satyue

---

Yue Model Tool 的目的很單純：讓編譯模型這件事，從一串手動指令
變成選好資源、按一個按鈕就能完成的事。
