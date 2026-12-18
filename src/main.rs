//! yue-model-tool — Roboflow 資料集 → YOLO 模型訓練工具
//!
//! 前台命令視窗運行，Web UI 在 http://127.0.0.1:7878
//! 所有資料都放在使用者目錄底下的 `.yue-model-tool/`：
//!   datasets/     上傳的資料集壓縮包（檔名 = 上傳時間）
//!   base-models/  上傳的 YOLO 基底模型（自訂名稱）
//!   products/     訓練完成的模型成品
//!   runs/         Ultralytics 訓練輸出（曲線圖、權重等）
//!   tmp/          訓練時解壓縮資料集的臨時資料夾

use axum::{
    body::Body,
    extract::{DefaultBodyLimit, Multipart, Path as AxumPath, Query, State},
    http::{header, StatusCode},
    response::{Html, IntoResponse, Response},
    routing::{delete, get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    ffi::OsStr,
    io::{self, Read},
    path::{Component, Path, PathBuf},
    process::Stdio,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};
use tokio::{
    fs,
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::Command,
    sync::Notify,
};
use tokio_util::io::ReaderStream;

const DEFAULT_PORT: u16 = 7878;
const MAX_LOG_LINES: usize = 1500;

// ---------------------------------------------------------------------------
// 路徑佈局
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct Layout {
    root: PathBuf,
    datasets: PathBuf,
    base_models: PathBuf,
    products: PathBuf,
    runs: PathBuf,
    tmp: PathBuf,
    lock_file: PathBuf,
}

impl Layout {
    fn new() -> io::Result<Self> {
        let root = match std::env::var_os("YUE_MODEL_TOOL_HOME") {
            Some(p) if !p.is_empty() => PathBuf::from(p),
            _ => dirs::home_dir()
                .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "找不到使用者目錄"))?
                .join(".yue-model-tool"),
        };
        let layout = Layout {
            datasets: root.join("datasets"),
            base_models: root.join("base-models"),
            products: root.join("products"),
            runs: root.join("runs"),
            tmp: root.join("tmp"),
            lock_file: root.join("training.lock"),
            root,
        };
        for dir in [
            &layout.root,
            &layout.datasets,
            &layout.base_models,
            &layout.products,
            &layout.runs,
            &layout.tmp,
        ] {
            std::fs::create_dir_all(dir)?;
        }
        Ok(layout)
    }
}

// ---------------------------------------------------------------------------
// 訓練狀態（狀態變數 + 鎖檔，雙重防止同時兩個訓練請求）
// ---------------------------------------------------------------------------

#[derive(Clone, Serialize)]
struct LogLine {
    seq: u64,
    text: String,
}

#[derive(Clone, Serialize)]
struct TrainStatus {
    /// idle | running | succeeded | failed
    state: String,
    step: String,
    progress: u8,
    command: Option<String>,
    product: Option<String>,
    error: Option<String>,
    started_at: Option<String>,
    finished_at: Option<String>,
    log: Vec<LogLine>,
    last_seq: u64,
}

impl Default for TrainStatus {
    fn default() -> Self {
        TrainStatus {
            state: "idle".into(),
            step: "尚未開始".into(),
            progress: 0,
            command: None,
            product: None,
            error: None,
            started_at: None,
            finished_at: None,
            log: Vec::new(),
            last_seq: 0,
        }
    }
}

struct AppState {
    layout: Layout,
    hardware: HardwareInfo,
    train: Mutex<TrainStatus>,
    /// 使用者按了「取消訓練」；訓練迴圈看到後會終止子進程
    cancel_requested: AtomicBool,
    cancel_notify: Notify,
    log_buf: Mutex<VecDeque<LogLine>>,
    next_seq: Mutex<u64>,
    /// 上一條已記錄的進度列 key（epoch + 百分比十位數），用來節流 tqdm 刷屏
    last_progress_key: Mutex<String>,
}

type Shared = Arc<AppState>;

fn now_stamp() -> String {
    chrono::Local::now().format("%Y%m%d-%H%M%S").to_string()
}

fn now_text() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

/// 剝掉 ANSI 顏色/控制碼（Ultralytics 輸出帶顏色碼，進 log 容器只會變亂碼）
fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            // ESC [ ... 結尾字母，或 ESC 後單一字元
            match chars.next() {
                Some('[') => {
                    for c2 in chars.by_ref() {
                        if ('\u{40}'..='\u{7e}').contains(&c2) {
                            break;
                        }
                    }
                }
                _ => {}
            }
        } else if c != '\r' {
            out.push(c);
        }
    }
    out
}

/// 進度列（tqdm）每個 iteration 都刷一行，會把 log 容器淹沒；
/// 同一 epoch 內只留每 10% 的一條，100% 必留。回傳 Some(key) 表示這是進度列。
fn progress_key(line: &str) -> Option<String> {
    if !line.contains("it/s") || !line.contains('%') {
        return None;
    }
    let pct: u32 = line
        .split('%')
        .next()?
        .rsplit(|c: char| !c.is_ascii_digit())
        .next()?
        .parse()
        .ok()?;
    let epoch = line.split_whitespace().next().unwrap_or("");
    Some(format!("{epoch}|{}", pct / 10))
}

fn push_log(state: &Shared, text: impl Into<String>) {
    let text = strip_ansi(&text.into());
    if let Some(key) = progress_key(&text) {
        let mut last = state.last_progress_key.lock().unwrap();
        if *last == key && !text.contains("100%") {
            return; // 同一進度區間的刷屏列，跳過（進度條本身照常更新）
        }
        *last = key;
    }
    // 同步印到前台命令視窗，方便直接看
    println!("{text}");
    let seq = {
        let mut n = state.next_seq.lock().unwrap();
        *n += 1;
        *n
    };
    let mut buf = state.log_buf.lock().unwrap();
    buf.push_back(LogLine { seq, text });
    while buf.len() > MAX_LOG_LINES {
        buf.pop_front();
    }
}

fn set_step(state: &Shared, step: &str, progress: u8) {
    let mut t = state.train.lock().unwrap();
    t.step = step.to_string();
    t.progress = progress.min(100);
}

// ---------------------------------------------------------------------------
// 小工具
// ---------------------------------------------------------------------------

fn err(status: StatusCode, msg: impl Into<String>) -> Response {
    (status, Json(serde_json::json!({ "error": msg.into() }))).into_response()
}

fn ok_json(v: serde_json::Value) -> Response {
    Json(v).into_response()
}

/// id 必須是單一檔名，擋掉 ../ 之類的路徑穿越
fn safe_id(id: &str) -> Option<String> {
    let p = Path::new(id);
    let mut comps = p.components();
    match (comps.next(), comps.next()) {
        (Some(Component::Normal(c)), None) => Some(c.to_string_lossy().into_owned()),
        _ => None,
    }
}

fn sanitize_name(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    cleaned.trim_matches(|c| c == '.' || c == ' ').to_string()
}

fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut size = bytes as f64;
    let mut unit = 0;
    while size >= 1024.0 && unit < UNITS.len() - 1 {
        size /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{size:.1} {}", UNITS[unit])
    }
}

#[derive(Serialize)]
struct FileItem {
    id: String,   // 完整檔名（含副檔名），API 操作用
    name: String, // 顯示名（不含副檔名）
    size: String,
    size_bytes: u64,
    modified: String,
}

fn display_stem(file_name: &str) -> String {
    let lower = file_name.to_lowercase();
    for ext in [".tar.gz", ".tgz", ".zip", ".pt", ".yaml", ".yml"] {
        if lower.ends_with(ext) {
            return file_name[..file_name.len() - ext.len()].to_string();
        }
    }
    // 只剝已知副檔名，自訂名稱裡的點（例如 my.model.v2）保留
    file_name.to_string()
}

fn list_files(dir: &Path) -> Vec<FileItem> {
    let mut items: Vec<(std::time::SystemTime, FileItem)> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let file_name = entry.file_name().to_string_lossy().into_owned();
            if file_name.ends_with(".part") || file_name.starts_with('.') {
                continue;
            }
            let meta = entry.metadata().ok();
            let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
            let modified_time = meta
                .as_ref()
                .and_then(|m| m.modified().ok())
                .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
            let modified: chrono::DateTime<chrono::Local> = modified_time.into();
            items.push((
                modified_time,
                FileItem {
                    name: display_stem(&file_name),
                    id: file_name,
                    size: human_size(size),
                    size_bytes: size,
                    modified: modified.format("%Y-%m-%d %H:%M:%S").to_string(),
                },
            ));
        }
    }
    items.sort_by(|a, b| b.0.cmp(&a.0));
    items.into_iter().map(|(_, item)| item).collect()
}

fn percent_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

// ---------------------------------------------------------------------------
// API：資源列表 / 上傳 / 刪除 / 下載
// ---------------------------------------------------------------------------

async fn api_resources(State(state): State<Shared>) -> Response {
    ok_json(serde_json::json!({
        "datasets": list_files(&state.layout.datasets),
        "base_models": list_files(&state.layout.base_models),
        "products": list_files(&state.layout.products),
        "root": state.layout.root.display().to_string(),
    }))
}

/// 把 multipart 的 file 欄位串流寫到暫存檔，回傳 (暫存路徑, 原始檔名, 其他文字欄位)
async fn receive_upload(
    mut multipart: Multipart,
    dest_dir: &Path,
) -> Result<(PathBuf, String, Vec<(String, String)>), Response> {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let part_path = dest_dir.join(format!(".upload-{}-{unique}.part", std::process::id()));
    let mut original_name = String::new();
    let mut fields: Vec<(String, String)> = Vec::new();
    let mut got_file = false;

    while let Some(mut field) = multipart
        .next_field()
        .await
        .map_err(|e| err(StatusCode::BAD_REQUEST, format!("上傳資料解析失敗：{e}")))?
    {
        let field_name = field.name().unwrap_or("").to_string();
        if field_name == "file" {
            original_name = field.file_name().unwrap_or("").to_string();
            let mut file = fs::File::create(&part_path).await.map_err(|e| {
                err(StatusCode::INTERNAL_SERVER_ERROR, format!("無法建立檔案：{e}"))
            })?;
            while let Some(chunk) = field.chunk().await.map_err(|e| {
                err(StatusCode::BAD_REQUEST, format!("上傳中斷：{e}"))
            })? {
                file.write_all(&chunk).await.map_err(|e| {
                    err(StatusCode::INTERNAL_SERVER_ERROR, format!("寫入失敗：{e}"))
                })?;
            }
            file.flush().await.ok();
            got_file = true;
        } else {
            let text = field.text().await.unwrap_or_default();
            fields.push((field_name, text));
        }
    }

    if !got_file {
        let _ = fs::remove_file(&part_path).await;
        return Err(err(StatusCode::BAD_REQUEST, "沒有收到檔案"));
    }
    Ok((part_path, original_name, fields))
}

async fn upload_dataset(State(state): State<Shared>, multipart: Multipart) -> Response {
    let (part_path, original_name, _) =
        match receive_upload(multipart, &state.layout.datasets).await {
            Ok(v) => v,
            Err(resp) => return resp,
        };

    let lower = original_name.to_lowercase();
    let ext = if lower.ends_with(".tar.gz") {
        "tar.gz"
    } else if lower.ends_with(".tgz") {
        "tgz"
    } else if lower.ends_with(".zip") {
        "zip"
    } else {
        let _ = fs::remove_file(&part_path).await;
        return err(
            StatusCode::BAD_REQUEST,
            "資料集只接受 .zip / .tar.gz / .tgz 壓縮包（Roboflow 匯出 YOLO 格式就是 zip）",
        );
    };

    // 儲存檔名 = 上傳時間，不用原始檔名；同秒重複上傳自動加序號
    let stamp = now_stamp();
    let mut file_name = format!("{stamp}.{ext}");
    let mut n = 2;
    while state.layout.datasets.join(&file_name).exists() {
        file_name = format!("{stamp}-{n}.{ext}");
        n += 1;
    }
    let dest = state.layout.datasets.join(&file_name);
    if let Err(e) = fs::rename(&part_path, &dest).await {
        let _ = fs::remove_file(&part_path).await;
        return err(StatusCode::INTERNAL_SERVER_ERROR, format!("儲存失敗：{e}"));
    }
    println!("[上傳] 資料集 {original_name} -> datasets/{file_name}");
    ok_json(serde_json::json!({ "id": file_name, "name": display_stem(&file_name) }))
}

async fn upload_base_model(State(state): State<Shared>, multipart: Multipart) -> Response {
    let (part_path, original_name, fields) =
        match receive_upload(multipart, &state.layout.base_models).await {
            Ok(v) => v,
            Err(resp) => return resp,
        };

    let lower = original_name.to_lowercase();
    let ext = if lower.ends_with(".pt") {
        "pt"
    } else if lower.ends_with(".yaml") {
        "yaml"
    } else if lower.ends_with(".yml") {
        "yml"
    } else {
        let _ = fs::remove_file(&part_path).await;
        return err(
            StatusCode::BAD_REQUEST,
            "基底模型只接受 .pt（權重）或 .yaml/.yml（模型結構）",
        );
    };

    // 自訂名稱；沒填就用原始檔名（去副檔名）
    let custom = fields
        .iter()
        .find(|(k, _)| k == "name")
        .map(|(_, v)| v.clone())
        .unwrap_or_default();
    let base = if custom.trim().is_empty() {
        display_stem(&original_name)
    } else {
        display_stem(custom.trim())
    };
    let name = sanitize_name(&base);
    if name.is_empty() {
        let _ = fs::remove_file(&part_path).await;
        return err(StatusCode::BAD_REQUEST, "模型名稱不能是空的");
    }

    let file_name = format!("{name}.{ext}");
    let dest = state.layout.base_models.join(&file_name);
    if dest.exists() {
        let _ = fs::remove_file(&part_path).await;
        return err(
            StatusCode::CONFLICT,
            format!("已經有叫「{name}」的基底模型了，換個名字或先刪除舊的"),
        );
    }
    if let Err(e) = fs::rename(&part_path, &dest).await {
        let _ = fs::remove_file(&part_path).await;
        return err(StatusCode::INTERNAL_SERVER_ERROR, format!("儲存失敗：{e}"));
    }
    println!("[上傳] 基底模型 {original_name} -> base-models/{file_name}");
    ok_json(serde_json::json!({ "id": file_name, "name": name }))
}

async fn delete_file(state: &Shared, dir: &Path, id: &str, block_while_training: bool) -> Response {
    if block_while_training && state.train.lock().unwrap().state == "running" {
        return err(StatusCode::CONFLICT, "訓練進行中，先不要刪除資料集或基底模型");
    }
    let Some(id) = safe_id(id) else {
        return err(StatusCode::BAD_REQUEST, "檔名不合法");
    };
    let path = dir.join(&id);
    if !path.is_file() {
        return err(StatusCode::NOT_FOUND, "找不到這個檔案");
    }
    match fs::remove_file(&path).await {
        Ok(()) => {
            println!("[刪除] {}", path.display());
            ok_json(serde_json::json!({ "deleted": id }))
        }
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, format!("刪除失敗：{e}")),
    }
}

async fn delete_dataset(State(state): State<Shared>, AxumPath(id): AxumPath<String>) -> Response {
    delete_file(&state, &state.layout.datasets.clone(), &id, true).await
}

async fn delete_base_model(State(state): State<Shared>, AxumPath(id): AxumPath<String>) -> Response {
    delete_file(&state, &state.layout.base_models.clone(), &id, true).await
}

async fn delete_product(State(state): State<Shared>, AxumPath(id): AxumPath<String>) -> Response {
    delete_file(&state, &state.layout.products.clone(), &id, false).await
}

async fn download_product(State(state): State<Shared>, AxumPath(id): AxumPath<String>) -> Response {
    let Some(id) = safe_id(&id) else {
        return err(StatusCode::BAD_REQUEST, "檔名不合法");
    };
    let path = state.layout.products.join(&id);
    let file = match fs::File::open(&path).await {
        Ok(f) => f,
        Err(_) => return err(StatusCode::NOT_FOUND, "找不到這個成品"),
    };
    let len = file.metadata().await.map(|m| m.len()).unwrap_or(0);
    // filename= 只能放 ASCII（中文檔名要靠 filename*=UTF-8'' 傳）
    let ascii_name: String = id
        .chars()
        .map(|c| {
            if c.is_ascii_graphic() && c != '"' {
                c
            } else {
                '_'
            }
        })
        .collect();
    match Response::builder()
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(header::CONTENT_LENGTH, len)
        .header(
            header::CONTENT_DISPOSITION,
            format!(
                "attachment; filename=\"{ascii_name}\"; filename*=UTF-8''{}",
                percent_encode(&id)
            ),
        )
        .body(Body::from_stream(ReaderStream::new(file)))
    {
        Ok(resp) => resp,
        Err(e) => err(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("建立下載回應失敗：{e}"),
        ),
    }
}


// ---------------------------------------------------------------------------
// 硬體偵測與參數上限運算（啟動時算一次，搬到任何電腦都自動重算）
// ---------------------------------------------------------------------------

#[derive(Clone, Serialize)]
struct GpuInfo {
    index: u32,
    name: String,
    vram_total_mb: u64,
    vram_free_mb: u64,
}

#[derive(Clone, Serialize)]
struct DeviceOption {
    /// 傳給 yolo 的 device 值："0"、"0,1"、"cpu"
    value: String,
    label: String,
    /// 可用記憶體預算（MB）：GPU 用可用 VRAM，CPU 用可用 RAM 的一部分
    budget_mb: u64,
}

#[derive(Clone, Serialize)]
struct HardwareInfo {
    gpus: Vec<GpuInfo>,
    ram_total_mb: u64,
    ram_available_mb: u64,
    cpu_cores: usize,
    devices: Vec<DeviceOption>,
    /// 每張圖的啟動值記憶體估算係數（MB / pixel），batch 上限 = 預算 / (imgsz^2 * 係數)
    per_pixel_mb: f64,
    /// 固定開銷估算（MB）：CUDA context + 模型/梯度/最佳化器，前端再依基底模型大小加成
    base_overhead_mb: u64,
    epochs_max: u32,
    note: String,
}

/// 用 nvidia-smi 偵測 NVIDIA GPU；沒有驅動或非 NVIDIA 就回空清單
fn detect_gpus() -> Vec<GpuInfo> {
    let output = std::process::Command::new("nvidia-smi")
        .args([
            "--query-gpu=index,name,memory.total,memory.free",
            "--format=csv,noheader,nounits",
        ])
        .output();
    let Ok(output) = output else { return Vec::new() };
    if !output.status.success() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut gpus = Vec::new();
    for line in text.lines() {
        let parts: Vec<&str> = line.split(',').map(|p| p.trim()).collect();
        if parts.len() < 4 {
            continue;
        }
        let (Ok(index), Ok(total), Ok(free)) = (
            parts[0].parse::<u32>(),
            parts[2].parse::<u64>(),
            parts[3].parse::<u64>(),
        ) else {
            continue;
        };
        gpus.push(GpuInfo {
            index,
            name: parts[1].to_string(),
            vram_total_mb: total,
            vram_free_mb: free,
        });
    }
    gpus
}

fn detect_hardware() -> HardwareInfo {
    let gpus = detect_gpus();
    let mut sys = sysinfo::System::new();
    sys.refresh_memory();
    let ram_total_mb = sys.total_memory() / 1024 / 1024;
    let ram_available_mb = sys.available_memory() / 1024 / 1024;
    let cpu_cores = sysinfo::System::physical_core_count().unwrap_or(0);

    let mut devices: Vec<DeviceOption> = Vec::new();
    for gpu in &gpus {
        // 預算 = 可用 VRAM 的 88%，留安全邊際給碎片與其他程式
        devices.push(DeviceOption {
            value: gpu.index.to_string(),
            label: format!(
                "GPU {} · {}（VRAM {:.1} GB，可用 {:.1} GB）",
                gpu.index,
                gpu.name,
                gpu.vram_total_mb as f64 / 1024.0,
                gpu.vram_free_mb as f64 / 1024.0
            ),
            budget_mb: (gpu.vram_free_mb as f64 * 0.88) as u64,
        });
    }
    if gpus.len() > 1 {
        let all: Vec<String> = gpus.iter().map(|g| g.index.to_string()).collect();
        let budget: u64 = gpus
            .iter()
            .map(|g| (g.vram_free_mb as f64 * 0.82) as u64)
            .sum();
        devices.push(DeviceOption {
            value: all.join(","),
            label: format!("全部 {} 張 GPU 一起訓練", gpus.len()),
            budget_mb: budget,
        });
    }
    devices.push(DeviceOption {
        value: "cpu".into(),
        label: format!(
            "CPU（RAM {:.1} GB，可用 {:.1} GB）",
            ram_total_mb as f64 / 1024.0,
            ram_available_mb as f64 / 1024.0
        ),
        // CPU 訓練預算取可用 RAM 的 50%，避免把系統拖垮
        budget_mb: ram_available_mb / 2,
    });

    let note = if gpus.is_empty() {
        "沒偵測到 NVIDIA GPU（nvidia-smi 不可用），上限以 CPU/RAM 估算；若這台有獨顯，請確認驅動與 nvidia-smi 在 PATH 裡".to_string()
    } else {
        "上限依啟動當下的可用 VRAM 估算，實際用量還看模型大小與資料集；估算保留了安全邊際".to_string()
    };

    HardwareInfo {
        gpus,
        ram_total_mb,
        ram_available_mb,
        cpu_cores,
        devices,
        // 經驗係數：imgsz=640 時每張圖約 450MB 啟動值/梯度記憶體
        per_pixel_mb: 0.0011,
        base_overhead_mb: 1200,
        epochs_max: 10000,
        note,
    }
}

async fn api_hardware(State(state): State<Shared>) -> Response {
    Json(state.hardware.clone()).into_response()
}

// ---------------------------------------------------------------------------
// API：訓練
// ---------------------------------------------------------------------------

fn default_epochs() -> u32 {
    30
}
fn default_batch() -> i32 {
    8
}
fn default_imgsz() -> u32 {
    640
}
fn default_device() -> String {
    "0".into()
}

#[derive(Deserialize)]
struct TrainRequest {
    dataset: String,
    base_model: String,
    #[serde(default = "default_epochs")]
    epochs: u32,
    #[serde(default = "default_batch")]
    batch: i32,
    #[serde(default = "default_imgsz")]
    imgsz: u32,
    #[serde(default = "default_device")]
    device: String,
}

#[derive(Deserialize)]
struct StatusQuery {
    since: Option<u64>,
}

async fn train_status(State(state): State<Shared>, Query(q): Query<StatusQuery>) -> Response {
    let since = q.since.unwrap_or(0);
    let mut status = state.train.lock().unwrap().clone();
    let buf = state.log_buf.lock().unwrap();
    status.log = buf.iter().filter(|l| l.seq > since).cloned().collect();
    status.last_seq = buf.back().map(|l| l.seq).unwrap_or(since);
    Json(status).into_response()
}

async fn cancel_train(State(state): State<Shared>) -> Response {
    if state.train.lock().unwrap().state != "running" {
        return err(StatusCode::CONFLICT, "目前沒有訓練在進行");
    }
    state.cancel_requested.store(true, Ordering::SeqCst);
    state.cancel_notify.notify_waiters();
    push_log(&state, "[取消] 收到取消請求，正在終止訓練進程…");
    ok_json(serde_json::json!({ "cancelling": true }))
}

async fn start_train(State(state): State<Shared>, Json(req): Json<TrainRequest>) -> Response {
    // 參數檢查
    let (Some(dataset_id), Some(base_id)) = (safe_id(&req.dataset), safe_id(&req.base_model))
    else {
        return err(StatusCode::BAD_REQUEST, "資料集或基底模型名稱不合法");
    };
    if !(1..=10000).contains(&req.epochs) {
        return err(StatusCode::BAD_REQUEST, "epochs 必須在 1 到 10000 之間");
    }
    if req.batch == 0 || req.batch < -1 || req.batch > 1024 {
        return err(StatusCode::BAD_REQUEST, "batch 必須是 -1（自動）或 1 到 1024");
    }
    if !(32..=8192).contains(&req.imgsz) {
        return err(StatusCode::BAD_REQUEST, "imgsz 必須在 32 到 8192 之間");
    }
    let device = req.device.trim().to_string();
    let device_ok = device == "cpu"
        || device == "mps"
        || (!device.is_empty()
            && device
                .split(',')
                .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit())));
    if !device_ok {
        return err(
            StatusCode::BAD_REQUEST,
            "device 只能是 cpu、mps、或 GPU 編號（例如 0 或 0,1）",
        );
    }

    let dataset_path = state.layout.datasets.join(&dataset_id);
    let base_path = state.layout.base_models.join(&base_id);
    if !dataset_path.is_file() {
        return err(StatusCode::NOT_FOUND, "找不到選擇的資料集");
    }
    if !base_path.is_file() {
        return err(StatusCode::NOT_FOUND, "找不到選擇的基底模型");
    }

    // 鎖定狀態：狀態變數 + 鎖檔，避免同時有第二個訓練請求
    {
        let mut t = state.train.lock().unwrap();
        if t.state == "running" {
            return err(StatusCode::CONFLICT, "已經有訓練在進行中，等它完成再送新的");
        }
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&state.layout.lock_file)
        {
            Ok(mut f) => {
                use std::io::Write;
                let _ = writeln!(f, "pid={} started={}", std::process::id(), now_text());
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                return err(
                    StatusCode::CONFLICT,
                    format!(
                        "訓練鎖檔已存在（{}）。若確定沒有訓練在跑（例如上次程式被強制關閉），手動刪除該檔案後再試",
                        state.layout.lock_file.display()
                    ),
                );
            }
            Err(e) => {
                return err(StatusCode::INTERNAL_SERVER_ERROR, format!("建立訓練鎖失敗：{e}"));
            }
        }
        state.cancel_requested.store(false, Ordering::SeqCst);
        *t = TrainStatus {
            state: "running".into(),
            step: "準備中".into(),
            progress: 1,
            started_at: Some(now_text()),
            ..TrainStatus::default()
        };
    }
    {
        let mut buf = state.log_buf.lock().unwrap();
        buf.clear();
        state.last_progress_key.lock().unwrap().clear();
    }

    let job = TrainJob {
        dataset_id,
        base_id,
        dataset_path,
        base_path,
        epochs: req.epochs,
        batch: req.batch,
        imgsz: req.imgsz.div_ceil(32) * 32,
        device,
    };
    let state_clone = state.clone();
    tokio::spawn(async move {
        let result = run_training(&state_clone, job).await;
        // 無論成功失敗都釋放鎖
        let _ = std::fs::remove_file(&state_clone.layout.lock_file);
        let mut t = state_clone.train.lock().unwrap();
        t.finished_at = Some(now_text());
        match result {
            Ok(product) => {
                t.state = "succeeded".into();
                t.step = "訓練完成".into();
                t.progress = 100;
                t.product = Some(product);
            }
            Err(msg) => {
                if state_clone.cancel_requested.load(Ordering::SeqCst) {
                    t.state = "cancelled".into();
                    t.step = "訓練已取消".into();
                } else {
                    t.state = "failed".into();
                    t.step = "訓練失敗".into();
                }
                t.error = Some(msg);
            }
        }
    });

    ok_json(serde_json::json!({ "started": true }))
}

struct TrainJob {
    dataset_id: String,
    base_id: String,
    dataset_path: PathBuf,
    base_path: PathBuf,
    epochs: u32,
    batch: i32,
    imgsz: u32,
    device: String,
}

async fn run_training(state: &Shared, job: TrainJob) -> Result<String, String> {
    let run_name = format!("train-{}", now_stamp());
    let extract_dir = state.layout.tmp.join(&run_name);
    let result = run_training_inner(state, &job, &run_name, &extract_dir).await;
    // 清掉解壓縮的臨時資料夾（runs/ 的訓練輸出保留）
    if extract_dir.exists() {
        let _ = fs::remove_dir_all(&extract_dir).await;
    }
    if let Err(msg) = &result {
        push_log(state, format!("[錯誤] {msg}"));
    }
    result
}

async fn run_training_inner(
    state: &Shared,
    job: &TrainJob,
    run_name: &str,
    extract_dir: &Path,
) -> Result<String, String> {
    push_log(
        state,
        format!(
            "[開始] 資料集={} 基底模型={} epochs={} batch={} imgsz={} device={}",
            job.dataset_id, job.base_id, job.epochs, job.batch, job.imgsz, job.device
        ),
    );

    // 步驟 1：解壓縮到 tmp
    set_step(state, "解壓縮資料集", 5);
    push_log(state, format!("[步驟] 解壓縮到 {}", extract_dir.display()));
    let archive = job.dataset_path.clone();
    let dest = extract_dir.to_path_buf();
    tokio::task::spawn_blocking(move || extract_archive(&archive, &dest))
        .await
        .map_err(|e| format!("解壓縮工作異常：{e}"))?
        .map_err(|e| format!("解壓縮失敗：{e}"))?;

    // 步驟 2：找 data.yaml 並修正路徑
    set_step(state, "檢查 data.yaml", 12);
    let extract_owned = extract_dir.to_path_buf();
    let data_yaml = tokio::task::spawn_blocking(move || prepare_data_yaml(&extract_owned))
        .await
        .map_err(|e| format!("檢查 data.yaml 工作異常：{e}"))??;
    push_log(state, format!("[步驟] 使用 data.yaml：{}", data_yaml.display()));

    // 步驟 3：組指令並啟動訓練進程
    set_step(state, "啟動訓練", 18);
    let display_cmd = format!(
        "yolo detect train data={} model={} epochs={} batch={} imgsz={} device={} project={} name={}",
        data_yaml.display(),
        job.base_path.display(),
        job.epochs,
        job.batch,
        job.imgsz,
        job.device,
        state.layout.runs.display(),
        run_name
    );
    {
        let mut t = state.train.lock().unwrap();
        t.command = Some(display_cmd.clone());
    }
    push_log(state, format!("[指令] {display_cmd}"));

    if state.cancel_requested.load(Ordering::SeqCst) {
        return Err("訓練已被使用者取消".into());
    }
    let mut cmd = build_yolo_command(state, job, &data_yaml, run_name)?;
    cmd.stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(Stdio::null())
        .env("PYTHONUNBUFFERED", "1")
        // Ultralytics 的進度條在非終端會刷大量控制碼，關掉 tqdm 讓 log 乾淨
        .env("TQDM_DISABLE", "1")
        .env("NO_COLOR", "1")
        .env("TERM", "dumb")
        // 主進程結束（Ctrl+C 或被關閉）時一起終止訓練子進程，不留孤兒程序佔 GPU
        .kill_on_drop(true);
    // Unix 上讓訓練進程自成一個 process group，取消時才能整棵樹一起終止
    // （dataloader workers 是子進程，只殺主進程會留下孤兒握著檔案與 pipe）
    #[cfg(unix)]
    cmd.process_group(0);
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("無法啟動訓練進程：{e}。請確認已安裝 ultralytics（pip install ultralytics）且 yolo 或 python 在 PATH 裡"))?;

    set_step(state, "訓練中", 20);

    // 同時讀 stdout / stderr，逐行送進 log 容器並解析 epoch 進度
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let s1 = state.clone();
    let epochs = job.epochs;
    let mut out_task = tokio::spawn(async move {
        let mut lines = BufReader::new(stdout).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            report_epoch_progress(&s1, &line, epochs);
            push_log(&s1, line);
        }
    });
    let s2 = state.clone();
    let mut err_task = tokio::spawn(async move {
        let mut lines = BufReader::new(stderr).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            report_epoch_progress(&s2, &line, epochs);
            push_log(&s2, line);
        }
    });

    // 等待訓練結束；使用者按取消就終止子進程（notify_waiters 可能在等待前就觸發，
    // 所以先註冊 notified 再檢查旗標，避免漏掉取消訊號）
    let mut failure: Option<String> = None;
    let cancelled = loop {
        let notified = state.cancel_notify.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        if state.cancel_requested.load(Ordering::SeqCst) {
            break true;
        }
        tokio::select! {
            status = child.wait() => {
                match status {
                    Ok(status) if !status.success() => {
                        failure = Some(format!(
                            "訓練進程以 {status} 結束，請看上方 log 的錯誤訊息"
                        ));
                    }
                    Err(e) => failure = Some(format!("等待訓練進程失敗：{e}")),
                    _ => {}
                }
                break false;
            }
            _ = notified => {
                if state.cancel_requested.load(Ordering::SeqCst) {
                    break true;
                }
            }
        }
    };
    if cancelled {
        // 終止整棵進程樹：Windows 用 taskkill /T，Unix 殺整個 process group
        if let Some(pid) = child.id() {
            #[cfg(windows)]
            {
                let _ = Command::new("taskkill")
                    .args(["/PID", &pid.to_string(), "/T", "/F"])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .await;
            }
            #[cfg(unix)]
            {
                let _ = Command::new("kill")
                    .args(["-s", "KILL", "--", &format!("-{pid}")])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .await;
            }
        }
        let _ = child.kill().await;
        let _ = child.wait().await;
    }
    // 等 log 讀完再往下，錯誤訊息的尾巴才不會漏掉；但子進程的孫程序
    // （例如 dataloader workers）可能還握著 stdout pipe 不放，取消後若一直等
    // 就會卡住，所以最多等 2 秒，逾時直接放棄讀取
    for task in [&mut out_task, &mut err_task] {
        if tokio::time::timeout(std::time::Duration::from_secs(2), &mut *task)
            .await
            .is_err()
        {
            task.abort();
        }
    }
    if cancelled {
        return Err("訓練已被使用者取消".into());
    }
    if let Some(msg) = failure {
        return Err(msg);
    }

    // 步驟 4：收集成品 best.pt
    set_step(state, "收集訓練成品", 95);
    let run_dir = state.layout.runs.join(run_name);
    let weights = find_weights(&run_dir).ok_or_else(|| {
        format!(
            "訓練結束但找不到 best.pt（預期在 {} 底下）",
            run_dir.display()
        )
    })?;
    let product_name = format!(
        "{}__{}__{}.pt",
        display_stem(&job.dataset_id),
        display_stem(&job.base_id),
        now_stamp()
    );
    let product_path = state.layout.products.join(&product_name);
    fs::copy(&weights, &product_path)
        .await
        .map_err(|e| format!("複製成品失敗：{e}"))?;
    push_log(
        state,
        format!("[完成] 成品已存到 products/{product_name}（來源：{}）", weights.display()),
    );
    Ok(product_name)
}

/// 解析 Ultralytics 每個 epoch 的輸出列（例如 "  3/30  1.2G  ..."）更新進度條
fn report_epoch_progress(state: &Shared, line: &str, total_epochs: u32) {
    for token in line.split_whitespace().take(3) {
        if let Some((cur, total)) = token.split_once('/') {
            if let (Ok(cur), Ok(total)) = (cur.parse::<u32>(), total.parse::<u32>()) {
                if total == total_epochs && cur >= 1 && cur <= total {
                    // 訓練階段佔進度條 20% ~ 90%
                    let pct = 20 + (70.0 * cur as f64 / total as f64) as u8;
                    set_step(state, &format!("訓練中（epoch {cur}/{total}）"), pct);
                    return;
                }
            }
        }
    }
}

fn find_weights(run_dir: &Path) -> Option<PathBuf> {
    let best = run_dir.join("weights").join("best.pt");
    if best.is_file() {
        return Some(best);
    }
    // 退而求其次：遞迴找 best.pt，再找 last.pt
    fn walk(dir: &Path, target: &str, depth: usize) -> Option<PathBuf> {
        if depth > 4 {
            return None;
        }
        for entry in std::fs::read_dir(dir).ok()?.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if let Some(found) = walk(&path, target, depth + 1) {
                    return Some(found);
                }
            } else if path.file_name() == Some(OsStr::new(target)) {
                return Some(path);
            }
        }
        None
    }
    walk(run_dir, "best.pt", 0).or_else(|| walk(run_dir, "last.pt", 0))
}

/// 在 PATH 裡找執行檔（Windows 會補 .exe）
fn find_in_path(name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
        if cfg!(windows) {
            let exe = dir.join(format!("{name}.exe"));
            if exe.is_file() {
                return Some(exe);
            }
        }
    }
    None
}

/// 在 PATH 裡找真的 Python，跳過 Windows 的 Microsoft Store stub
/// （%LOCALAPPDATA%\Microsoft\WindowsApps\python.exe 之類，跑了只會開商店）
fn find_python() -> Option<PathBuf> {
    let names: &[&str] = if cfg!(windows) {
        &["python", "python3"]
    } else {
        &["python3", "python"]
    };
    let path_var = std::env::var_os("PATH")?;
    for name in names {
        for dir in std::env::split_paths(&path_var) {
            if dir
                .to_string_lossy()
                .to_lowercase()
                .contains("windowsapps")
            {
                continue;
            }
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
            if cfg!(windows) {
                let exe = dir.join(format!("{name}.exe"));
                if exe.is_file() {
                    return Some(exe);
                }
            }
        }
    }
    None
}

/// 組訓練指令：
/// 1. 環境變數 YUE_MODEL_TOOL_YOLO 指定路徑優先
/// 2. PATH 裡有 yolo 就用 `yolo detect train ...`（ultralytics 的 CLI）
/// 3. 沒有 yolo 就退回 python，用 Ultralytics Python API 做同一件事
fn build_yolo_command(
    state: &Shared,
    job: &TrainJob,
    data_yaml: &Path,
    run_name: &str,
) -> Result<Command, String> {
    let args: Vec<String> = vec![
        format!("data={}", data_yaml.display()),
        format!("model={}", job.base_path.display()),
        format!("epochs={}", job.epochs),
        format!("batch={}", job.batch),
        format!("imgsz={}", job.imgsz),
        format!("device={}", job.device),
        format!("project={}", state.layout.runs.display()),
        format!("name={run_name}"),
        "exist_ok=True".into(),
    ];

    if let Some(yolo) = std::env::var_os("YUE_MODEL_TOOL_YOLO").filter(|v| !v.is_empty()) {
        push_log(state, format!("[指令] 使用指定的 yolo：{}", Path::new(&yolo).display()));
        let mut cmd = Command::new(yolo);
        cmd.args(["detect", "train"]).args(&args);
        return Ok(cmd);
    }
    if let Some(yolo) = find_in_path("yolo") {
        push_log(state, format!("[指令] 使用 PATH 裡的 yolo：{}", yolo.display()));
        let mut cmd = Command::new(yolo);
        cmd.args(["detect", "train"]).args(&args);
        return Ok(cmd);
    }

    // 退回 Python API（Windows 上 python3 常是 Microsoft Store 的假捷徑，
    // 執行只會開商店或報錯，所以先找 python 並跳過 WindowsApps 底下的 stub）
    let python = std::env::var_os("YUE_MODEL_TOOL_PYTHON")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(find_python)
        .ok_or_else(|| {
            "找不到 yolo 指令，也找不到 python。請先安裝 ultralytics：pip install ultralytics"
                .to_string()
        })?;
    push_log(
        state,
        format!(
            "[指令] PATH 裡沒有 yolo，改用 Python API（{}）執行等效訓練",
            python.display()
        ),
    );
    // 參數全部走 sys.argv，不拼字串進程式碼，避免路徑含特殊字元出問題
    const SCRIPT: &str = "\
import sys
from ultralytics import YOLO
model, data, epochs, batch, imgsz, device, project, name = sys.argv[1:9]
if device.isdigit():
    device = int(device)
elif ',' in device:
    device = [int(x) for x in device.split(',')]
YOLO(model).train(data=data, epochs=int(epochs), batch=int(batch), imgsz=int(imgsz), device=device, project=project, name=name, exist_ok=True)
";
    let mut cmd = Command::new(python);
    cmd.arg("-c")
        .arg(SCRIPT)
        .arg(&job.base_path)
        .arg(data_yaml)
        .arg(job.epochs.to_string())
        .arg(job.batch.to_string())
        .arg(job.imgsz.to_string())
        .arg(&job.device)
        .arg(&state.layout.runs)
        .arg(run_name);
    Ok(cmd)
}

// ---------------------------------------------------------------------------
// 解壓縮與 data.yaml 處理（同步函式，跑在 spawn_blocking 裡）
// ---------------------------------------------------------------------------

fn extract_archive(archive: &Path, dest: &Path) -> io::Result<()> {
    std::fs::create_dir_all(dest)?;
    let lower = archive
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    if lower.ends_with(".zip") {
        extract_zip(archive, dest)
    } else if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
        extract_tar_gz(archive, dest)
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "不支援的壓縮格式，只接受 .zip / .tar.gz / .tgz",
        ))
    }
}

fn extract_zip(archive: &Path, dest: &Path) -> io::Result<()> {
    let file = std::fs::File::open(archive)?;
    let mut zip = zip::ZipArchive::new(file)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("zip 讀取失敗：{e}")))?;
    for i in 0..zip.len() {
        let mut entry = zip
            .by_index(i)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
        // enclosed_name 會擋掉 ../ 路徑穿越（zip slip）
        let Some(rel) = entry.enclosed_name() else {
            continue;
        };
        let out = dest.join(rel);
        if entry.is_dir() {
            std::fs::create_dir_all(&out)?;
        } else {
            if let Some(parent) = out.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut outfile = std::fs::File::create(&out)?;
            io::copy(&mut entry, &mut outfile)?;
        }
    }
    Ok(())
}

fn extract_tar_gz(archive: &Path, dest: &Path) -> io::Result<()> {
    let file = std::fs::File::open(archive)?;
    let decoder = flate2::read::GzDecoder::new(file);
    let mut tar = tar::Archive::new(decoder);
    for entry in tar.entries()? {
        let mut entry = entry?;
        let rel = entry.path()?.into_owned();
        // 擋掉絕對路徑與 ../
        if rel
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::RootDir | Component::Prefix(_)))
        {
            continue;
        }
        let out = dest.join(&rel);
        if entry.header().entry_type().is_dir() {
            std::fs::create_dir_all(&out)?;
        } else {
            if let Some(parent) = out.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut outfile = std::fs::File::create(&out)?;
            io::copy(&mut entry, &mut outfile)?;
        }
    }
    Ok(())
}

/// 找 data.yaml，把 train/val/test 改寫成絕對路徑後另存 data.yue.yaml
/// （Roboflow 匯出的相對路徑例如 ../train/images，換個解壓位置就容易找不到）
fn prepare_data_yaml(root: &Path) -> Result<PathBuf, String> {
    let yaml_path = find_data_yaml(root)
        .ok_or_else(|| "資料集裡找不到 data.yaml，請確認上傳的是 Roboflow YOLO 格式匯出包".to_string())?;
    let yaml_dir = yaml_path.parent().unwrap_or(root).to_path_buf();
    let content = std::fs::read_to_string(&yaml_path)
        .map_err(|e| format!("讀取 data.yaml 失敗：{e}"))?;

    let mut out_lines: Vec<String> = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim_start();
        let mut replaced = false;
        for key in ["train", "val", "test"] {
            if let Some(rest) = trimmed.strip_prefix(&format!("{key}:")) {
                let value = rest.trim().trim_matches(|c| c == '"' || c == '\'');
                if !value.is_empty() && !value.starts_with('[') {
                    if let Some(abs) = resolve_split_path(root, &yaml_dir, key, value) {
                        out_lines.push(format!("{key}: \"{}\"", abs.display().to_string().replace('\\', "/")));
                        replaced = true;
                    }
                }
            }
        }
        if !replaced {
            out_lines.push(line.to_string());
        }
    }

    let out_path = yaml_dir.join("data.yue.yaml");
    std::fs::write(&out_path, out_lines.join("\n") + "\n")
        .map_err(|e| format!("寫入修正後 data.yaml 失敗：{e}"))?;
    Ok(out_path)
}

fn find_data_yaml(root: &Path) -> Option<PathBuf> {
    // 廣度優先，優先拿最淺層的 data.yaml
    let mut queue: VecDeque<(PathBuf, usize)> = VecDeque::new();
    queue.push_back((root.to_path_buf(), 0));
    while let Some((dir, depth)) = queue.pop_front() {
        let candidate = dir.join("data.yaml");
        if candidate.is_file() {
            return Some(candidate);
        }
        let candidate_yml = dir.join("data.yml");
        if candidate_yml.is_file() {
            return Some(candidate_yml);
        }
        if depth < 4 {
            if let Ok(entries) = std::fs::read_dir(&dir) {
                for entry in entries.flatten() {
                    if entry.path().is_dir() {
                        queue.push_back((entry.path(), depth + 1));
                    }
                }
            }
        }
    }
    None
}

fn normalize_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn resolve_split_path(root: &Path, yaml_dir: &Path, key: &str, value: &str) -> Option<PathBuf> {
    let value_path = Path::new(value);
    if value_path.is_absolute() && value_path.exists() {
        return Some(value_path.to_path_buf());
    }
    // 依序試：相對於 data.yaml 所在目錄、上一層（Roboflow 的 ../train/images）、解壓根目錄
    let candidates = [
        normalize_path(&yaml_dir.join(value_path)),
        normalize_path(&yaml_dir.join("..").join(value_path)),
        normalize_path(&root.join(value_path)),
    ];
    for c in candidates {
        if c.exists() {
            return Some(c);
        }
    }
    // 最後手段：在解壓目錄裡找 <split>/images
    let split_names: &[&str] = match key {
        "train" => &["train"],
        "val" => &["valid", "val"],
        _ => &["test"],
    };
    fn search(dir: &Path, names: &[&str], depth: usize) -> Option<PathBuf> {
        if depth > 4 {
            return None;
        }
        for entry in std::fs::read_dir(dir).ok()?.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if names.contains(&name.as_str()) {
                let images = path.join("images");
                if images.is_dir() {
                    return Some(images);
                }
                return Some(path);
            }
            if let Some(found) = search(&path, names, depth + 1) {
                return Some(found);
            }
        }
        None
    }
    search(root, split_names, 0)
}

// ---------------------------------------------------------------------------
// 主程式：前台運行，印出網址後開始服務
// ---------------------------------------------------------------------------

#[tokio::main]
async fn main() {
    let layout = match Layout::new() {
        Ok(l) => l,
        Err(e) => {
            eprintln!("無法建立資料目錄：{e}");
            std::process::exit(1);
        }
    };
    let port: u16 = std::env::var("YUE_MODEL_TOOL_PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(DEFAULT_PORT);

    let hardware = detect_hardware();
    let state: Shared = Arc::new(AppState {
        layout,
        hardware,
        train: Mutex::new(TrainStatus::default()),
        cancel_requested: AtomicBool::new(false),
        cancel_notify: Notify::new(),
        log_buf: Mutex::new(VecDeque::new()),
        next_seq: Mutex::new(0),
        last_progress_key: Mutex::new(String::new()),
    });

    let app = Router::new()
        .route("/", get(|| async { Html(include_str!("ui.inc")) }))
        .route("/api/resources", get(api_resources))
        .route("/api/hardware", get(api_hardware))
        .route("/api/datasets", post(upload_dataset))
        .route("/api/datasets/{id}", delete(delete_dataset))
        .route("/api/base-models", post(upload_base_model))
        .route("/api/base-models/{id}", delete(delete_base_model))
        .route("/api/products/{id}", delete(delete_product))
        .route("/api/products/{id}/download", get(download_product))
        .route("/api/train", post(start_train))
        .route("/api/train/cancel", post(cancel_train))
        .route("/api/train/status", get(train_status))
        .layer(DefaultBodyLimit::disable())
        .with_state(state.clone());

    let addr = format!("127.0.0.1:{port}");
    let listener = match tokio::net::TcpListener::bind(&addr).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("無法綁定 {addr}：{e}（port 可能被占用，可用 YUE_MODEL_TOOL_PORT 換一個）");
            std::process::exit(1);
        }
    };

    println!("==============================================");
    println!(" yue-model-tool 已啟動（前台運行，Ctrl+C 結束）");
    println!(" Web UI：http://127.0.0.1:{port}");
    println!(" 資料目錄：{}", state.layout.root.display());
    for d in &state.hardware.devices {
        println!(" 裝置 {}：{}（記憶體預算 {} MB）", d.value, d.label, d.budget_mb);
    }
    println!(" {}", state.hardware.note);
    println!("==============================================");

    if let Err(e) = axum::serve(listener, app)
        .with_graceful_shutdown({
            let state = state.clone();
            async move {
                let _ = tokio::signal::ctrl_c().await;
                println!("\n收到 Ctrl+C，結束（訓練子進程會一併終止）。");
                // 清掉訓練鎖，下次啟動才不會被殘留鎖檔擋住
                let _ = std::fs::remove_file(&state.layout.lock_file);
            }
        })
        .await
    {
        eprintln!("伺服器錯誤：{e}");
        std::process::exit(1);
    }
}

// 讓未使用的 Read trait 在某些平台不報警告（tar/zip 解壓會用到 io::copy）
#[allow(dead_code)]
fn _unused(_: &dyn Read) {}
