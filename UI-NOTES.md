# UI 改版參考（使用者 2026-12-18 指定）

下一次交付 yue-model-tool 時，UI 先照這三個參考改好再給：

1. **Floating 樣式** — https://www.instagram.com/p/Dg_5UqMBoK8/
   影片講 8 種側邊選單開啟方式，使用者要第 8 種 Floating：
   選單是一張與邊緣脫離、留有間距的浮動卡片（圓角＋陰影），
   不是貼齊邊緣的整條側欄。套用到本工具：三頁導覽改成浮動側邊卡片，
   內容區也是浮動卡片，active 項目用 pill 形底色標示。
2. **配色** — https://www.instagram.com/p/De_1m0sFFX7/?img_index=3
   四組色票輪播（Midnight / Pastel Breeze / Velvet / Ocean Blue），
   使用者指定第 3 張。縮圖（第 1 張 Midnight）色票：
   #06141B、#11212D、#253745、#4A5C6A、#9BA8AB、#CCD0CF。
   第 3 張實際色票待確認後補在這裡。
3. **網頁自適應** — https://www.instagram.com/p/Dey_WIOTo9C/
   CSS responsive layout：同一版面在桌面／平板／手機都要成立。
   套用到本工具：寬螢幕浮動側欄＋雙欄選擇區；≤768px 側欄收成
   頂部浮動列、雙欄改單欄、表格可橫向捲動；手機上參數與按鈕全寬。

## 已套用（2026-12-18 新版）

- 配色確認為第 3 張 Ocean Blue：#021024、#052659、#5483B3、#7DA0CA、#C1E8FF
  （圖中第 3 個色塊未標色碼，CSS 另用衍生色 #1d4476 補中間階）。
- Floating：左側浮動導覽卡片（sticky、圓角 24、陰影、毛玻璃），內容也是浮動卡片；
  active 導覽項目為漸層 pill。
- 自適應：≤960px 側欄收成頂部浮動列；≤640px 單欄、參數兩欄格、表格橫向捲動、
  按鈕全寬、log 區縮高。
- 原生「選擇檔案」按鈕隱藏：改自訂 dropzone（點選或拖放，顯示已選檔名），
  使用者 2026-12-18 截圖指定。
