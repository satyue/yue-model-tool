<!DOCTYPE html>
<html lang="zh-Hant">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>yue-model-tool — YOLO 模型訓練</title>
<style>
  /* Ocean Blue 配色（參考 @uiuxaadi 色票第 3 張）：
     #021024 / #052659 / #5483B3 / #7DA0CA / #C1E8FF
     Floating 樣式：導覽與內容都是脫離邊緣、留間距的浮動卡片 */
  :root{
    --abyss:#021024; --deep:#052659; --mid:#1d4476;
    --steel:#5483B3; --sky:#7DA0CA; --ice:#C1E8FF;
    --text:#eaf6ff; --muted:#9dbfdd;
    --border:rgba(125,160,202,.28);
    --panel:rgba(2,16,36,.55);
    --ok:#4ade80; --err:#fb7185; --warn:#fbbf24;
    --radius:24px;
    --shadow:0 24px 60px rgba(0,0,0,.5), 0 4px 16px rgba(0,0,0,.35);
  }
  *{box-sizing:border-box}
  html{-webkit-text-size-adjust:100%}
  body{margin:0;min-height:100vh;color:var(--text);padding:22px;
    font-family:"Segoe UI","Microsoft JhengHei","Noto Sans TC",system-ui,sans-serif;
    background:
      radial-gradient(900px 500px at 85% -10%, rgba(84,131,179,.45), transparent 60%),
      radial-gradient(700px 500px at -10% 110%, rgba(5,38,89,.8), transparent 60%),
      linear-gradient(160deg, var(--deep) 0%, var(--abyss) 55%, #010a18 100%);
    background-attachment:fixed}
  .shell{max-width:1280px;margin:0 auto;display:grid;
    grid-template-columns:252px minmax(0,1fr);gap:22px;align-items:start}

  /* ---- Floating 側邊導覽卡片 ---- */
  .sidebar{position:sticky;top:22px;border-radius:var(--radius);padding:24px 16px;
    background:linear-gradient(165deg, rgba(5,38,89,.88), rgba(2,16,36,.94));
    border:1px solid var(--border);box-shadow:var(--shadow);
    backdrop-filter:blur(14px);-webkit-backdrop-filter:blur(14px)}
  .brand{display:flex;align-items:center;gap:12px;padding:0 8px}
  .brand-mark{width:40px;height:40px;flex:none;border-radius:13px;
    background:linear-gradient(140deg,var(--steel),var(--sky));
    display:flex;align-items:center;justify-content:center;
    font-weight:800;font-size:19px;color:var(--abyss);
    box-shadow:0 8px 20px rgba(84,131,179,.5)}
  h1{font-size:19px;margin:0;line-height:1.2}
  .brand-sub{color:var(--muted);font-size:12px;margin-top:2px}
  .root-path{margin:16px 8px 0;padding:10px 12px;border-radius:12px;
    background:var(--panel);border:1px solid var(--border);
    color:var(--muted);font-size:11.5px;word-break:break-all;line-height:1.5}
  nav{display:flex;flex-direction:column;gap:6px;margin-top:18px}
  nav button{display:flex;align-items:center;gap:10px;width:100%;text-align:left;
    background:transparent;color:var(--muted);border:1px solid transparent;
    border-radius:14px;padding:12px 14px;font-size:15px;cursor:pointer;
    transition:background .18s,color .18s,transform .18s}
  nav button:hover{background:rgba(84,131,179,.18);color:var(--ice)}
  nav button.active{background:linear-gradient(90deg,var(--steel),var(--sky));
    color:#fff;font-weight:700;box-shadow:0 10px 24px rgba(84,131,179,.45)}
  nav .dot{width:8px;height:8px;border-radius:50%;background:currentColor;opacity:.65;flex:none}

  /* ---- 內容浮動卡片 ---- */
  main{min-width:0}
  .page{display:none;border-radius:var(--radius);padding:26px;
    background:linear-gradient(165deg, rgba(5,38,89,.6), rgba(2,16,36,.82));
    border:1px solid var(--border);box-shadow:var(--shadow);
    backdrop-filter:blur(14px);-webkit-backdrop-filter:blur(14px)}
  .page.active{display:block;animation:rise .25s ease}
  @keyframes rise{from{opacity:0;transform:translateY(8px)}to{opacity:1;transform:none}}
  .page h2{margin:0 0 4px;font-size:20px}
  .page .desc{color:var(--muted);font-size:13px;margin-bottom:20px}

  .subtabs{display:inline-flex;gap:4px;padding:4px;margin-bottom:18px;
    background:var(--panel);border:1px solid var(--border);border-radius:999px}
  .subtabs button{background:transparent;color:var(--muted);border:none;
    border-radius:999px;padding:8px 20px;cursor:pointer;font-size:14px;transition:.18s}
  .subtabs button.active{background:linear-gradient(90deg,var(--steel),var(--sky));
    color:#fff;font-weight:700;box-shadow:0 6px 16px rgba(84,131,179,.45)}

  .upload-box{border:1.5px dashed rgba(125,160,202,.45);border-radius:18px;
    padding:18px;display:flex;flex-wrap:wrap;gap:12px;align-items:center;
    margin-bottom:18px;background:var(--panel)}
  /* 原生檔案按鈕隱藏，改用自訂 dropzone */
  input[type=file].hidden-file{position:absolute;width:1px;height:1px;opacity:0;pointer-events:none}
  .dropzone{display:flex;align-items:center;gap:10px;cursor:pointer;flex:1 1 260px;min-width:0;
    border:1px solid var(--border);border-radius:12px;padding:11px 14px;
    background:rgba(5,38,89,.5);color:var(--muted);font-size:14px;transition:.18s}
  .dropzone:hover{border-color:var(--sky);color:var(--ice)}
  .dropzone.dragging{border-color:var(--ice);background:rgba(84,131,179,.35);color:#fff}
  .dropzone.has-file{color:var(--ice);border-style:solid;border-color:var(--steel)}
  .dropzone .pick-btn{flex:none;background:linear-gradient(90deg,var(--steel),var(--sky));
    color:#fff;font-weight:700;border-radius:9px;padding:6px 14px;font-size:13px}
  .dropzone .file-name{overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
  .upload-box input[type=text],.params input{background:rgba(2,16,36,.7);
    border:1px solid var(--border);color:var(--text);border-radius:12px;
    padding:11px 12px;font-size:14px;outline:none;transition:border-color .18s}
  .upload-box input[type=text]:focus,.params input:focus{border-color:var(--sky)}
  button.primary{background:linear-gradient(90deg,var(--steel),var(--sky));color:#fff;
    border:none;border-radius:12px;padding:11px 22px;font-size:14px;font-weight:700;
    cursor:pointer;box-shadow:0 8px 20px rgba(84,131,179,.4);transition:.18s}
  button.primary:hover:not(:disabled){filter:brightness(1.12);transform:translateY(-1px)}
  button.primary:disabled{background:rgba(84,131,179,.25);color:rgba(193,232,255,.45);
    box-shadow:none;cursor:not-allowed}
  button.ghost{background:transparent;color:var(--muted);border:1px solid var(--border);
    border-radius:9px;padding:5px 12px;cursor:pointer;font-size:13px;transition:.18s}
  button.ghost:hover{color:var(--err);border-color:var(--err)}

  .table-wrap{overflow-x:auto;border-radius:14px}
  table{width:100%;border-collapse:collapse;font-size:14px;min-width:520px}
  th,td{text-align:left;padding:11px 10px;border-bottom:1px solid rgba(125,160,202,.16)}
  th{color:var(--muted);font-weight:500;font-size:13px}
  tbody tr:hover td{background:rgba(84,131,179,.1)}
  .empty{color:var(--muted);text-align:center;padding:30px 0}
  .hint{color:var(--muted);font-size:13px;flex:1 1 100%}
  .msg{font-size:14px;margin:10px 0;min-height:20px}
  .msg.ok{color:var(--ok)} .msg.err{color:var(--err)}
  a.dl{color:var(--ice);text-decoration:none;font-weight:700}
  a.dl:hover{text-decoration:underline}

  .train-grid{display:grid;grid-template-columns:1fr 1fr;gap:18px}
  .pick h3{margin:0 0 10px;font-size:15px}
  .pick-list{border:1px solid var(--border);border-radius:16px;background:var(--panel);
    max-height:240px;overflow:auto}
  .pick-item{display:flex;gap:10px;align-items:center;padding:11px 13px;cursor:pointer;
    border-bottom:1px solid rgba(125,160,202,.14);font-size:14px;transition:background .15s}
  .pick-item:last-child{border-bottom:none}
  .pick-item:hover{background:rgba(84,131,179,.16)}
  .pick-item.sel{background:rgba(84,131,179,.38);color:#fff}
  .pick-item .meta{color:var(--muted);font-size:12px;margin-left:auto;white-space:nowrap}
  .pick-item input[type=radio]{accent-color:var(--sky)}
  .params{display:flex;flex-wrap:wrap;gap:14px;margin:18px 0;align-items:end}
  .params label{display:flex;flex-direction:column;gap:5px;font-size:13px;color:var(--muted)}
  .params input{width:112px}
  .params select{background:rgba(2,16,36,.7);border:1px solid var(--border);
    color:var(--text);border-radius:12px;padding:11px 12px;font-size:14px;
    outline:none;max-width:340px}
  .params select:focus{border-color:var(--sky)}
  .limit-hint{font-size:11.5px;color:var(--sky)}
  .hw-line{margin-top:16px;padding:11px 14px;border-radius:12px;font-size:13px;
    background:var(--panel);border:1px solid var(--border);color:var(--muted);line-height:1.6}
  .hw-line b{color:var(--ice)}
  .train-row{display:flex;gap:16px;align-items:center;flex-wrap:wrap}
  #train-btn{font-size:16px;padding:13px 36px;border-radius:14px}
  .progress-wrap{flex:1;min-width:220px}
  .progress-bar{height:16px;background:var(--panel);border:1px solid var(--border);
    border-radius:999px;overflow:hidden}
  .progress-fill{height:100%;width:0%;border-radius:999px;
    background:linear-gradient(90deg,var(--steel),var(--sky),var(--ice));
    box-shadow:0 0 14px rgba(125,160,202,.7);transition:width .5s ease}
  .progress-label{font-size:13px;color:var(--muted);margin-top:6px;
    display:flex;justify-content:space-between;gap:12px}
  .log-box{margin-top:18px;background:#010a18;border:1px solid var(--border);
    border-radius:16px;height:340px;overflow:auto;padding:14px 16px}
  .log-box pre{margin:0;font-family:Consolas,"Cascadia Mono",monospace;font-size:12.5px;
    line-height:1.55;white-space:pre-wrap;word-break:break-all;color:#cfe7ff}
  .badge{display:inline-block;padding:3px 12px;border-radius:999px;font-size:12px;
    border:1px solid var(--border);white-space:nowrap;color:var(--muted)}
  .badge.running{color:var(--warn);border-color:var(--warn)}
  .badge.succeeded{color:var(--ok);border-color:var(--ok)}
  .badge.failed{color:var(--err);border-color:var(--err)}

  /* ---- 自適應：平板 ---- */
  @media(max-width:960px){
    body{padding:16px}
    .shell{grid-template-columns:1fr;gap:16px}
    .sidebar{position:sticky;top:12px;z-index:20;padding:16px}
    .root-path{display:none}
    nav{flex-direction:row;margin-top:14px}
    nav button{justify-content:center;padding:11px 8px;font-size:14px}
    nav .dot{display:none}
  }
  /* ---- 自適應：手機 ---- */
  @media(max-width:640px){
    body{padding:12px}
    .page{padding:18px 16px;border-radius:20px}
    .sidebar{border-radius:20px;padding:14px}
    h1{font-size:17px}
    .train-grid{grid-template-columns:1fr}
    .params{display:grid;grid-template-columns:1fr 1fr}
    .params input{width:100%}
    .params select{max-width:none;width:100%}
    .upload-box{flex-direction:column;align-items:stretch}
    .upload-box input[type=text]{width:100%}
    .subtabs{display:flex}
    .subtabs button{flex:1;padding:8px 6px}
    #train-btn{width:100%}
    .progress-wrap{min-width:0;flex:1 1 100%}
    .log-box{height:260px}
    nav button{font-size:13px}
  }
</style>
</head>
<body>
<div class="shell">
  <aside class="sidebar">
    <div class="brand">
      <div class="brand-mark">Y</div>
      <div>
        <h1>yue-model-tool</h1>
        <div class="brand-sub">Roboflow → YOLO 訓練</div>
      </div>
    </div>
    <nav>
      <button data-page="resources" class="active"><span class="dot"></span>資源管理</button>
      <button data-page="train"><span class="dot"></span>執行模型訓練</button>
      <button data-page="products"><span class="dot"></span>模型成品</button>
    </nav>
    <div class="root-path">資料目錄<br><span id="root-path">…</span></div>
  </aside>

  <main>
  <section class="page active" id="page-resources">
    <h2>資源管理</h2>
    <div class="desc">上傳資料集壓縮包與 YOLO 基底模型，訓練時從這裡選。</div>
    <div class="subtabs">
      <button data-sub="datasets" class="active">資料集</button>
      <button data-sub="base">YOLO 基底模型</button>
    </div>

    <div id="sub-datasets">
      <div class="upload-box">
        <input type="file" id="dataset-file" class="hidden-file" accept=".zip,.tar.gz,.tgz">
        <label class="dropzone" for="dataset-file">
          <span class="pick-btn">選擇檔案</span>
          <span class="file-name" data-placeholder="尚未選擇，或把壓縮包拖到這裡">尚未選擇，或把壓縮包拖到這裡</span>
        </label>
        <button class="primary" id="dataset-upload">上傳資料集</button>
        <span class="hint">Roboflow 匯出的 YOLO 格式壓縮包（.zip / .tar.gz）。儲存時以「上傳時間」命名，不使用原始檔名。</span>
      </div>
      <div class="msg" id="dataset-msg"></div>
      <div id="dataset-list"></div>
    </div>

    <div id="sub-base" style="display:none">
      <div class="upload-box">
        <input type="file" id="base-file" class="hidden-file" accept=".pt,.yaml,.yml">
        <label class="dropzone" for="base-file">
          <span class="pick-btn">選擇檔案</span>
          <span class="file-name" data-placeholder="尚未選擇，或把模型拖到這裡">尚未選擇，或把模型拖到這裡</span>
        </label>
        <input type="text" id="base-name" placeholder="自訂模型名稱（可留空用原檔名）" size="26">
        <button class="primary" id="base-upload">上傳基底模型</button>
        <span class="hint">例如 yolov10n.pt、yolo11n.pt。名稱可自訂，訓練頁用這個名字選。</span>
      </div>
      <div class="msg" id="base-msg"></div>
      <div id="base-list"></div>
    </div>
  </section>

  <section class="page" id="page-train">
    <h2>執行模型訓練</h2>
    <div class="desc">選好資料集與基底模型後開始訓練，一次只跑一個。</div>
    <div class="train-grid">
      <div class="pick">
        <h3>① 選擇資料集</h3>
        <div class="pick-list" id="pick-dataset"></div>
      </div>
      <div class="pick">
        <h3>② 選擇 YOLO 基底模型</h3>
        <div class="pick-list" id="pick-base"></div>
      </div>
    </div>

    <div class="hw-line" id="hw-line">正在偵測這台電腦的硬體上限…</div>
    <div class="params">
      <label>epochs<input type="number" id="p-epochs" value="30" min="1" max="10000">
        <span class="limit-hint" id="limit-epochs"></span></label>
      <label>batch<input type="number" id="p-batch" value="8" min="-1">
        <span class="limit-hint" id="limit-batch"></span></label>
      <label>imgsz<input type="number" id="p-imgsz" value="640" min="32" step="32">
        <span class="limit-hint" id="limit-imgsz"></span></label>
      <label>device<select id="p-device"></select>
        <span class="limit-hint" id="limit-device"></span></label>
    </div>

    <div class="train-row">
      <button class="primary" id="train-btn" disabled>開始訓練</button>
      <button class="ghost" id="cancel-btn" style="display:none">取消訓練</button>
      <span class="badge" id="train-badge">閒置</span>
      <div class="progress-wrap">
        <div class="progress-bar"><div class="progress-fill" id="progress-fill"></div></div>
        <div class="progress-label"><span id="step-label">尚未開始</span><span id="progress-pct">0%</span></div>
      </div>
    </div>
    <div class="msg" id="train-msg"></div>

    <div class="log-box" id="log-box"><pre id="log-pre">（訓練進程的輸出會顯示在這裡）</pre></div>
  </section>

  <section class="page" id="page-products">
    <h2>模型成品</h2>
    <div class="desc">訓練完成的模型，點下載取得 .pt 檔。</div>
    <div class="msg" id="product-msg"></div>
    <div id="product-list"></div>
  </section>
  </main>
</div>

<script>

const $ = id => document.getElementById(id);
let resources = {datasets:[], base_models:[], products:[]};
let selDataset = null, selBase = null;
let trainState = "idle";
let lastSeq = 0, logLines = [], wasRunning = false;

async function api(url, opts){
  const r = await fetch(url, opts);
  const data = await r.json().catch(()=>({}));
  if(!r.ok) throw new Error(data.error || ("HTTP " + r.status));
  return data;
}
function setMsg(id, text, ok){
  const el = $(id); el.textContent = text || "";
  el.className = "msg " + (text ? (ok ? "ok" : "err") : "");
}
function esc(s){ return String(s).replace(/[&<>"']/g, c =>
  ({"&":"&amp;","<":"&lt;",">":"&gt;",'"':"&quot;","'":"&#39;"}[c])); }

document.querySelectorAll("nav button").forEach(btn=>{
  btn.onclick = ()=>{
    document.querySelectorAll("nav button").forEach(b=>b.classList.remove("active"));
    btn.classList.add("active");
    document.querySelectorAll(".page").forEach(p=>p.classList.remove("active"));
    $("page-"+btn.dataset.page).classList.add("active");
    refreshResources();
  };
});
document.querySelectorAll(".subtabs button").forEach(btn=>{
  btn.onclick = ()=>{
    document.querySelectorAll(".subtabs button").forEach(b=>b.classList.remove("active"));
    btn.classList.add("active");
    $("sub-datasets").style.display = btn.dataset.sub==="datasets" ? "" : "none";
    $("sub-base").style.display = btn.dataset.sub==="base" ? "" : "none";
  };
});

function fileTable(items, kind){
  if(!items.length) return '<div class="empty">目前沒有檔案</div>';
  let html = '<div class="table-wrap"><table><tr><th>名稱</th><th>大小</th><th>時間</th><th></th></tr>';
  for(const it of items){
    const dl = kind==="products"
      ? '<a class="dl" href="/api/products/'+encodeURIComponent(it.id)+'/download">下載</a>　' : "";
    html += "<tr><td>"+esc(it.name)+"</td><td>"+esc(it.size)+"</td><td>"+esc(it.modified)+"</td>"
      + '<td style="text-align:right;white-space:nowrap">'+dl
      + '<button class="ghost" data-kind="'+kind+'" data-id="'+esc(it.id)+'">刪除</button></td></tr>';
  }
  return html + "</table></div>";
}
function pickList(elId, items, selected, onPick){
  const el = $(elId);
  if(!items.length){
    el.innerHTML = '<div class="empty">尚無檔案，請先到「資源管理」上傳</div>';
    return;
  }
  el.innerHTML = items.map(it =>
    '<div class="pick-item '+(it.id===selected?'sel':'')+'" data-id="'+esc(it.id)+'">'
    + '<input type="radio" '+(it.id===selected?'checked':'')+'> '+esc(it.name)
    + '<span class="meta">'+esc(it.size)+'</span></div>').join("");
  el.querySelectorAll(".pick-item").forEach(div=>{
    div.onclick = ()=> onPick(div.dataset.id);
  });
}
async function refreshResources(){
  try{
    resources = await api("/api/resources");
    $("root-path").textContent = resources.root;
    $("dataset-list").innerHTML = fileTable(resources.datasets, "datasets");
    $("base-list").innerHTML = fileTable(resources.base_models, "base-models");
    $("product-list").innerHTML = fileTable(resources.products, "products");
    document.querySelectorAll("button.ghost[data-kind]").forEach(btn=>{
      btn.onclick = ()=> deleteFile(btn.dataset.kind, btn.dataset.id);
    });
    if(selDataset && !resources.datasets.some(d=>d.id===selDataset)) selDataset = null;
    if(selBase && !resources.base_models.some(d=>d.id===selBase)) selBase = null;
    pickList("pick-dataset", resources.datasets, selDataset,
             id=>{ selDataset=id; refreshResources(); });
    pickList("pick-base", resources.base_models, selBase,
             id=>{ selBase=id; refreshResources(); applyLimits(); });
    updateTrainBtn();
  }catch(e){ /* 連不上時靜默，下次輪詢再試 */ }
}
async function deleteFile(kind, id){
  if(!confirm("確定要刪除「"+id+"」嗎？")) return;
  try{
    await api("/api/"+kind+"/"+encodeURIComponent(id), {method:"DELETE"});
    refreshResources();
  }catch(e){ alert(e.message); }
}

async function upload(fileInputId, url, msgId, extra){
  const input = $(fileInputId);
  if(!input.files.length){ setMsg(msgId, "請先選擇檔案", false); return; }
  const fd = new FormData();
  if(extra) for(const k of Object.keys(extra)) fd.append(k, extra[k]);
  fd.append("file", input.files[0]);
  setMsg(msgId, "上傳中…（大檔案需要一點時間）", true);
  try{
    const r = await api(url, {method:"POST", body:fd});
    setMsg(msgId, "上傳完成：" + r.name, true);
    input.value = ""; updateFileLabel(input);
    refreshResources();
  }catch(e){ setMsg(msgId, e.message, false); }
}
$("dataset-upload").onclick = ()=> upload("dataset-file", "/api/datasets", "dataset-msg");
$("base-upload").onclick = ()=> upload("base-file", "/api/base-models", "base-msg",
                                        {name: $("base-name").value});

function updateTrainBtn(){
  // 兩種情況禁用：還沒選齊資料集+基底模型、或正在訓練中
  $("train-btn").disabled = !(selDataset && selBase) || trainState === "running";
  $("train-btn").textContent = trainState === "running" ? "訓練中…" : "開始訓練";
  $("cancel-btn").style.display = trainState === "running" ? "" : "none";
}
$("train-btn").onclick = async ()=>{
  setMsg("train-msg", "", true);
  try{
    await api("/api/train", {
      method:"POST",
      headers:{"Content-Type":"application/json"},
      body: JSON.stringify({
        dataset: selDataset,
        base_model: selBase,
        epochs: parseInt($("p-epochs").value) || 30,
        batch: parseInt($("p-batch").value),
        imgsz: parseInt($("p-imgsz").value) || 640,
        device: $("p-device").value.trim() || "0"
      })
    });
    lastSeq = 0; logLines = [];
    pollStatus();
  }catch(e){ setMsg("train-msg", e.message, false); }
};

$("cancel-btn").onclick = async ()=>{
  if(!confirm("確定要取消目前的訓練嗎？已跑的進度不會保留成成品。")) return;
  try{ await api("/api/train/cancel", {method:"POST"}); }
  catch(e){ setMsg("train-msg", e.message, false); }
};

const badgeText = {idle:"閒置", running:"訓練中", succeeded:"已完成", failed:"失敗", cancelled:"已取消"};
async function pollStatus(){
  try{
    const s = await api("/api/train/status?since=" + lastSeq);
    trainState = s.state;
    if(s.log && s.log.length){
      for(const line of s.log) logLines.push(line.text);
      if(logLines.length > 1500) logLines = logLines.slice(-1500);
      lastSeq = s.last_seq;
      $("log-pre").textContent = logLines.join("\n");
      const box = $("log-box");
      box.scrollTop = box.scrollHeight;
    }
    $("progress-fill").style.width = s.progress + "%";
    $("progress-pct").textContent = s.progress + "%";
    $("step-label").textContent = s.step + (s.command ? "　·　" + s.command : "");
    const badge = $("train-badge");
    badge.textContent = badgeText[s.state] || s.state;
    badge.className = "badge " + s.state;
    if(s.state === "succeeded" && s.product)
      setMsg("train-msg", "訓練完成，成品：" + s.product + "（到「模型成品」頁下載）", true);
    else if(s.state === "failed" && s.error)
      setMsg("train-msg", s.error, false);
    else if(s.state === "cancelled")
      setMsg("train-msg", "訓練已取消", false);
    updateTrainBtn();
    if(wasRunning && s.state !== "running") refreshResources();
    wasRunning = (s.state === "running");
  }catch(e){ /* 靜默重試 */ }
}

refreshResources();
pollStatus();
setInterval(pollStatus, 1000);

/* 自訂檔案選擇：原生「選擇檔案」按鈕隱藏，改用 dropzone 顯示檔名，支援拖放 */
function updateFileLabel(input){
  const label = document.querySelector('label[for="'+input.id+'"] .file-name');
  if(!label) return;
  label.textContent = input.files.length ? input.files[0].name : label.dataset.placeholder;
  label.closest(".dropzone").classList.toggle("has-file", !!input.files.length);
}
document.querySelectorAll('input[type=file].hidden-file').forEach(input=>{
  input.addEventListener("change", ()=> updateFileLabel(input));
  const zone = document.querySelector('label[for="'+input.id+'"]');
  if(!zone) return;
  ["dragenter","dragover"].forEach(ev=> zone.addEventListener(ev, e=>{
    e.preventDefault(); zone.classList.add("dragging");
  }));
  ["dragleave","drop"].forEach(ev=> zone.addEventListener(ev, e=>{
    e.preventDefault(); zone.classList.remove("dragging");
  }));
  zone.addEventListener("drop", e=>{
    if(e.dataTransfer.files.length){
      input.files = e.dataTransfer.files;
      updateFileLabel(input);
    }
  });
});


/* ---- 硬體上限：後端啟動時偵測，這裡依 device/imgsz/模型大小即時換算 ---- */
let hardware = null;
function currentDevice(){
  if(!hardware) return null;
  return hardware.devices.find(d => d.value === $("p-device").value)
      || hardware.devices[0] || null;
}
function modelOverheadMb(){
  if(!hardware) return 0;
  let overhead = hardware.base_overhead_mb;
  const base = resources.base_models.find(m => m.id === selBase);
  if(base && base.size_bytes)
    overhead += Math.min(6000, Math.round(base.size_bytes / 1048576 * 6));
  return overhead;
}
function applyLimits(){
  if(!hardware) return;
  const dev = currentDevice();
  if(!dev) return;
  const budget = Math.max(0, dev.budget_mb - modelOverheadMb());
  const imgszEl = $("p-imgsz"), batchEl = $("p-batch"), epochsEl = $("p-epochs");
  let imgsz = parseInt(imgszEl.value) || 640;
  let batch = parseInt(batchEl.value);

  // imgsz 上限：以目前 batch（-1 自動時以 8 估）能塞進預算的最大 32 倍數，封頂 2048
  const batchForImgsz = (batch && batch > 0) ? batch : 8;
  let maxImgsz = Math.floor(Math.sqrt(budget / (batchForImgsz * hardware.per_pixel_mb)) / 32) * 32;
  maxImgsz = Math.max(320, Math.min(2048, maxImgsz));
  // batch 上限：以目前 imgsz 換算，封頂 256
  let maxBatch = Math.floor(budget / (imgsz * imgsz * hardware.per_pixel_mb));
  maxBatch = Math.max(1, Math.min(256, maxBatch));

  imgszEl.max = maxImgsz;
  batchEl.max = maxBatch;
  epochsEl.max = hardware.epochs_max;
  if(imgsz > maxImgsz){ imgszEl.value = maxImgsz; imgsz = maxImgsz; }
  if(batch > maxBatch) batchEl.value = maxBatch;
  if(parseInt(epochsEl.value) > hardware.epochs_max) epochsEl.value = hardware.epochs_max;

  $("limit-epochs").textContent = "上限 " + hardware.epochs_max + "（不受硬體限制）";
  $("limit-batch").textContent = "上限 " + maxBatch + "（-1 = 自動）";
  $("limit-imgsz").textContent = "上限 " + maxImgsz + "（32 的倍數）";
  $("limit-device").textContent = "預算 " + (dev.budget_mb/1024).toFixed(1) + " GB";
}
async function loadHardware(){
  try{
    hardware = await api("/api/hardware");
    const sel = $("p-device");
    sel.innerHTML = hardware.devices.map(d =>
      '<option value="'+esc(d.value)+'">'+esc(d.label)+'</option>').join("");
    const gpuText = hardware.gpus.length
      ? hardware.gpus.map(g => "<b>"+esc(g.name)+"</b> VRAM "
          + (g.vram_total_mb/1024).toFixed(1) + " GB（可用 "
          + (g.vram_free_mb/1024).toFixed(1) + " GB）").join("、")
      : "<b>未偵測到 NVIDIA GPU</b>";
    $("hw-line").innerHTML = "這台電腦：" + gpuText
      + "　·　RAM <b>" + (hardware.ram_total_mb/1024).toFixed(1) + " GB</b>"
      + (hardware.cpu_cores ? "　·　CPU <b>" + hardware.cpu_cores + " 核</b>" : "")
      + "<br>" + esc(hardware.note) + "。參數超過上限會自動夾回上限內。";
    applyLimits();
  }catch(e){
    $("hw-line").textContent = "硬體偵測失敗，參數上限未套用：" + e.message;
  }
}
["p-imgsz","p-batch"].forEach(id=>{
  document.addEventListener("input", e=>{
    if(e.target && e.target.id === id) applyLimits();
  });
});
document.addEventListener("change", e=>{
  if(e.target && e.target.id === "p-device") applyLimits();
  if(e.target && e.target.id === "p-imgsz"){
    const v = parseInt(e.target.value) || 640;
    e.target.value = Math.ceil(v / 32) * 32;  // YOLO 要求 imgsz 是 32 的倍數
    applyLimits();
  }
});
loadHardware();
</script>
</body>
</html>
