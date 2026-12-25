<p align="center">
  <img src="assets/LineSum.png" width="88" alt="行算应用图标">
</p>

<h1 align="center">行算 · LineSum</h1>

<p align="center">像写笔记一样列算式，逐行看结果。</p>

<p align="center">
  <a href="README.zh-CN.md">使用手册</a> ·
  <a href="README.en.md">English</a> ·
  <a href="https://github.com/zixuan203344/LineSum/releases">所有版本</a> ·
  <a href="https://github.com/zixuan203344/LineSum/issues">反馈问题</a>
</p>

行算是一款原生桌面计算笔记本。左侧保留算式、变量和备注，右侧对齐显示结果。修改一处单价或税率，引用它的后续算式会一起更新。文档以普通 UTF-8 文本保存，日常计算无需联网。

## 下载行算 v0.1.4 · Windows x64

**[下载 LineSum.exe](https://github.com/zixuan203344/LineSum/releases/download/v0.1.4/LineSum.exe)** · [下载 ZIP 压缩包](https://github.com/zixuan203344/LineSum/releases/download/v0.1.4/LineSum-v0.1.4-windows-x64.zip) · [查看发布说明](https://github.com/zixuan203344/LineSum/releases/tag/v0.1.4)

两种下载方式任选其一。单文件版直接运行，ZIP 版先解压再运行 `LineSum.exe`，无需安装。

**整行删除**：点击右侧行号选中算式，按 `Delete` 删除整行。**系统托盘**：运行时图标常驻，单击恢复窗口，右键可隐藏、置顶、打开设置或保存并退出。

> **v0.1.4 更新**：按 `Ctrl+D` 将当前整行复制到下一行。双击分隔行折叠或展开，单击后按 `F2` 或右键重命名。在「设置 → 常规 → 快捷键」可逐项启用、禁用或更改按键。
>
> 在「设置 → 输入与计算 → 自动格式」切换「显示千分位」，已计算的算式会立即在 `1234567.89元` 和 `1,234,567.89元` 两种显示方式之间切换。复制、保存的原文和计算结果不变。
>
> Windows 下再次双击只会把原窗口带到前台，保留编辑位置。在「设置 → 常规 → 快捷键」启用 `F8`，可一键唤起并在末尾空行输入，再按收起。支持自定义按键。补全框最多显示 10 个完整候选。
>
> 「设置」在标题栏「置顶」左侧。可在「关于」检查更新，在「常规」编辑保存路径。下方截图及演示录制于 v0.1.0。
>
> 新增百分比运算（`100+10%` 得 110，`100元×13%` 得 13 元）、温度换算（`32°F 转 ℃` 得 0 ℃）和常用数学常量。长算式可自动折行；历史记录使用整行宽度，工具窗口按 `Esc` 关闭。启动时并行加载中文字体，Windows 可选静默启动到系统托盘。
>
> **混合加减已修正**：纯数字按基础单位计算，`11,000 + 60,000 + 200万元` 得 **2,071,000 元**，`1 公里 + 500` 得 **1.5 公里**。不兼容的单位或币种不再丢掉单位直接相加。详见[输入规则](README.zh-CN.md#输入规则)。

![行算主界面：左侧输入算式，右侧逐行显示结果](assets/screenshots/main.png)

## 从一张报价单开始

将下面几行粘贴到输入区。试着把第一行的税率从 `0.13` 调整为 `0.09`，观察两个分组的含税金额如何变化。

```text
@税率 = 0.13
--- [材料]
单价 = 125 元
数量 = 8
单价 × 数量 × (1 + @税率)
--- [加工]
单价 = 80 元
数量 = 3
单价 × 数量 × (1 + @税率)
```

初始含税金额分别为 **1,130 元**和 **271.20 元**。`单价`、`数量` 只在各自分组内有效；`@税率` 在同一份文档中跨组生效。单击分隔行只定位，双击可折叠或展开该组。

**操作演示**：修改税率后，两组金额同步更新；输入拼音补全中文单位，再用「转」选择换算目标。

![行算演示：税率联动计算、拼音补全和中文单位换算](assets/screenshots/demo.gif)

## 日常用法

| 用途 | 在输入区试一试 |
| --- | --- |
| 中英文换算 | `1 海里 转 m` → 1,852 m。输入 `hl` 或 `haili` 可补全「海里」，输入「转」后只推荐兼容单位。 |
| 分步计算 | `3500 × 12 = + 8000 = × 0.9` → 42,000、50,000、45,000。可单独复制每一步。 |
| 科学计算 | 在顶部选择 DEG，输入 `正弦(30) + cos(60)` → 1。 |
| 进制转换 | `hex(255)` → `0xFF`。顶部可切换十进制、十六进制、八进制、二进制。 |
| 公式注释 | `1 / 2  $\frac{1}{2}$` 的计算结果是 0.5。移入公式编辑源码，移出自动排版。`$48` 仍表示美元。 |

## 文档与设置

- **自动保存**：新用户默认使用程序旁的 `LineSum.txt`。升级时若仅有旧版 `facit.txt`，会直接沿用。可在「设置 → 常规 → 文件与保存」更改位置。
- **文件列表**：按 `Ctrl+Shift+F` 展开侧栏，双击切换文档，右键重命名、存档或移除。存档和移除不删除原文件。
- **外观**：六套主题，支持独立设置中文、数值与界面字体，以及分组底色、行间隔线、结果行号和窗口阴影。

<details>
<summary>查看独立设置窗口</summary>

设置窗口按内容最高的页面自动调整初始高度，切换标签时保持窗口大小。屏幕空间不足时可滚动查看。

**字体与行距**：分别选择数值、中文与程序界面字体。

![行算的独立设置窗口与分类标签](assets/screenshots/settings.png)

**主题配色**：六种主题可单独设置语法高亮颜色。

![行算主题和自定义高亮颜色](assets/screenshots/themes.png)

</details>

## 常用快捷键

下表列出默认按键。在「设置 → 常规 → 快捷键」中可逐项改键或恢复默认，按键冲突时会有提示。

| 快捷键 | 操作 | 快捷键 | 操作 |
| --- | --- | --- | --- |
| `Ctrl+D` | 在下一行插入当前行的副本 | `F2` | 重命名当前分隔行 |
| `Ctrl+空格` | 补全函数、变量和单位 | `Ctrl+F` | 查找与替换 |
| `Ctrl+U` | 单位换算 | `Ctrl+L` | 锁定或解锁当前行 |
| `Ctrl+S` | 合计并复制 | `Ctrl+Shift+S` | 导出文本副本 |
| `Ctrl+O` | 导入文本 | `Ctrl+Q` | 保存并退出 |

更多示例、金额工具、快捷键与功能边界见[中文使用手册](README.zh-CN.md)。

## 从源码构建

使用 Rust 稳定版。Windows 构建需要 MSVC 工具链及 Windows SDK。

```powershell
git clone https://github.com/zixuan203344/LineSum.git
cd LineSum
cargo build --release --locked
.\target\release\LineSum.exe
```

本地检查和可选的千行文档性能测试：

```powershell
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo test --release --locked --lib notebook_latency -- --ignored --nocapture
```

## 项目来源与许可

行算由 [zixuan203344](https://github.com/zixuan203344) 基于 [mangefox/Facit](https://github.com/mangefox/facit) 深度重构，使用 Rust 和 [egui](https://github.com/emilk/egui) 构建。沿用 [MIT 许可证](LICENSE)，保留原项目版权声明。
