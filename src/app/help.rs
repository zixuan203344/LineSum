//! Short, paged reference. Examples are copied literally, never inserted into
//! the active calculation or folded groups without an explicit paste.
use super::HelpPage;
use crate::app::shortcuts::{Action, Bindings};
use crate::syntax::settings_group;
use eframe::egui::{self, RichText, Ui};
use std::time::{Duration, Instant};

fn guide(ui: &mut Ui, title: &str, rows: &[(&str, &str)]) {
    settings_group(ui, title, |ui| {
        ui.spacing_mut().item_spacing = egui::vec2(10., 3.);
        let badge = egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(7, 2))
            .corner_radius(4.)
            .fill(ui.visuals().code_bg_color)
            .stroke(egui::Stroke::new(1_f32, ui.visuals().window_stroke.color));
        for &(key, description) in rows {
            ui.horizontal(|ui| {
                badge.show(ui, |ui| {
                    ui.set_width(112.);
                    ui.add(egui::Label::new(RichText::new(key).size(12.5).strong()).extend());
                });
                ui.add(egui::Label::new(RichText::new(description).size(13.)).wrap());
            });
        }
    });
}

fn examples(ui: &mut Ui, page: HelpPage, samples: [&str; 2]) {
    let lines = samples.iter().map(|s| s.lines().count()).max().unwrap_or(1);
    let height = 12. + 18. * lines as f32;
    let id = ui.id().with(("example-feedback", page));
    let feedback = ui.data(|d| d.get_temp::<(usize, Instant)>(id));
    let duration = Duration::from_millis(1200);
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), height),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.label(RichText::new("点示例复制").size(12.5).weak());
            let width = (ui.available_width() - ui.spacing().item_spacing.x) / 2.;
            for (index, source) in samples.iter().enumerate() {
                let text = match feedback {
                    Some((i, at)) if i == index && at.elapsed() < duration => {
                        ui.ctx()
                            .request_repaint_after(duration.saturating_sub(at.elapsed()));
                        RichText::new("已复制")
                            .color(ui.visuals().hyperlink_color)
                            .strong()
                    }
                    _ => RichText::new(*source).monospace().size(13.),
                };
                if ui
                    .add_sized([width, height], egui::Button::new(text))
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("复制示例，回到编辑区粘贴")
                    .clicked()
                {
                    ui.ctx().copy_text((*source).to_owned());
                    ui.data_mut(|d| d.insert_temp(id, (index, Instant::now())));
                    ui.ctx().request_repaint();
                }
            }
        },
    );
}

pub(super) fn input_help(ui: &mut Ui, page: HelpPage, keys: &Bindings) {
    let key = |action| {
        let label = keys.label(action);
        if label.is_empty() {
            "已禁用".to_owned()
        } else {
            label
        }
    };
    match page {
        HelpPage::Input => {
            guide(
                ui,
                "从第一行开始",
                &[
                    (
                        "实时计算",
                        "左侧写算式，右侧看结果。关闭实时计算后按 Enter 提交。",
                    ),
                    (
                        "Enter",
                        "行中拆行。行末优先进入下方空行，否则插行。空行再按则新增一行。",
                    ),
                    (
                        "续算与拆行",
                        &format!(
                            "向下插行续算（{}），强制拆行（{}）。",
                            key(Action::Carry),
                            key(Action::Split)
                        ),
                    ),
                    (
                        "自动补全",
                        &format!(
                            "显示候选（{}），上下键选词，Tab 接受，关闭（{}）。",
                            key(Action::Complete),
                            key(Action::Close)
                        ),
                    ),
                ],
            );
            guide(
                ui,
                "编辑与保护",
                &[
                    (
                        "标签与注释",
                        &format!(
                            "用 [ ] 标注文字，追加注释（{}），按住 Alt 临时隐藏。",
                            key(Action::Comment)
                        ),
                    ),
                    (
                        "复制到剪贴板",
                        &format!(
                            "复制选区或整行（{}），只复制算式（{}）。",
                            key(Action::Copy),
                            key(Action::CopyExpression)
                        ),
                    ),
                    (
                        "整行操作",
                        &format!(
                            "在下方复制当前行（{}）；删除选中整行（{}）。",
                            key(Action::Duplicate),
                            key(Action::DeleteLine)
                        ),
                    ),
                    (
                        "行锁",
                        &format!(
                            "锁定或解锁当前行（{}），也可单击左侧行号。",
                            key(Action::Lock)
                        ),
                    ),
                    (
                        "撤销与重做",
                        &format!(
                            "撤销（{}），重做（{}）。批量换算和替换可整体撤销。",
                            key(Action::Undo),
                            key(Action::Redo)
                        ),
                    ),
                ],
            );
            examples(ui, page, ["3500 × 12 = + 8000", "3[箱] × 12[件]"]);
        }
        HelpPage::Sections => {
            let rename = keys.label(Action::RenameGroup);
            let rename = if rename.is_empty() {
                "右键".to_owned()
            } else {
                format!("右键或 {rename}")
            };
            guide(
                ui,
                "分段与变量",
                &[
                    (
                        "分隔行  ---",
                        &format!("单独一行输入 ---。单击仅定位，双击折叠或展开，{rename}重命名。"),
                    ),
                    (
                        "局部  ·  @全局",
                        "普通变量只在本段生效，跨段定义和引用时都加 @。",
                    ),
                    (
                        "ans  ·  prev",
                        "引用本段最近的有效结果。变量与常量重名时状态栏会闪烁提示。",
                    ),
                    (
                        "快捷赋值",
                        &format!(
                            "X（{}）、Y（{}）、Z（{}）。工具栏双击赋值。",
                            key(Action::AssignX),
                            key(Action::AssignY),
                            key(Action::AssignZ)
                        ),
                    ),
                ],
            );
            guide(
                ui,
                "查找与替换",
                &[
                    (
                        "查找替换",
                        &format!(
                            "打开查找（{}）。可查输入、结果或仅选区，支持正则和区分大小写。",
                            key(Action::Find)
                        ),
                    ),
                    (
                        "定位匹配项",
                        &format!(
                            "下一处（{}），上一处（{}），关闭（{}）。",
                            key(Action::Next),
                            key(Action::Previous),
                            key(Action::Close)
                        ),
                    ),
                    (
                        "替换当前 / 全部",
                        "只替换未锁定的输入，结果只读。正则替换用 $1 引用分组。",
                    ),
                ],
            );
            examples(
                ui,
                page,
                [
                    "单价 = 12 元\n单价 × 8",
                    "@税率 = 0.13\n--- [二月]\n100 × @税率",
                ],
            );
        }
        HelpPage::Formulas => {
            guide(
                ui,
                "科学计算与进制",
                &[
                    (
                        "DEG  ·  RAD",
                        "切换角度与弧度，三角函数及反函数随模式重新计算。",
                    ),
                    (
                        "显示进制",
                        "DEC 十进制、HEX 十六、OCT 八、BIN 二，只改变显示。",
                    ),
                    (
                        "0x  ·  0o  ·  0b",
                        "分别输入十六、八、二进制数。无前缀按十进制读取。",
                    ),
                    (
                        "函数速查",
                        "右下角可搜中英文名称。点名称包裹选区，点示例插入。",
                    ),
                    (
                        "参数与常量",
                        "多参数用分号，如 pow(2;10)。悬停常量按钮查看含义和数值。",
                    ),
                ],
            );
            guide(
                ui,
                "行内公式",
                &[
                    ("$...$", "包裹 LaTeX 作为注释，不参与计算。$48 仍表示美元。"),
                    (
                        "光标进出",
                        "移入显示源码，移出自动排版。未支持的语法保留原文。",
                    ),
                ],
            );
            examples(ui, page, ["hex(0b1010 + 0o7)", r"1 / 2  $\frac{1}{2}$"]);
        }
        HelpPage::Accounts => {
            guide(
                ui,
                "单位换算",
                &[
                    (
                        "海里  ·  nmi",
                        "中英文可混用。输入「1 海」「1 hl」「1 haili」可补全海里。",
                    ),
                    (
                        "转  ·  as  ·  to",
                        "输入「转」只列出可换算的单位。不提供外汇汇率。",
                    ),
                    (
                        "换算工具",
                        &format!(
                            "换算当前行或选中行（{}）；无单位数值按左侧单位解释。",
                            key(Action::Units)
                        ),
                    ),
                    (
                        "混合加减",
                        "纯数字按基础单位计：1 公里 + 500 得 1.5 公里，1 万元 + 1 得 10001 元。",
                    ),
                ],
            );
            guide(
                ui,
                "结果与核账",
                &[
                    (
                        "求和",
                        &format!(
                            "合计各行末尾结果并复制（{}），跳过旧的 [合计] 行。",
                            key(Action::Total)
                        ),
                    ),
                    ("金额", "查看人民币大小写，调整千分位和小数位后复制。"),
                    ("右侧结果", "单击复制，悬停看读数和金额，右键查看完整步骤。"),
                    ("精度  − / +", "右上角可选 0 到 8 位小数，不改变中间值。"),
                    ("历史", "回车提交后记录。单击插入原式，右键复制结果。"),
                ],
            );
            examples(ui, page, ["100元 × 13%", "32°F 转 摄氏度"]);
        }
        HelpPage::Files => {
            guide(
                ui,
                "常规  /  文件与保存",
                &[
                    (
                        "自动保存",
                        concat!("新建默认 ", env!("APP_BRAND"), ".txt，兼容原 facit.txt。"),
                    ),
                    (
                        "更改保存位置",
                        "输入或浏览选择新路径，确认后另存并切换，保留原文件。",
                    ),
                    (
                        "文件列表",
                        &format!(
                            "显示或收起列表（{}），双击文件切换算式。",
                            key(Action::Files)
                        ),
                    ),
                ],
            );
            guide(
                ui,
                "管理文档",
                &[
                    ("添加", "可多选 .txt 文件，也可添加文件夹，不含子文件夹。"),
                    ("右键管理", "可重命名、复制路径、存档或移出存档。"),
                    (
                        "存档与移除",
                        "只改变列表。选择「删除到回收站」才会移走原文件。",
                    ),
                ],
            );
            guide(
                ui,
                "导入与导出",
                &[
                    (
                        "导出",
                        &format!("导出 UTF-8 文本副本（{}）。", key(Action::Export)),
                    ),
                    (
                        "导入",
                        &format!(
                            "导入（{}）会替换当前文档，请先解锁。可撤销（{}）。",
                            key(Action::Import),
                            key(Action::Undo)
                        ),
                    ),
                ],
            );
        }
        HelpPage::Desktop => {
            guide(
                ui,
                "外观设置",
                &[
                    ("主题配色", "可输入 HEX（# 可省略）或 RGB 数值自定义颜色。"),
                    (
                        "字体与行距",
                        "输入字体名筛选。中文、数字和程序界面可分别设置。",
                    ),
                    ("表达式字号", "滚轮微调 1，Ctrl+滚轮调 5。"),
                    (
                        "行样式与窗口",
                        "分组变色只作用于输入区。阴影颜色、大小和深浅可调。",
                    ),
                ],
            );
            guide(
                ui,
                "常规  /  启动与窗口",
                &[
                    (
                        "开机自启动",
                        "勾选后，当前用户登录 Windows 时自动打开本程序。",
                    ),
                    (
                        "自动检查更新",
                        "启动时在后台检查新版本，也可到「关于」手动检查。",
                    ),
                    ("置顶与贴边", "启用贴边后，失焦收起，移入边条恢复。"),
                    (
                        "关闭主窗口",
                        &format!(
                            "默认退出，也可选最小化。保存并退出（{}）。",
                            key(Action::Quit)
                        ),
                    ),
                    (
                        "系统托盘",
                        "运行时常驻；单击恢复，右键可置顶、设置或保存退出。",
                    ),
                ],
            );
            guide(
                ui,
                "常规  /  快捷键",
                &[(
                    "自定义按键",
                    "每项可单独开关或改键。全局热键（默认 F8）唤起到末行，再按收起。",
                )],
            );
        }
    }
}
