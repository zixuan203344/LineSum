//! The file list is an index, not a folder mirror. Archiving and unlinking
//! never move a file. Switching always verifies and saves the old sheet first.
use super::*;
use crate::chrome::portable_document_path;
use crate::syntax::settings_group;
use std::{collections::HashSet, fs, path::Path, time::SystemTime};

mod disk;
mod sidebar;
const KEY: &str = "facit-files-v1";

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Entry {
    path: PathBuf,
    archived: bool,
    locks: Vec<(usize, String)>,
    caret: Option<usize>,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub(super) struct Library {
    shown: bool,
    active: Option<PathBuf>,
    entries: Vec<Entry>,
    // A blank sheet created after removing the last entry has no disk file
    // until the user edits it. Don't warn about it on the next launch.
    fresh: bool,
    #[serde(skip)]
    archived: bool,
    #[serde(skip)]
    pending: Option<Action>,
    #[serde(skip)]
    dialog: Option<Dialog>,
    #[serde(skip)]
    stamp: Option<(u64, SystemTime)>,
}

enum Action {
    New,
    Add,
    AddFolder,
    SaveAs,
    Hide,
    Open(PathBuf),
    Rename(PathBuf),
    Archive(PathBuf),
    Restore(PathBuf),
    Remove(PathBuf),
    Delete(PathBuf),
    CopyPath(PathBuf),
}

enum Dialog {
    Name(PathBuf, String, bool),
    Confirm(PathBuf, bool),
    Overwrite(PathBuf),
    Error(String),
    FailedExit(String),
    Discard,
}

fn name(path: &Path) -> &str {
    path.file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("未命名.txt")
}

fn stamp(path: &Path) -> Option<(u64, SystemTime)> {
    let m = path.metadata().ok()?;
    Some((m.len(), m.modified().ok()?))
}

fn path_key(path: &Path) -> String {
    let text = path.to_string_lossy();
    if cfg!(windows) {
        text.replace('/', "\\").to_lowercase()
    } else {
        text.into_owned()
    }
}

fn same_path(a: &Path, b: &Path) -> bool {
    a == b || cfg!(windows) && path_key(a) == path_key(b)
}

fn folder(path: &Path) -> PathBuf {
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_owned)
        .unwrap_or_else(|| {
            portable_document_path()
                .parent()
                .unwrap_or(Path::new("."))
                .to_owned()
        })
}

fn unused(folder: &Path) -> Result<PathBuf, String> {
    for i in 1..=10000 {
        let file = if i == 1 {
            "未命名.txt".to_owned()
        } else {
            format!("未命名 {i}.txt")
        };
        let path = folder.join(file);
        if !path
            .try_exists()
            .map_err(|e| format!("无法访问保存目录：{e}"))?
        {
            return Ok(path);
        }
    }
    Err("请另选保存目录".into())
}

impl Library {
    fn entry(&mut self, path: &Path) -> &mut Entry {
        let index = self
            .entries
            .iter()
            .position(|e| same_path(&e.path, path))
            .unwrap_or_else(|| {
                self.entries.push(Entry {
                    path: path.to_owned(),
                    ..Default::default()
                });
                self.entries.len() - 1
            });
        &mut self.entries[index]
    }

    fn add(&mut self, paths: impl IntoIterator<Item = PathBuf>) -> usize {
        let mut known: HashSet<_> = self.entries.iter().map(|e| path_key(&e.path)).collect();
        let before = self.entries.len();
        self.entries.extend(
            paths
                .into_iter()
                .filter(|p| p.is_absolute() && disk::is_txt(p) && known.insert(path_key(p)))
                .map(|path| Entry {
                    path,
                    ..Default::default()
                }),
        );
        self.entries.len() - before
    }

    pub(super) fn write_document(&mut self, path: &Path, document: &str) -> Result<(), String> {
        if path.as_os_str().is_empty() {
            return Err("请先选择保存位置".into());
        }
        if self.fresh {
            disk::create(path, document)?;
            self.fresh = false;
        } else {
            if self.stamp.is_some() && stamp(path) != self.stamp {
                return Err("文件已在外部更改或移走，请另存为新文件。".into());
            }
            disk::save(path, document)?;
        }
        self.stamp = stamp(path);
        Ok(())
    }

    pub(super) fn settings_ui(&mut self, ui: &mut egui::Ui, path: &Path) {
        settings_group(ui, "自动保存位置", |ui| {
            ui.label(egui::RichText::new(name(path)).strong());
            ui.add(egui::Label::new(path.display().to_string()).wrap());
            ui.horizontal_wrapped(|ui| {
                if ui.button("更改保存位置…").clicked() {
                    self.pending = Some(Action::SaveAs);
                }
                if ui.button("复制路径").clicked() {
                    ui.ctx().copy_text(path.display().to_string());
                }
            });
            ui.weak("更改位置会另存一份 .txt 并切换到新文件，原文件保留。下次启动继续上次的文件。");
        });
        settings_group(ui, "文件管理", |ui| {
            if ui.checkbox(&mut self.shown, "显示文件列表").changed() {
                ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button("新建…").clicked() {
                    self.pending = Some(Action::New);
                }
                if ui.button("添加文件…").clicked() {
                    self.pending = Some(Action::Add);
                }
                if ui.button("添加文件夹…").clicked() {
                    self.pending = Some(Action::AddFolder);
                }
            });
            ui.weak("可多选 .txt 文件。添加文件夹只列出该目录内的文本文件。双击文件打开，右键可改名、存档或移除。");
        });
        if self.pending.is_some() {
            // Move the native dialog back to the main viewport.
            ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
        }
    }
}

impl NotebookApp {
    pub(super) fn load_files(storage: Option<&dyn eframe::Storage>, settings: Settings) -> Self {
        let saved = storage.and_then(|s| eframe::get_value::<Library>(s, KEY));
        let legacy = saved.is_none();
        let mut files = saved.unwrap_or_default();
        files
            .entries
            .retain(|e| e.path.is_absolute() && disk::is_txt(&e.path));
        let portable = portable_document_path();
        let mut path = files
            .active
            .take()
            .filter(|p| p.is_absolute() && disk::is_txt(p))
            .unwrap_or_else(|| portable.clone());
        let mut warning = None;
        let mut initial = false;
        let blank = std::mem::take(&mut files.fresh);
        let text = match disk::read(&path) {
            Ok(text) => text,
            Err(_) if blank && matches!(path.try_exists(), Ok(false)) => {
                files.fresh = true;
                String::new()
            }
            Err(_) if legacy && path == portable && matches!(path.try_exists(), Ok(false)) => {
                initial = true;
                files.fresh = true;
                storage
                    .and_then(|s| eframe::get_value::<LegacyState>(s, eframe::APP_KEY))
                    .map_or_else(|| STARTER.to_owned(), |l| l.document)
            }
            Err(error) => {
                warning = Some(format!("{} 打开失败：{error}", name(&path)));
                // Never replace an unreadable document with starter text.
                if let Some((p, text)) = files
                    .entries
                    .iter()
                    .filter(|e| !e.archived && e.path != path)
                    .take(3)
                    .find_map(|e| disk::read(&e.path).ok().map(|t| (e.path.clone(), t)))
                {
                    path = p;
                    text
                } else {
                    path = unused(&folder(&portable)).unwrap_or_default();
                    files.fresh = true;
                    String::new()
                }
            }
        };
        let mut app = Self::from_document(clean_document(text), settings);
        app.document_path = path;
        app.files = files;
        if legacy && let Some(store) = storage {
            app.files.entry(&app.document_path).locks =
                eframe::get_value(store, "locked").unwrap_or_default();
        }
        app.restore_entry();
        if let Some(s) = storage {
            app.history = eframe::get_value(s, "history").unwrap_or_default();
        }
        if initial {
            app.dirty = Some(Instant::now());
        }
        if let Some(msg) = warning {
            app.set_status(msg);
        }
        app
    }

    fn remember(&mut self) {
        if self.document_path.as_os_str().is_empty() {
            return;
        }
        let entry = self.files.entry(&self.document_path);
        entry.caret = Some(self.caret);
        entry.locks = self
            .book
            .locks
            .iter()
            .map(|&i| (i, self.book.rows[i].source.clone()))
            .collect();
    }

    fn restore_entry(&mut self) {
        self.files.stamp = stamp(&self.document_path);
        let entry = self.files.entry(&self.document_path);
        for (n, line) in &entry.locks {
            if self.book.rows.get(*n).is_some_and(|r| r.source == *line) {
                self.book.locks.insert(*n);
            }
        }
        self.caret = entry.caret.unwrap_or(self.book.chars).min(self.book.chars);
        self.selection = self.caret..self.caret;
        self.files.archived = entry.archived;
    }

    pub(super) fn persist_files(&mut self, storage: &mut dyn eframe::Storage) {
        self.remember();
        self.files.active =
            (self.document_path != portable_document_path()).then(|| self.document_path.clone());
        eframe::set_value(storage, KEY, &self.files);
    }

    fn save_before_switch(&mut self) -> Result<(), String> {
        if self.ime {
            return Err("请先完成输入法组词。".into());
        }
        if self.dirty.is_some() {
            self.files
                .write_document(&self.document_path, &self.document)?;
            self.dirty = None;
        }
        self.remember();
        Ok(())
    }

    // Called after the native hide, including when the close event and last
    // keystroke arrive together. A rejected save must never silently quit.
    pub(super) fn finish_exit(&mut self, ctx: &egui::Context) {
        if self.dirty.is_none() || (self.document_path.as_os_str().is_empty() && !self.files.fresh)
        {
            return;
        }
        if let Err(error) = self.save_before_switch() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            self.show_settings = false;
            self.settings_viewport = None;
            self.quit_requested = false;
            if self.ime {
                self.set_status(error);
            } else {
                self.files.dialog = Some(Dialog::FailedExit(error));
            }
            ctx.request_repaint();
        }
    }

    fn load_sheet(&mut self, ctx: &egui::Context, path: PathBuf, text: String, fresh: bool) {
        self.document_path = path;
        self.document = clean_document(text);
        self.book = Notebook::default();
        self.book.configure(
            self.settings.angle,
            self.settings.radix,
            self.settings.precision,
        );
        self.book.edit(&self.document);
        self.book.calculate(self.settings.precision);
        self.files.fresh = fresh;
        self.restore_entry();
        self.dirty = None;
        self.search = Default::default();
        self.groups = Default::default();
        self.formulas = Default::default();
        self.galley = None;
        self.pending = None;
        self.preview = None;
        self.candidates.clear();
        self.hover = None;
        self.ime_caret = None;
        self.peek = None;
        self.status = None;
        egui::text_edit::TextEditState::default().store(ctx, editor_id());
        self.set_cursor(ctx, self.caret);
        ctx.request_repaint();
    }

    fn activate(&mut self, ctx: &egui::Context, path: PathBuf) -> Result<(), String> {
        if same_path(&self.document_path, &path) {
            self.focus_editor = true;
            return Ok(());
        }
        let text = disk::read(&path)?;
        self.save_before_switch()?;
        self.load_sheet(ctx, path, text, false);
        Ok(())
    }

    fn save_as(
        &mut self,
        ctx: &egui::Context,
        path: PathBuf,
        overwrite: bool,
    ) -> Result<(), String> {
        if self.ime {
            return Err("请先完成输入法组词。".into());
        }
        if !disk::is_txt(&path) {
            return Err("请选择 .txt 格式的文件。".into());
        }
        if same_path(&path, &self.document_path) {
            if self.files.fresh {
                self.dirty = Some(Instant::now());
            }
            self.save_before_switch()?;
            self.set_status("当前文件已保存");
            return Ok(());
        }
        if overwrite {
            disk::save(&path, &self.document)?;
        } else {
            disk::create(&path, &self.document)?;
        }
        self.remember();
        self.document_path = path;
        self.files.stamp = stamp(&self.document_path);
        self.files.fresh = false;
        self.files.archived = false;
        self.files.entry(&self.document_path).archived = false;
        self.dirty = None;
        self.remember();
        self.set_status(format!(
            "已切换自动保存位置：{}",
            self.document_path.display()
        ));
        ctx.request_repaint();
        Ok(())
    }

    fn rename_file(&mut self, path: &Path, new_name: &str) -> Result<(), String> {
        let active = same_path(&self.document_path, path);
        if active {
            if self.files.fresh {
                self.dirty = Some(Instant::now());
            }
            self.save_before_switch()?;
        }
        let target = disk::rename(path, new_name)?;
        if !same_path(path, &target) {
            self.files.entries.retain(|e| !same_path(&e.path, &target));
        }
        self.files.entry(path).path = target.clone();
        if active {
            self.document_path = target;
            self.files.stamp = stamp(&self.document_path);
        }
        self.set_status("文件已重命名");
        Ok(())
    }

    fn unlink(&mut self, ctx: &egui::Context, path: &Path, recycle: bool) -> Result<(), String> {
        let active = same_path(path, &self.document_path);
        let mut replacement = None;
        if active {
            self.save_before_switch()?;
            let next = self
                .files
                .entries
                .iter()
                .filter(|e| !e.archived && !same_path(&e.path, path))
                .find_map(|e| {
                    disk::read(&e.path)
                        .ok()
                        .map(|text| (e.path.clone(), text, false))
                });
            replacement = Some(match next {
                Some(sheet) => sheet,
                None => (unused(&folder(path))?, String::new(), true),
            });
        }
        if recycle {
            disk::recycle(path)?;
        }
        self.files.entries.retain(|e| !same_path(&e.path, path));
        if let Some((path, text, fresh)) = replacement {
            self.load_sheet(ctx, path, text, fresh);
        }
        self.set_status(if recycle {
            "已移到回收站"
        } else {
            "已从列表移除，原文件未删除"
        });
        Ok(())
    }

    fn perform(&mut self, ctx: &egui::Context, action: Action) -> Result<(), String> {
        let dialog = || {
            rfd::FileDialog::new()
                .set_directory(folder(&self.document_path))
                .add_filter(concat!(env!("APP_ZH"), " 文本文件"), &["txt"])
        };
        match action {
            Action::Hide => self.files.shown = false,
            Action::Open(path) => self.activate(ctx, path)?,
            Action::CopyPath(path) => {
                ctx.copy_text(path.display().to_string());
                self.set_status("已复制文件路径");
            }
            Action::Rename(path) => {
                let old = path
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                self.files.dialog = Some(Dialog::Name(path, old, true));
            }
            Action::Archive(ref path) | Action::Restore(ref path) => {
                let archive = matches!(action, Action::Archive(_));
                self.files.entry(path).archived = archive;
                if same_path(path, &self.document_path) {
                    self.files.archived = archive;
                }
                self.set_status(if archive {
                    "已存档，文件保留在原位置"
                } else {
                    "已移回文件列表"
                });
            }
            Action::Remove(path) => self.files.dialog = Some(Dialog::Confirm(path, false)),
            Action::Delete(path) => self.files.dialog = Some(Dialog::Confirm(path, true)),
            Action::New | Action::SaveAs => {
                let new = matches!(action, Action::New);
                let suggested = if new {
                    "未命名.txt"
                } else {
                    name(&self.document_path)
                };
                let title = if new {
                    "新建计算文档"
                } else {
                    "另存为并切换自动保存位置"
                };
                if let Some(mut path) = dialog()
                    .set_title(title)
                    .set_file_name(suggested)
                    .save_file()
                {
                    if path.extension().is_none() {
                        path.set_extension("txt");
                    }
                    if !disk::is_txt(&path) {
                        return Err("请使用 .txt 文件扩展名。".into());
                    }
                    if new {
                        self.save_before_switch()?;
                        disk::create(&path, "")?;
                        self.files.entry(&path).archived = false;
                        self.load_sheet(ctx, path, String::new(), false);
                        self.files.shown = true;
                    } else if !same_path(&path, &self.document_path)
                        && path.try_exists().map_err(|e| e.to_string())?
                    {
                        self.files.dialog = Some(Dialog::Overwrite(path));
                    } else {
                        self.save_as(ctx, path, false)?;
                    }
                }
            }
            Action::Add | Action::AddFolder => {
                let paths = if matches!(action, Action::AddFolder) {
                    let Some(dir) = dialog().set_title("添加文件夹中的 .txt 文件").pick_folder()
                    else {
                        return Ok(());
                    };
                    let mut paths = fs::read_dir(dir)
                        .map_err(|e| format!("无法列出文件：{e}"))?
                        .flatten()
                        .filter(|e| {
                            e.file_type().is_ok_and(|t| t.is_file()) && disk::is_txt(&e.path())
                        })
                        .map(|e| e.path())
                        .collect::<Vec<_>>();
                    paths.sort_unstable();
                    paths
                } else {
                    let Some(paths) = dialog().set_title("添加文件到列表（可多选）").pick_files()
                    else {
                        return Ok(());
                    };
                    paths
                };
                self.files.archived = false;
                let count = self.files.add(paths);
                self.files.shown = true;
                self.set_status(format!("已添加 {count} 个文件，忽略重复项"));
            }
        }
        Ok(())
    }

    pub(crate) fn toggle_files(&mut self, ctx: &egui::Context) {
        self.files.shown = !self.files.shown;
        ctx.request_repaint();
    }

    pub(crate) fn sheet_title(&self) -> String {
        format!(
            "{}{}",
            name(&self.document_path),
            if self.dirty.is_some() { " *" } else { "" }
        )
    }

    pub(super) fn files_panel(&mut self, ctx: &egui::Context) {
        if self.files.shown
            && let Some(action) = sidebar::show(
                ctx,
                &self.files.entries,
                &self.document_path,
                &mut self.files.archived,
                self.dirty.is_some(),
            )
        {
            self.files.pending = Some(action);
        }
    }

    pub(super) fn file_dialogs(&mut self, ctx: &egui::Context) {
        if let Some(action) = self.files.pending.take() {
            if let Err(e) = self.perform(ctx, action) {
                self.files.dialog = Some(Dialog::Error(e));
            }
            if self.files.dialog.is_some() && self.show_settings {
                self.show_settings = false;
                self.settings_viewport = None;
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
            ctx.request_repaint();
        }
        let Some(mut dialog) = self.files.dialog.take() else {
            return;
        };
        let mut confirm = false;
        let mut cancel = false;
        let modal = egui::Modal::new(egui::Id::new("file-operation")).show(ctx, |ui| {
            ui.set_width(365.);
            ui.spacing_mut().item_spacing.y = 9.;
            let label = match &mut dialog {
                Dialog::Name(path, draft, first) => {
                    ui.heading("重命名文件");
                    ui.weak(path.display().to_string());
                    let mut field = egui::TextEdit::singleline(draft)
                        .desired_width(f32::INFINITY)
                        .return_key(None)
                        .show(ui);
                    if std::mem::take(first) {
                        field.response.request_focus();
                        field.state.cursor.set_char_range(Some(CCursorRange::two(
                            CCursor::new(0),
                            CCursor::new(draft.chars().count()),
                        )));
                        field.state.store(ctx, field.response.id);
                    }
                    confirm = field.response.has_focus()
                        && ui.input(|i| {
                            i.key_pressed(Key::Enter)
                                && !i.events.iter().any(|e| matches!(e, Event::Ime(_)))
                        });
                    ui.weak("只需输入名称，自动补充 .txt 扩展名。");
                    "重命名"
                }
                Dialog::Confirm(path, delete) => {
                    ui.heading(if *delete {
                        "移到回收站？"
                    } else {
                        "从列表移除？"
                    });
                    ui.label(path.display().to_string());
                    ui.weak(if *delete {
                        "文件将离开原目录，可在 Windows 回收站恢复。"
                    } else {
                        "只移除列表记录，保留磁盘上的原文件。"
                    });
                    if *delete {
                        "移到回收站"
                    } else {
                        "从列表移除"
                    }
                }
                Dialog::Overwrite(path) => {
                    ui.heading("确认覆盖已有文件？");
                    ui.label(path.display().to_string());
                    ui.weak("目标文件的内容将被当前算式替换。");
                    "确认覆盖"
                }
                Dialog::Error(msg) => {
                    ui.heading("未完成操作");
                    ui.label(msg.as_str());
                    "知道了"
                }
                Dialog::FailedExit(msg) => {
                    ui.heading("保存失败，已暂停退出");
                    ui.label(msg.as_str());
                    "另存为…"
                }
                Dialog::Discard => {
                    ui.heading("放弃未保存的更改并退出？");
                    ui.label("本次未保存的编辑将丢失，磁盘上的文件保持不变。");
                    "放弃并退出"
                }
            };
            ui.horizontal(|ui| {
                if matches!(dialog, Dialog::FailedExit(_)) && ui.button("放弃更改…").clicked()
                {
                    self.files.dialog = Some(Dialog::Discard);
                    cancel = true;
                }
                if !matches!(dialog, Dialog::Error(_)) {
                    cancel |= ui.button("取消").clicked();
                }
                confirm |= ui.button(label).clicked();
            });
        });
        if !cancel && !modal.should_close() {
            if !confirm {
                self.files.dialog = Some(dialog);
                return;
            }
            let result = match dialog {
                Dialog::Name(path, text, _) => self.rename_file(&path, &text),
                Dialog::Confirm(path, delete) => self.unlink(ctx, &path, delete),
                Dialog::Overwrite(path) => self.save_as(ctx, path, true),
                Dialog::Error(_) => Ok(()),
                Dialog::FailedExit(_) => self.perform(ctx, Action::SaveAs),
                Dialog::Discard => {
                    self.dirty = None;
                    self.quit_requested = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    Ok(())
                }
            };
            if let Err(e) = result {
                self.files.dialog = Some(Dialog::Error(e));
            }
        }
        self.focus_editor = true;
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Default)]
    struct Memory(std::collections::HashMap<String, String>);
    impl eframe::Storage for Memory {
        fn get_string(&self, key: &str) -> Option<String> {
            self.0.get(key).cloned()
        }
        fn set_string(&mut self, key: &str, value: String) {
            self.0.insert(key.into(), value);
        }
        fn flush(&mut self) {}
    }

    #[test]
    fn switching_reloads_txt_isolates_names_and_locks_and_remembers_archive() {
        let ctx = egui::Context::default();
        let dir = std::env::temp_dir().join(format!(
            "linesum-test-files-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let a = dir.join("一月.txt");
        let b = dir.join("二月.TXT");
        let c = dir.join("汇总.txt");
        disk::create(&a, "@费率=10\n@费率+1").unwrap();
        disk::create(&b, "2+3").unwrap();
        let mut app = NotebookApp::default();
        app.load_sheet(&ctx, a.clone(), disk::read(&a).unwrap(), false);
        app.book.locks.insert(0);
        assert_eq!(
            app.files
                .add([b.clone(), b.clone(), a.clone(), dir.join("说明.md")]),
            1
        );
        app.replace(&ctx, app.book.chars..app.book.chars, "+4");
        assert!(app.dirty.is_some());
        app.perform(&ctx, Action::Open(b.clone())).unwrap();
        assert_eq!(disk::read(&a).unwrap(), "@费率=10\n@费率+1+4");
        assert_eq!(app.book.rows[0].labels, ["5"]);
        assert!(app.book.locks.is_empty());
        app.perform(&ctx, Action::Archive(a.clone())).unwrap();
        app.files.shown = true;
        app.save_as(&ctx, c.clone(), false).unwrap();
        assert_eq!(app.document_path, c);
        app.rename_file(&c, "存入").unwrap();
        let d = dir.join("存入.txt");
        assert_eq!(app.document_path, d);
        assert!(!c.exists());
        let mut memory = Memory::default();
        app.persist_files(&mut memory);
        let mut app = NotebookApp::load_files(Some(&memory), Settings::default());
        assert_eq!(app.document_path, d);
        assert!(app.files.shown && app.files.entry(&a).archived);
        app.activate(&ctx, a.clone()).unwrap();
        assert!(app.book.locks.contains(&0));
        assert_eq!(app.book.rows[1].labels, ["15"]);
        app.perform(&ctx, Action::Restore(a.clone())).unwrap();
        assert!(!app.files.entry(&a).archived);
        app.unlink(&ctx, &a, false).unwrap();
        assert!(a.is_file());
        assert_eq!(app.document_path, b);
        app.replace(&ctx, app.book.chars..app.book.chars, "+10");
        disk::save(&b, "外部更新，不能覆盖").unwrap();
        assert!(app.activate(&ctx, d.clone()).is_err());
        assert_eq!(app.document_path, b);
        assert_eq!(app.document, "2+3+10");
        assert_eq!(disk::read(&b).unwrap(), "外部更新，不能覆盖");
        assert!(app.dirty.is_some());
        app.quit_requested = true;
        let output = ctx.run(Default::default(), |ctx| app.finish_exit(ctx));
        let commands = &output.viewport_output[&egui::ViewportId::ROOT].commands;
        assert!(commands.contains(&egui::ViewportCommand::CancelClose));
        assert!(commands.contains(&egui::ViewportCommand::Visible(true)));
        assert!(!app.quit_requested);
        assert!(matches!(
            app.files.dialog.take(),
            Some(Dialog::FailedExit(_))
        ));
        assert!(app.dirty.is_some());
        app.save_as(&ctx, c.clone(), false).unwrap();
        assert_eq!(disk::read(&c).unwrap(), "2+3+10");
        app.unlink(&ctx, &b, false).unwrap();
        app.unlink(&ctx, &d, false).unwrap();
        app.unlink(&ctx, &c, false).unwrap();
        let placeholder = app.document_path.clone();
        assert!(!placeholder.exists());
        app.persist_files(&mut memory);
        let app = NotebookApp::load_files(Some(&memory), Settings::default());
        assert!(app.files.fresh && app.status.is_none());
        assert_eq!(app.document_path, placeholder);
        assert_eq!(disk::read(&b).unwrap(), "外部更新，不能覆盖");
        for p in [a, b, c, d] {
            fs::remove_file(p).unwrap();
        }
        fs::remove_dir(dir).unwrap();
    }
}
