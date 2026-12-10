# FloatNotes

一個仿 SideNotes 的 macOS 側邊浮動筆記 App：貼在螢幕邊緣、隨叫隨到、用完自動滑回去。

- **原生視窗層用 Rust**（tao + objc2 直接呼叫 AppKit），沒有任何 Objective‑C / Swift 原始碼
- **介面用系統內建的 WKWebView**（wry），HTML/CSS/JS 直接編進執行檔
- 執行檔約 1.5 MB，不需要任何系統權限（輔助使用、螢幕錄製都不用）

## 功能

| | |
|---|---|
| 浮動面板 | 永遠在最上層、出現在所有桌面空間（含別的 App 全螢幕時），不佔 Dock、不進 ⌘Tab |
| 叫出 / 收起 | 滑鼠頂到螢幕邊緣停一下、點邊緣的小拉片、全域快捷鍵（預設 **⌃⌥N**）、選單列圖示 |
| 自動收起 | 點到別的 App 就滑走；用滑鼠滑出來的，滑鼠離開就收回 |
| 調整寬度 | 拖面板旁邊的把手；單擊把手 = 收起 |
| 資料夾 | 新增、改名、上色、拖曳排序、刪除（筆記進垃圾桶，可復原） |
| 筆記 | 卡片式、八種顏色、拖曳排序、移到別的資料夾、複製、置頂 |
| 編輯模式 | **所見即所得**（預設）或 **Markdown 原始碼**，設定裡切換，或編輯時按 ⇧⌘M／工具列的 `Aa｜MD` 隨時切換；兩種模式存的都是同一份 Markdown |
| 所見即所得 | 行首打 `- `、`1. `、`[] `、`# `～`###### `、`> ` 自動轉成清單／待辦／標題／引言；打 ```` ```js ```` 再按 Enter 變成程式碼區塊、`---` + Enter 變成分隔線；打完 `` `程式碼` ``、`**粗體**`、`*斜體*`、`~~刪除線~~`、`==螢光==` 的收尾符號就自動套用；表格裡按 Tab 跳下一格（最後一格再按會新增一列）；從網頁或編輯器貼上會盡量保留格式 |
| Markdown | 完整 CommonMark + GFM（由 [markdown-it](https://github.com/markdown-it/markdown-it) 解析）：標題 h1–h6、粗體／斜體／刪除線／`code`／==螢光==、巢狀清單、**可直接點的勾選框**、巢狀引言、表格（含對齊）、註腳、分隔線、圖片、連結（用瀏覽器開） |
| 程式碼區塊 | 畫成小視窗：左上角三個點、中間是語言、**右上角一鍵拷貝**；約 37 種語言語法高亮（highlight.js） |
| 圖片 | 直接貼上（⌘V）或把圖片拖進面板 |
| 拖放 | 把文字、圖片、.txt/.md 檔拖到面板上 → 自動變成新筆記 |
| 搜尋 | 跨所有資料夾、多關鍵字、結果標出資料夾與命中字 |
| 垃圾桶 | 放回、永久刪除、清空；刪除後的 Toast 可「Undo」 |
| 多語言 | **繁體中文（預設）**、简体中文、English、日本語；選單列選單、錯誤訊息、歡迎筆記都會跟著換 |
| 同步 | 同步到任何 **S3 相容儲存**（AWS S3、Cloudflare R2、Backblaze B2、MinIO、Wasabi…），含圖片；兩台都改同一則筆記時保留「衝突副本」，不會默默蓋掉 |
| 設定 | 語言、深色／淺色／跟隨系統、字級、編輯模式、左右邊、寬度、拉片位置、快捷鍵錄製、登入時啟動、同步 |
| 資料 | 自動存檔、每日備份（保留 14 份）、匯出成 Markdown 資料夾 |

### 鍵盤

| 按鍵 | 動作 |
|---|---|
| ⌃⌥N（可改） | 叫出 / 收起面板 |
| ⌘N / ⇧⌘N | 新筆記 / 新資料夾 |
| ⌘F | 搜尋 |
| ⌘, | 設定 |
| ↑ ↓ ↩ | 在清單中移動、打開 |
| Esc | 結束編輯 → 回上一層 → 收起面板 |
| ⌘↩ | 結束編輯 |
| ⇧⌘M | 切換所見即所得 / Markdown |
| ⌘B / ⌘I / ⇧⌘X / ⌘E | 粗體 / 斜體 / 刪除線 / 行內程式碼 |
| ⌘L | 切換這一行的勾選框 |
| Tab / ⇧Tab | 清單縮排 |
| ⌘⌫ | 刪除（鍵盤選取中的）筆記 |
| ⌘W / ⌘Q | 收起面板 / 結束 App |

清單裡按 Enter 會自動接續 `- `、`1. `、`- [ ] `，空項目再按一次 Enter 結束清單。

### 命令列（可接 Raycast、Alfred、捷徑）

```sh
/Applications/FloatNotes.app/Contents/MacOS/floatnotes --toggle   # 也有 --show / --hide / --sync / --quit
```

## 同步到 S3 相容儲存

設定 →「同步（S3 相容儲存）」填好後打開「啟用同步」，按「測試連線」確認。

| 服務 | Endpoint | Region | Path-style |
|---|---|---|---|
| AWS S3 | `https://s3.<region>.amazonaws.com` | 例如 `ap-northeast-1` | 開或關都可 |
| Cloudflare R2 | `https://<account-id>.r2.cloudflarestorage.com` | `auto` | 開 |
| Backblaze B2 | `https://s3.<region>.backblazeb2.com` | 例如 `us-west-004` | 開 |
| MinIO（自架） | `http://<主機>:9000` | `us-east-1` | 開 |

- 需要的權限：該前綴底下的 `GetObject`、`PutObject`、`DeleteObject`，以及 Bucket 的 `ListBucket`（限該前綴即可）。
- Secret Access Key 存在 macOS **鑰匙圈**（服務名 `app.floatnotes.s3`），不會寫進設定檔。重新編譯過的 App 第一次讀鑰匙圈時，macOS 可能會問一次是否允許。
- 雲端上的筆記**是一般的 Markdown 檔，可以直接看、直接改**：

  ```text
  <bucket>/<前綴>/
    README.md                       說明這個資料夾
    notes/<資料夾>/<標題>.md         每則筆記一個檔（圖片用相對路徑連到 images/）
    trash/<標題>.md                  垃圾桶裡的筆記
    images/<檔名>                    圖片
    manifest.json                   只放結構：資料夾順序與顏色、筆記 id、時間、內容雜湊、刪除紀錄
  ```

  - 在 S3 主控台（或任何工具）**改了某個 `.md`**，下次同步會帶回 App；**放進新的 `.md`** 到 `notes/<資料夾>/` 會變成新筆記。
  - 在雲端**刪掉** `.md` 不會刪除筆記（會被重新上傳）；要刪請在 App 裡刪。
  - 改筆記的第一行（標題）或移到別的資料夾，雲端檔名會跟著改。
  - 只會上傳內容有變的檔案；沒變的筆記也不會重新下載（本機有快取）。
  - 舊版的單一 `notes.json` 格式會在第一次同步時自動轉換。
- 什麼時候同步：啟動時、編輯停下來 8 秒後、依「自動同步」間隔、按「立即同步」或選單列的「立即同步」。
- 合併規則：每則筆記以最後一次變更為準（編輯、移動、刪除、放回都算）；永久刪除會留下墓碑，讓其他裝置也刪掉；兩邊都改過同一則時，較舊的那份會另存成「（衝突副本）」。
- 寫入順序：先寫有變的 `.md`（`If-Match` 上次看到的版本），最後寫 `manifest.json`（`If-Match`）；別台剛好同時寫入就重新抓下來再合併。FloatNotes 寫的檔案會帶 `x-amz-meta-floatnotes-sha256`，用來分辨「別台寫到一半」和「有人手動改過」。
- 新裝置（還只有歡迎筆記）第一次同步會直接採用雲端的資料，不會把歡迎筆記混進去。
- **內容沒有另外加密**（傳輸走 HTTPS），請用私有 Bucket。

## 建置與安裝

需要 Rust（stable）與 Xcode Command Line Tools。

```sh
scripts/bundle.sh             # 產生 dist/FloatNotes.app
scripts/bundle.sh --install   # 產生並複製到 /Applications
open -a FloatNotes
```

開發時：

```sh
cargo run                                   # 直接跑
FLOATNOTES_UI_DIR=$PWD/ui cargo run         # 介面檔從磁碟讀，改 ui/ 後在面板裡 ⌘R 就能看到
FLOATNOTES_DATA_DIR=/tmp/fn-test cargo run  # 用另一個資料夾，不碰真正的筆記
cargo test
```

## 資料存放

`~/Library/Application Support/FloatNotes/`

```
notes.json      所有資料夾、筆記與垃圾桶
settings.json   設定（不含 Secret）
sync-state.json / sync-base.json   同步狀態與上次同步的版本（用來判斷衝突）
sync-cache.json                     雲端筆記檔的本機快取（避免每次重新下載）
images/         貼上或拖進來的圖片（筆記內以 img/<檔名> 參照）
backups/        每天一份 notes.json，保留 14 份
Exports/        匯出的 Markdown
```

「登入時啟動」是寫一個 LaunchAgent 到 `~/Library/LaunchAgents/app.floatnotes.launcher.plist`，關掉就刪除。

## 架構

```
src/main.rs     事件迴圈、面板狀態機（顯示/隱藏/滑鼠偵測）、JS 橋接、單一實例
src/native.rs   AppKit 呼叫：視窗層級與 Spaces 行為、滑動動畫、螢幕與滑鼠、焦點交還
src/storage.rs  存檔（原子寫入）、設定、圖片、備份、匯出、LaunchAgent
src/sync/       mod（同步流程、鑰匙圈）、s3（S3 用戶端：自己實作 AWS SigV4、列表、條件式寫入）、layout（雲端檔案配置：每則筆記一個 .md）
src/tray.rs     選單列圖示（多語言）與 App 選單（讓 ⌘C/⌘V/⌘Z 在 WebView 裡能用）
build.rs        把整個 ui/ 嵌進執行檔（floatnotes:// 依路徑提供）
scripts/        bundle.sh（打包 .app）、make-icon.swift（畫 App 圖示）

ui/                       無框架、無打包工具，原生 ES modules
  index.html
  css/                    base（主題變數）、layout、components、notes、markdown、code（程式碼視窗與高亮配色）、editor、settings
  js/main.js              進入點：接上事件、處理 Rust 傳來的訊息
  js/bridge.js            JS ⇄ Rust 訊息
  js/state.js             資料、設定、存檔、資料格式正規化
  js/i18n.js, locales/    多語言（zh-TW 預設、zh-CN、en、ja）
  js/markdown/            render（Markdown→HTML）、serialize（HTML→Markdown）、text（純文字／搜尋）
  js/editor/              editor（掛載、工具列、模式切換）、rich（所見即所得）、source（Markdown 原始碼）、caret
  js/views/               資料夾、筆記、搜尋、垃圾桶、設定頁
  js/interactions/        點擊／右鍵、鍵盤、拖放、把手
  js/actions.js           筆記與資料夾操作
  js/sync.js              同步合併（衝突副本、墓碑）
  js/ui/                  右鍵選單、Toast
  vendor/                 markdown-it、markdown-it-mark、markdown-it-footnote（MIT）、highlight.js（BSD-3），授權見 vendor/licenses
```

兩個無邊框透明視窗：面板本身，以及收起時貼在螢幕邊的小拉片。滑入/滑出是用 `NSAnimationContext` 同時動畫視窗位置與透明度；滑鼠頂邊偵測是在收起時每 90ms 讀一次 `NSEvent.mouseLocation`（停留 220ms 才觸發，避免誤觸）。

## 已知限制

- 只做 macOS（AppKit 專用行為）
- 只有 ad-hoc 簽章、沒有公證：自己編的沒問題；若把 .app 傳給別人，對方第一次要按右鍵 →「打開」
- 同步只支援 S3 相容儲存（沒有 iCloud）；雲端內容沒有端對端加密
- 匯出 Markdown 時不會一併複製圖片
- 所見即所得只涵蓋 Markdown 能表達的格式（沒有底線、字色）；從網頁貼上的其他格式會被捨棄
- 所見即所得裡表格只能編輯儲存格內容、用 Tab 加列；要增刪欄請切到 Markdown 模式
- 在所見即所得裡編輯過的筆記，Markdown 原文會被整理成標準格式（例如段落之間補空行）；顯示結果不變
- 程式碼區塊的語言標籤在所見即所得裡不能直接改，請在建立時打 ```` ```語言 ```` 或切到 Markdown 模式
