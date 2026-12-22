# EV3 Studio

給 LEGO MINDSTORMS EV3 用的程式編輯器：比 EV3 Lab (EV3-G) 更快、更好懂。用 Rust 寫成，有桌面版（Windows / macOS）和瀏覽器版。

EV3 Studio 的定位是 **EV3 Lab 的取代程式**：介面更簡單、操作更有效率。除了複雜的邏輯之外，基礎的程式應該能和 EV3 Lab 互通（匯出、匯入 `.ev3`）。

> EV3 Studio 和 LEGO 集團沒有關係。LEGO、MINDSTORMS 是 LEGO 集團的商標。

![主畫面](docs/screenshots/main.png)

## 特色

- **積木 ⇄ 文字 雙向切換**：像 Scratch 一樣的積木（中文句子：「馬達 B 以 50% 功率轉 1 圈」），也可以直接打字（類似 Python 的 `.ev3s` 語言）。兩邊隨時互轉，也可以並排同時看。
- **內建模擬器**：不用主機也能試程式。模擬器執行的是和主機完全相同的 `.rbf` 程式碼，螢幕每秒最多更新 10 次（和真的主機一樣）。可以用滑鼠或手指轉馬達、按觸碰感測器、調顏色和距離。
- **兩種送到主機的方法**：
  1. 直接編譯成 `.rbf`，用 USB / WiFi / 藍牙下載到主機執行（桌面版），或存到 SD 卡資料夾；
  2. 匯出 `.ev3` 專案，可以用 EV3 Lab (EV3-G 1.4.5) 開啟。
- **錯誤看得懂**：錯誤訊息是中文，積木上會出現紅色標記，文字裡會畫紅色底線。

![積木與文字並排](docs/screenshots/split.png)
![模擬器執行小恐龍遊戲](docs/screenshots/simulator.png)

## 下載

到 [Releases](https://github.com/cheerawab/ev3-studio/releases/latest) 下載最新版：

| | 安裝版 | 免安裝版 |
|---|---|---|
| **Windows** (64 位元) | `EV3-Studio_版本_Windows_installer.exe` | `EV3-Studio_版本_Windows_portable.zip`：解壓縮後執行 `EV3 Studio.exe` |
| **macOS** (Apple 晶片 / Intel) | `EV3-Studio_版本_macOS_installer.dmg`：把 EV3 Studio 拖進「應用程式」 | `EV3-Studio_版本_macOS_portable.zip`：解壓縮後直接開 |

- **自動更新**：軟體開啟時會檢查新版本，有新版會問你要不要更新（安裝版和 macOS 會自動下載安裝並重開；Windows 免安裝版會打開下載頁）。也可以在「設定」或 macOS 選單「EV3 Studio → 檢查更新…」手動檢查。
- **macOS 第一次打開**：程式沒有經過 Apple 公證，第一次開可能會說「無法打開」或「已損毀」。請在「應用程式」裡對 EV3 Studio 按右鍵 →「打開」，或在終端機執行 `xattr -cr "/Applications/EV3 Studio.app"`。
- **Windows**：SmartScreen 可能會擋，按「其他資訊 → 仍要執行」。免安裝版需要 WebView2（Windows 11 內建，Windows 10 更新過也有）。

## 使用方式

### 瀏覽器版（不用安裝）
直接開 <https://ev3.xn--hoq.tw/>（ev3.企.tw）。

要自己在電腦上跑的話，需要 Node.js 20 以上、Rust（含 `wasm32-unknown-unknown` target）和 `wasm-pack`。

```sh
cd app
npm install
npm run dev:web      # 開啟 http://localhost:5178
```

連上主機後，右邊「主機」分頁會顯示八個連接埠接了什麼和目前的數值、主機按鈕有沒有按著、有沒有程式在跑。按「更多」可以看系統資訊（版本、電池電流、剩餘空間、SD 卡、音量）、正在執行的程式的變數和清單、切換感測器模式、管理主機上的檔案（執行、存回電腦、刪除），以及試著讀主機螢幕。這些還沒有在真的主機上試過。

瀏覽器版用電腦版 Chrome 或 Edge 可以連主機：USB（WebHID）或已配對的藍牙（Web Serial）。Android 手機的 Chrome（138 以上）可以用藍牙連；iPhone 和 iPad 的瀏覽器沒有這個功能。WiFi 連線只有桌面版有。其他瀏覽器請用「編譯 .rbf」或「存到 SD 卡」。

### 桌面版（自己編譯）
正式版本都在 GitHub Actions 編譯：推一個 `v` 開頭的 tag（例如 `git tag v0.2.0 && git push origin v0.2.0`），`.github/workflows/release.yml` 就會編出 Windows 和 macOS 的安裝版與免安裝版、發佈 Release，並產生自動更新用的 `latest.json`。

本機開發：
```sh
cd app
npm install
npm run tauri dev                                # 開發模式（改程式會自動重載）
```

### 快速鍵
| 動作 | 快速鍵 |
|---|---|
| 開啟 / 儲存 / 另存新檔 | Ctrl+O / Ctrl+S / Ctrl+Shift+S（macOS 用 ⌘） |
| 匯出 .ev3 / 編譯 .rbf | Ctrl+E / Ctrl+B |
| 模擬 / 停止 | F5 / Shift+F5 |
| 下載並執行（桌面版） | F6 |
| 只下載到主機、不執行（桌面版） | Shift+F6 |
| 復原 / 重做（積木和文字共用） | Ctrl+Z / Ctrl+Shift+Z 或 Ctrl+Y |
| 尋找積木（積木上的字、變數名、數字） | Ctrl+F，Enter 下一個，Shift+Enter 上一個 |

在積木堆最上面那一塊（當程式開始、定義積木、變數…）按右鍵可以「收合」整堆，只留一行；再按一次展開。收合狀態和位置一樣存在 `.layout.json`，不影響程式內容。

### 檔案
- `程式.ev3s`：程式本身（文字，固定格式）。
- `程式.ev3s.layout.json`：積木的位置和連接埠設定（可有可無）。
- 開啟 `.ev3`（EV3 Lab 專案）會自動轉成 EV3 Studio 程式。

### 中文字
EV3 主機自己的字型只有英文、數字和符號。在 EV3 Studio 裡，`screen.text("釣魚 " + n + " 條", 0, 0)` 這樣直接打中文就可以：編譯時會把用到的字自動轉成 11×11 的點陣圖一起放進程式（大字型 `font=2` 會放大成 22×22）。

- 一個中文字佔 12×12 像素，一行大約 14 個字，整個螢幕約 10 行。
- 收錄約 9,000 個繁體常用字、注音、日文假名和全形標點；沒收錄的字會畫成方框，並在「問題」裡提醒。
- 文字變數最多 63 個位元組，中文一個字佔 3 個位元組，所以變數裡最多放 21 個中文字。直接寫在 `screen.text` 裡的字不受這個限制。
- 只有編譯成 `.rbf` 和模擬器會顯示中文；匯出成 EV3-G（`.ev3`）的版本在主機上是空白（EV3 Lab 的顯示積木做不到）。
- 字形取自開源點陣字型「俐方體11號」（SIL OFL 1.1，詳見 `crates/ev3-glyphs/assets/README.md`）。

### 用 EV3 Studio 寫的遊戲：釣魚對決 DX
雙人釣魚遊戲（含 QR code 回放網頁）原本放在這裡，現在有自己的 repo：<https://github.com/cheerawab/fishing-dx>。

### 主機字型
模擬器內建一套 EV3 Studio 自己畫的像素字型。如果你有 EV3 主機的字型檔（`brick_font_2011_v1.3-regular.bmp` 等四個 .bmp），可以在「設定 → 主機字型」選擇，模擬器的字就會和主機一模一樣。

## 給開發者
- 架構：`docs/ARCHITECTURE.md`；文字語言：`docs/LANGUAGE.md`；已驗證的事實：`docs/VERIFIED.md`；進度：`STATUS.md`。
- Rust：`cargo test --workspace`、`cargo clippy --workspace --all-targets`。
- 前端（`app/`）：`npm run check`、`npm run test`、`npm run build`、`npx playwright test`（headless；第一次先執行 `npx playwright install chromium`）。
- 沒有主機也能試連線流程：`EV3_STUDIO_MOCK_BRICK=1` 啟動桌面版，搜尋時會出現一台模擬主機。
- 授權：MIT（見 `LICENSE`）。內建的中文字形表（`crates/ev3-glyphs/assets/glyphs.bin`）轉自俐方體11號，依 SIL Open Font License 1.1 授權（同資料夾的 `OFL.txt`）。

---

# EV3 Studio (English)

A programming environment for LEGO MINDSTORMS EV3 that is faster and easier to understand than
EV3 Lab (EV3-G). Written in Rust; desktop app (Windows / macOS) and a browser version.

EV3 Studio is meant as a **replacement of EV3 Lab**: a simpler interface and quicker ways to
work. Apart from complex logic, basic programs should go both ways between the two (`.ev3`
export and import).

> EV3 Studio is not affiliated with the LEGO Group. LEGO and MINDSTORMS are trademarks of the LEGO Group.

![Main window](docs/screenshots/main.png)

## Features
- **Blocks ⇄ text, both ways**: Scratch-like blocks with plain sentences, or a small Python-like
  text language (`.ev3s`). Switch at any time or use the split view.
- **Built-in simulator** that runs exactly the `.rbf` bytecode the brick runs (LCD pushed at most
  10 times per second like the brick). Turn motors by hand, press touch sensors, set colours and
  distances – with mouse or touch.
- **Two ways onto the brick**: compile to `.rbf` and download via USB / WiFi / Bluetooth (desktop
  app) or save into an SD-card folder; or export a `.ev3` project that EV3 Lab (EV3-G 1.4.5) opens.
- **Readable errors** in Traditional Chinese or English, red badges on blocks, underlines in text.

## Download

Get the latest version from [Releases](https://github.com/cheerawab/ev3-studio/releases/latest):
Windows installer (`…_Windows_installer.exe`) or portable zip (`…_Windows_portable.zip`, run
`EV3 Studio.exe`); macOS installer (`…_macOS_installer.dmg`) or portable zip
(`…_macOS_portable.zip`), universal (Apple silicon and Intel).

The app checks for updates at start (also Settings → Check for updates, or the macOS menu
EV3 Studio → Check for Updates…); installed copies and macOS update themselves, the Windows portable
build opens the download page. macOS: the app is not notarized; the first time, right-click → Open,
or run `xattr -cr "/Applications/EV3 Studio.app"`.

## Running
Browser version: <https://ev3.xn--hoq.tw/>. To run it yourself (needs Node.js 20+, Rust with the `wasm32-unknown-unknown` target and `wasm-pack`):
`cd app && npm install && npm run dev:web`, then open http://localhost:5178. Chrome and Edge
on a computer connect to a brick over USB (WebHID) or paired Bluetooth (Web Serial); Chrome 138+ on
Android over Bluetooth; iPhone and iPad browsers cannot; WiFi needs the
desktop app. In other browsers use "Compile .rbf" or "Save to SD card".

Desktop: releases are built by GitHub Actions – push a tag like `v0.2.0` and
`.github/workflows/release.yml` builds the Windows and macOS installers and portable builds,
publishes the release and the updater manifest. Local development: `cd app && npm run tauri dev`.

Shortcuts: Ctrl/⌘+O open, +S save, +Shift+S save as, +E export .ev3, +B compile .rbf, F5 simulate,
Shift+F5 stop, F6 download & run, Shift+F6 download only (desktop), Ctrl/⌘+Z undo, +Shift+Z / Ctrl+Y redo (one history for
blocks and text).

Files: `name.ev3s` (the program, canonical text), optional `name.ev3s.layout.json` (block positions
and port setup). Opening a `.ev3` imports an EV3 Lab project.

Chinese text: the brick's fonts are ASCII only, so the compiler turns every other character of
a `screen.text` into an 11×11 pixel glyph (22×22 with `font=2`) that travels inside the program.
About 9,000 Traditional Chinese characters, bopomofo, kana and full-width punctuation are
included; `.rbf` and the simulator only (EV3-G exports stay blank).

Brick fonts: the simulator ships its own original pixel fonts. If you have the brick's font files
(four `.bmp`), choose them in Settings → Brick fonts for pixel-exact text.

## Developers
Architecture `docs/ARCHITECTURE.md`, language `docs/LANGUAGE.md`, verified facts
`docs/VERIFIED.md`, progress `STATUS.md`. Tests: `cargo test --workspace`,
`cargo clippy --workspace --all-targets`; in `app/`: `npm run check`, `npm run test`,
`npm run build`, `npx playwright test` (headless; run `npx playwright install chromium` once).
`EV3_STUDIO_MOCK_BRICK=1` makes the desktop app list a simulated brick. License: MIT; the
built-in Chinese glyph table (`crates/ev3-glyphs/assets/glyphs.bin`, converted from the font
Cubic 11) is under the SIL Open Font License 1.1 (`OFL.txt` in the same folder).
