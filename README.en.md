# LineSum · 行算

[中文首页](README.md) · [中文使用说明](README.zh-CN.md)

LineSum is a native calculation notebook inspired by Numi. Write calculations as text on the left and see the results update on the right. The interface is in Simplified Chinese. You can use English expressions, mix Chinese and English units, and open existing text documents.

It is built with Rust and [egui](https://github.com/emilk/egui). Ordinary calculations run locally without an account or internet connection. Speech input and AI services are optional and off by default.

## Download LineSum v0.1.10 for Windows x64

**[Download the complete ZIP (recommended)](https://github.com/zixuan203344/LineSum/releases/download/v0.1.10/LineSum-v0.1.10-windows-x64.zip)** · [Download LineSum.exe only](https://github.com/zixuan203344/LineSum/releases/download/v0.1.10/LineSum.exe) · [Release notes](https://github.com/zixuan203344/LineSum/releases/tag/v0.1.10)

Extract the ZIP and run **LineSum.exe**. The standalone download and in-app updater provide only the main program, including online speech and AI support. For offline dictation, use the complete ZIP and keep the `speech` folder beside the main executable. LineSum starts the recognition worker as needed. Models are downloaded separately.

### New in v0.1.10

Review dictated expenses item by item, move offline models to another folder, or use the bilingual Chinese–English Zipformer model. Set different sizes for numbers and text, and scroll over a focused font field to preview fonts.

### Voice input and AI services

- **[Speech input](README.zh-CN.md#语音输入):** Enable **设置 → 语音** and press `F9` or click the microphone to start or stop recording. Dictate numbers in Chinese, pause between entries, then review and insert the expression. Choose local or online recognition, or set a fallback. Select **仅本地离线** to keep all audio on your device.
- **[AI services](README.zh-CN.md#ai-服务):** Configure a provider in **设置 → AI 服务**. Open **AI 助手** to preview and send the current line or selection for explanation, correction or conversion into an expression. Review the response before writing it back.

### Everyday use

Portable `.ttf` and `.otf` files can live in a `fonts` or `font` folder beside `LineSum.exe`. The font list shows relative paths so you can distinguish fonts with the same name.

Under **设置 → 常规 → 快捷键**, shortcut fields now have equal widths and align along the left edge of each column. They stay in place while you record or disable a shortcut. The scrollbar on the right of the outline no longer flashes when you bring up LineSum with `F8`. You can still scroll through long outlines.

Press Esc to dismiss completions and keep typing. You can restrict searches to the current selection and use compact conversions with variable names containing `转` or `换`.

Open **大纲** (Outline) on the title bar to jump between sections. New sections default to the local date, and the rename dialog lets you insert the date or time anywhere in the title.

Press `Ctrl+D` to duplicate the current line, double-click a divider to fold or expand a section, and press `F2` on a divider to rename it. Manage individual shortcuts in **设置 → 常规 → 快捷键**.

Toggle **设置 → 输入与计算 → 自动格式 → 显示千分位** to show or hide thousands separators in successfully calculated expressions. The display updates immediately, without changing the results or the text you copy and save.

Windows runs one instance per login session. Launching the executable again restores the existing window from the background, taskbar or tray without moving the caret. For quick entry, enable `F8` under **设置 → 常规 → 快捷键**. It focuses the last blank line or creates one as needed. The completion popup fits up to ten whole suggestions above or below the caret.

Click a right-hand line number to select the expression. **Delete** removes whole selected lines, just the selected text for partial selections, or the next character at a caret. **Ctrl+Z** undoes the edit.

While LineSum is running, its Windows tray icon stays available. Click to restore the window, or right-click to show or hide it, toggle always-on-top, open settings, or save and exit. The minimize preference controls only the taskbar button.

![LineSum main window with expressions on the left and aligned results on the right](assets/screenshots/main.png)

## Highlights

- Live, line-by-line calculations with normal arithmetic precedence
- Exponentiation with `^` and square roots with `sqrt(...)`
- Section-local and global variables with automatic downstream reevaluation
- `ans` and `prev` references to the preceding successful result
- Exact arbitrary-precision rational arithmetic for ordinary operations; floating-point approximations for transcendental functions
- Decimal points, decimal commas and grouped numbers (valid thousands groups take precedence: `1,234` means 1234; `0,125` means 0.125)
- Compact number suffixes: `k` for thousand, `M` for million, `B` for billion, and `T` for trillion
- Mixed Chinese and English units for currency, time, distance, area, volume, weight, and speed
- Explicit conversions such as `1 海里 to km` or `5 nmi as 公里`
- DEG/RAD trigonometry, DEC/HEX/OCT/BIN result display, and a searchable function picker
- Derived calculations such as distance divided by time
- Six light and dark themes, distinct unit and variable colors, tabbed settings, and function, variable and bilingual unit completion
- Chained calculations, text labels, inline comments, history, line locks and financial tools
- Click any result to copy it without visual thousands separators
- Configurable display precision from 0–8 decimal places
- Autosave to the active UTF-8 text file, with a file sidebar and per-file line locks
- Native borderless interface

## Example

```text
# Income calculation
work_hours = 37.5
rate = $48
gross = work_hours * rate
tax = gross * 0.24
net = gross - tax

# Unit conversion and derived speed
distance = 500 km
travel_time = 2 h
speed = distance / travel_time
speed as m/s

# Exact even with very large numbers
452345234523452345235634564353
0.1 + 0.2
1 / 3 * 3
2^31
sqrt(2)

# Scientific functions (DEG) and base conversions
sin(30) + cos(60)
log(8; 2)
hex(255)
0b101 + 0o17 + 0xFF
```

Click DEG/RAD in the toolbar to change the trigonometric angle mode. The adjacent base menu only changes result formatting: unprefixed numbers are always decimal. Override the display of a single step with `bin`, `oct`, `dec`, `hex`, or `base(value; radix)`. The bottom-right function picker shows examples and can wrap a selected expression.

## Sections and display

Type `---` on its own line to start a section. The default title is the local date in `yyyyMMdd` format, for example `--- [20261224]`. Opening an older document leaves unnamed sections unchanged.

Click a divider to focus it. Double-click to fold or expand the section without affecting calculations. To rename it, press `F2` on the divider or right-click and choose **重命名分组**. In the rename dialog, **日期** (date, `yyyy年MM月dd日`) and **时间** (time, `HH时mm分ss秒`) appear to the right of **清除** (Clear). They insert the local date or time at the caret or replace the selected text.

Local names (`rate`) and previous-result shortcuts reset at each divider. Globals keep the `@` prefix in both definitions and references: `@rate = 0.13`, then `100 * @rate` in a later section.

**Demo:** Change the tax rate to update totals across sections, type pinyin to complete a Chinese unit name, and use `转` to see compatible conversions.

![LineSum recalculating totals, completing a unit name from pinyin and converting units](assets/screenshots/demo.gif)

Click a result to copy it and highlight the expression. Click the right-hand line number to navigate without copying. Press `Ctrl+F` to search input, results or both. Search supports highlighting, case sensitivity, regular expressions and restricting matches to the original selection. Replace Current and Replace All affect unlocked input only.

If an edit invalidates the original selection, select the text again and press `Ctrl+F`, or turn off **仅选区** (Selection only). Re-enabling live calculation refreshes matches in the results column.

Inline `$...$` spans display common LaTeX math, including fractions, scripts, roots and matrices. Move the caret inside to see the source. Formulas are display annotations, not executable expressions. Currency input such as `$48 + $12` remains supported.

## Settings

**设置** opens a separate, resizable window. Its initial height fits the tallest settings page where screen space allows. Switching tabs keeps the window size stable, and smaller screens can scroll. Closing Settings leaves the notebook open.

<details>
<summary>View the Settings window</summary>

![LineSum settings window with grouped controls and category tabs](assets/screenshots/settings.png)

![Six themes and per-theme syntax highlighting](assets/screenshots/themes.png)

</details>

**Version 0.1.1** adds an optional updater and organizes **常规** (General) into three pages. If you are upgrading from v0.1.0, close the app and replace the executable manually.

| Page | Controls |
| --- | --- |
| 启动与窗口 | Start at Windows sign-in, launch silently to the tray (静默启动), check for updates on startup, pin the window or enable edge hiding. Silent launch applies to manual launches too. Click the tray icon to restore. The close button can separately exit or minimize to the taskbar or tray. |
| 文件与保存 | Check or change the autosave path, show the file list, create a document or add files. |
| 快捷键 | Enable, disable or reassign individual shortcuts. The optional Windows quick-entry hotkey defaults to `F8`. Press once to focus a blank line at the end, and again to minimize. |

On Windows x64, **关于 → 检查更新** checks the latest stable GitHub release. Automatic checks are off by default. If enabled, they run in the background after startup. Review the notes and choose **下载并更新** to download and check the size and SHA-256 before replacing the executable. The previous version is kept as a backup. Exit and reopen LineSum to use the new version.

In **输入与计算 → 自动格式**, turn on **自动换行** to wrap long expressions. Indented continuations keep the original line number and result, with no extra newlines in saved or copied text. Otherwise the horizontal scrollbar appears only when needed. History spans the full width. Press `Esc` to dismiss the sum preview, amount, conversion or function lookup window. Hover over a constant in function lookup to see its meaning and value, including `φ`, `sqrt2`, `ln2` and `ln10`.

Under **外观** (Appearance):

- **主题配色**: Pick one of six themes, toggle syntax highlighting and right-hand line numbers, or customize syntax colors. Color pickers normalize HEX with or without `#` (`abc` and `#aabbcc` become `#AABBCC`) and accept RGB (`12,34,56` or `rgb(12, 34, 56)`). Press Enter or leave the field to apply. Invalid input keeps the previous color.
- **字体与行距**: Set separate fonts for numbers and text (formerly labeled **中文字体**) in both columns, or use **统一设置** to share one font. Missing characters use a fallback font. The UI font for menus, toolbars and settings is independent. Hover over the size field and scroll for steps of one, or Ctrl+scroll for steps of five.
- **Portable fonts**: The first time you open the font list, LineSum scans in the background in this order: **the executable’s folder → `fonts` → `font` → system fonts**. Only `.ttf` and `.otf` files directly inside the first three folders are included. For example, `fonts/Example.ttf` is listed but `fonts/archive/Example.ttf` is not. Restart LineSum if you add files after opening the list.
- **Finding and moving fonts**: Search by filename or font name. Click a match or use the arrow keys and Enter. **仅等宽字体** (monospace only) also filters portable fonts. When moving the application folder, keep the font files in the same locations relative to `LineSum.exe`.
- **行样式与窗口**: Choose rules or row fills. Enable **分组变色** to tint the input column by section without changing the results. Adjust editor opacity and each theme’s soft shadow color, size and strength. Maximizing or going full screen hides the shadow.

The remaining tabs cover input and calculation, result hover cards, a quick reference with copyable examples, and About. About links to [this version by zixuan203344](https://github.com/zixuan203344/LineSum) and the [original Facit by mangefox](https://github.com/mangefox/facit).

## Supported units

Type `1 naut`, `1海`, `1 haili` or `1 hl` to find 海里 (nmi). Suggestions show the Chinese name alongside the symbol. After `转`, `as`, `to` or `→`, compatible alternatives to the evaluated source unit are listed with common targets first. For example, `6 nmi / 2 h 转` lists speeds, not times. Use the arrow keys, Tab, or a click to select. Enter still commits an already valid value such as `5 min`.

Unit names and constants are reserved. Rename variables such as `hours` to `work_hours` in older notebooks. `NM` and `nmi` mean nautical miles; `nm` means nanometers.

| Family | Units and aliases |
| --- | --- |
| Currency | `$`, `USD`, `€`, `EUR`, `SEK`, `kr`, `GBP`, `¥`, `CNY`, `元`, `千元`, `万元`, `亿元` |
| Time | years (365 days), months (30 days), weeks, days, hours, minutes, seconds and common abbreviations |
| Distance | km, m, cm, mm, μm, nm, pm, nmi, mi, yd, ft, in and long-form names |
| Area | m², km², cm², ft², ha, acre, 亩 |
| Volume | m³, L, mL, ft³, US liquid gallons |
| Weight | kg, g, mg, lb/lbs and long-form names |
| Speed | `km/h`, `km/hr`, `m/s`, `mph`, `kn`, `ft/s`, `km/s` |
| Temperature | `℃`, `°C`, `℉`, `°F`, `K` (lowercase `k` still means a thousand) |

`100+10%` gives 110 and `100元×13%` gives 13 yuan. Successive percentage increases compound: `100+10%+5%` gives 115.5. Temperature conversions account for offsets: `32°F to °C` gives 0 °C and `100°C to K` gives 373.15 K. Subtracting two temperatures gives the difference in kelvins. Adding absolute temperatures or entering a temperature below absolute zero produces an error.

Addition and subtraction interpret bare numbers in the matching base unit: metres, grams, seconds, metres per second, square metres, cubic metres or the relevant currency. For example, `1 km + 500` gives 1.5 km. In mixed CNY expressions the base and display unit is yuan: `11,000 + 60,000 + 200万元` gives 2,071,000 yuan. With explicit units the first unit determines the display. Statistics and document totals follow the same base-unit rules; document totals always normalize CNY to yuan. Incompatible sums, different currencies and unsupported compound units give errors rather than silently discarding units.

Settings are immediately to the left of the pin toggle in the title bar. Each theme has independent colors for local variables, globals and units. Assigning to a constant flashes a warning in the status bar.

## Files and autosave

New installations save to `LineSum.txt` beside the executable. If it is absent, an existing `facit.txt` is used in place without renaming or copying it. In **文件与保存**, type an absolute `.txt` path or browse for a file or an existing folder. Confirm with **确定** to validate and switch to the new copy. A folder keeps the current filename. Use **列表** on the title bar to toggle the file list. LineSum remembers the last active file. Back up your `.txt` files when upgrading; settings, file list, caret positions, locks and history are stored separately in the local user profile.

Press `Ctrl+Shift+F` to toggle the file list. Create a file, add multiple `.txt` files or add a folder’s top-level text files. Click to select; double-click to open and edit **that file**. Right-click or use **…** to rename it, copy its path, or archive and restore it. Archiving only changes its list category. Removing an entry keeps the file on disk; moving it to the Windows Recycle Bin is a separate action for local fixed drives.

Click **大纲** (Outline) to the right of **列表** to browse the current document’s sections. Click a title to jump to its divider, double-click to fold or expand the section, or right-click to rename it. The two sidebars toggle independently. When both are open, the file list sits to the left of the outline.

The window widens when you open a sidebar and returns to its previous width when you close it. If the window is maximized or the workspace is too narrow, the editor and results retain their width and you can scroll horizontally.

**Import** replaces the current document’s text without switching files. Unlock protected rows first; `Ctrl+Z` undoes the import. **Export** writes a snapshot without changing the autosave path.

## Keyboard shortcuts

This guide uses the default key bindings. Change the dictation shortcut under **设置 → 语音**. For other shortcuts, use **设置 → 常规 → 快捷键**. If a shortcut is already in use, LineSum flags the conflict. Standard text commands such as cut and paste keep their usual shortcuts.

| Shortcut | Action |
| --- | --- |
| `F9` | Start or stop dictation when speech input is enabled |
| `Ctrl+D` | Insert a duplicate below the current line, even with only part of the line selected. The clipboard stays unchanged. |
| `F2` | Rename the focused divider |
| `Ctrl+Shift+F` | Show or hide the file list |
| `Ctrl+O` / `Ctrl+Shift+S` | Import / export text |
| `Ctrl+S` | Insert and copy a total |
| `Ctrl+Space` | Show completions |
| `Enter` | Split at the caret within a row. At the end, reuse a blank row below or insert one before the next expression. On a blank row, always insert a line. |
| `Shift+Enter` / `Ctrl+Enter` | Continue on a blank line below / split at the caret or selection |
| `Ctrl+F` | Find and replace |
| `Ctrl+U` | Convert compatible units in the current or selected rows |
| `Ctrl+Shift+X`, `Ctrl+Shift+Y`, `Ctrl+Shift+Z` | Assign the current result to X, Y or Z |
| `Ctrl+L` | Toggle a line lock |
| `Ctrl+/` / hold `Alt` | Append a comment / temporarily hide the row’s labels and comments |
| `Ctrl+C` / `Ctrl+Shift+C` | Copy the selection or row / copy the expression without labels and comments |
| `Ctrl+Z` / `Ctrl+Y` | Undo / redo |
| `Ctrl+Q` | Save and exit from the main window, even when Close minimizes |

## Build from source

Install the current stable Rust toolchain, then run:

```powershell
cargo run --release
```

Windows MSVC builds statically link the C runtime through [`.cargo/config.toml`](.cargo/config.toml). For offline dictation, also [build the speech worker](speech-engine/README.md).

## Quality checks

```powershell
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

The suite covers the calculation engine, Unicode text editing, unit conversions, financial tools, and headless egui interactions. Run the optional latency check with `cargo test --release --lib notebook_latency -- --ignored --nocapture`.

## License

[MIT](LICENSE)
