//! An opt-in assistant. No API keys, prompts from the editor or generated text
//! are included in the persisted settings (only user-written task templates).
mod config;
mod protocol;
#[cfg(test)]
mod tests;
mod ui;
#[cfg(windows)]
mod windows;

use super::{NotebookApp, editor, egui};
pub(super) use config::Settings;
use config::{Profile, Task};
use std::{
    collections::HashMap,
    ops::Range,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    time::{Duration, Instant},
};
pub(super) use ui::settings_ui;

#[cfg(not(windows))]
mod windows {
    use super::Profile;
    const ERROR: &str = "此版本的在线 AI 服务需要 Windows";
    pub fn read(_: &Profile) -> Result<String, String> {
        Err(ERROR.into())
    }
    pub fn save(_: &Profile, _: &str) -> Result<(), String> {
        Err(ERROR.into())
    }
    pub fn remove(_: &Profile) -> Result<(), String> {
        Err(ERROR.into())
    }
    pub fn exchange(
        _: &url::Url,
        _: &str,
        _: Option<&[u8]>,
        _: u32,
        _: impl FnMut(&[u8]) -> Result<(), String>,
    ) -> Result<(), String> {
        Err(ERROR.into())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Purpose {
    Models,
    Test,
    Ask,
}
struct Call {
    purpose: Purpose,
    profile: Profile,
    key: String,
    text: String,
    instruction: String,
    image: Option<PathBuf>,
    timeout: u32,
    stream: bool,
}

impl Call {
    fn run(
        mut self,
        cancel: &AtomicBool,
        mut emit: impl FnMut(String),
    ) -> Result<Vec<String>, String> {
        let list = self.purpose == Purpose::Models;
        let p = &self.profile;
        let target = protocol::endpoint(p, p.model.trim(), list, self.stream)?;
        if p.saved {
            self.key = windows::read(p)?;
        }
        if self.key.is_empty()
            && !matches!(target.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
        {
            return Err("请在 AI 服务中填写 API Key，并选择本次使用或保存到系统".into());
        }
        let headers = protocol::headers(p.protocol, &self.key, self.stream)?;
        let body = if list {
            None
        } else {
            Some(protocol::payload(
                p.protocol,
                p.model.trim(),
                &self.instruction,
                &self.text,
                self.image.as_deref(),
                self.stream,
            )?)
        };
        let mut decoder = protocol::Decoder::default();
        let mut models = Vec::new();
        windows::exchange(&target, &headers, body.as_deref(), self.timeout, |data| {
            if cancel.load(Ordering::Relaxed) {
                return Err("已取消".into());
            }
            if list {
                if models.len() + data.len() > protocol::MAX_BODY {
                    return Err("模型列表过长".into());
                }
                models.extend_from_slice(data);
                Ok(())
            } else {
                decoder.feed(p.protocol, data, &mut emit)
            }
        })?;
        if list {
            protocol::model_list(&models)
        } else {
            decoder.finish(p.protocol, emit)?;
            Ok(Vec::new())
        }
    }
}

enum Message {
    Text(String),
    Done(Result<Vec<String>, String>),
}
struct Job {
    purpose: Purpose,
    rx: Receiver<Message>,
    cancel: Arc<AtomicBool>,
    deadline: Instant,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

struct Origin {
    path: PathBuf,
    range: Range<usize>,
    original: String,
}
#[derive(Default)]
struct Review {
    open: bool,
    origin: Option<Origin>,
    task: Task,
    input: String,
    image: Option<PathBuf>,
    output: String,
    completed: bool,
    notice: String,
    destination: String,
}

#[derive(Default)]
pub(super) struct State {
    page: usize,
    selected: u64,
    route_task: Task,
    new_key: String,
    keys: HashMap<u64, String>,
    models: HashMap<u64, Vec<String>>,
    setup_notice: String,
    confirm_delete: bool,
    review: Review,
    job: Option<Job>,
}

impl State {
    pub(super) fn document_changed(&mut self) {
        // Even a blank target is ambiguous once more edits arrive.
        if self.review.open {
            self.review.origin = None;
        }
    }

    fn start(
        &mut self,
        ctx: &egui::Context,
        settings: &Settings,
        purpose: Purpose,
    ) -> Result<(), String> {
        if !settings.enabled || self.job.is_some() {
            return Err("请先启用服务或等待上次请求结束".into());
        }
        let asking = purpose == Purpose::Ask;
        let r = &mut self.review;
        let (p, model) = if asking {
            settings.resolve(r.task)?
        } else {
            let p = settings.profile(self.selected).ok_or("请选择服务商")?;
            (p, p.model.trim())
        };
        if !asking && !self.new_key.is_empty() {
            return Err("请先确认密钥的保存方式".into());
        }
        if asking && r.input.trim().is_empty() && r.image.is_none() {
            return Err("请输入内容或选择一张图片".into());
        }
        let mut profile = p.clone();
        profile.model = model.to_owned();
        let call = Call {
            purpose,
            profile,
            key: self.keys.get(&p.id).cloned().unwrap_or_default(),
            instruction: if asking {
                settings.prompt(r.task)
            } else {
                "请仅回答 OK".into()
            },
            text: if !asking {
                "OK".into()
            } else if r.input.trim().is_empty() {
                "请处理附图。".into()
            } else {
                r.input.clone()
            },
            stream: asking && settings.stream,
            timeout: settings.timeout.clamp(5, 300),
            image: if asking { r.image.clone() } else { None },
        };
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let ctx = ctx.clone();
        let viewport = ctx.viewport_id();
        let timeout = Duration::from_secs(call.timeout.into());
        std::thread::Builder::new()
            .name("linesum-ai".into())
            .spawn(move || {
                let mut last = Instant::now();
                let result = call.run(&flag, |delta| {
                    if asking && !flag.load(Ordering::Relaxed) {
                        let _ = tx.send(Message::Text(delta));
                        if last.elapsed() >= Duration::from_millis(50) {
                            ctx.request_repaint_of(egui::ViewportId::ROOT);
                            last = Instant::now();
                        }
                    }
                });
                if !flag.load(Ordering::Relaxed) {
                    let _ = tx.send(Message::Done(result));
                    ctx.request_repaint_of(egui::ViewportId::ROOT);
                    ctx.request_repaint_of(viewport);
                }
            })
            .map_err(|_| "无法启动后台任务")?;
        self.job = Some(Job {
            purpose,
            rx,
            cancel,
            deadline: Instant::now() + timeout,
        });
        if asking {
            r.output.clear();
            r.completed = false;
            r.notice.clear();
            r.destination = format!("{} · {model}", p.name);
        } else {
            self.setup_notice.clear();
        }
        Ok(())
    }

    fn cancel(&mut self, message: &str) {
        if let Some(job) = self.job.take() {
            if job.purpose == Purpose::Ask {
                self.review.notice = message.into();
                self.review.completed = false;
            } else {
                self.setup_notice = message.into();
            }
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.job else {
            return;
        };
        let now = Instant::now();
        if now >= job.deadline {
            self.cancel("请求超时，可重新发送");
            return;
        }
        ctx.request_repaint_after(job.deadline - now);
        let result = loop {
            match job.rx.try_recv() {
                Ok(Message::Text(chunk)) => self.review.output.push_str(&chunk),
                Ok(Message::Done(result)) => break result,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => break Err("后台任务已结束".into()),
            }
        };
        match job.purpose {
            Purpose::Models => {
                self.setup_notice = match result {
                    Ok(models) => {
                        let n = models.len();
                        self.models.insert(self.selected, models);
                        format!("已获取 {n} 个模型，请在模型列表选择")
                    }
                    Err(err) => err,
                }
            }
            Purpose::Test => {
                self.setup_notice = result.map_or_else(|err| err, |_| "连接成功，模型已响应".into())
            }
            Purpose::Ask => {
                let r = &mut self.review;
                r.completed = result.is_ok() && !r.output.trim().is_empty();
                r.notice = match result {
                    Err(e) => e,
                    Ok(_) if !r.completed => "未返回有效文本".into(),
                    Ok(_) => {
                        let trimmed = r.output.trim();
                        let content = if r.task.produces_expression() && trimmed.starts_with("```")
                        {
                            trimmed
                                .split_once('\n')
                                .and_then(|(_, v)| v.strip_suffix("```"))
                                .unwrap_or(trimmed)
                        } else {
                            trimmed
                        };
                        r.output = content.trim().replace("\r\n", "\n").replace('\r', "\n");
                        "请核对结果，确认后再写入".into()
                    }
                };
            }
        }
        self.job = None;
    }
}

impl NotebookApp {
    pub(super) fn open_ai(&mut self) {
        if !self.settings.ai.enabled || self.ime {
            return;
        }
        let range = if self.selection.is_empty() {
            self.book.range(self.row())
        } else {
            self.selection.clone()
        };
        let state = self.ai.get_or_insert_with(Default::default);
        if state.review.open {
            return;
        }
        let start = editor::byte_at(&self.document, range.start);
        let end = start + editor::byte_at(&self.document[start..], range.len());
        let mut review = Review {
            open: true,
            task: state.review.task,
            ..Default::default()
        };
        if end - start <= protocol::MAX_TEXT {
            review.input = self.document[start..end].to_owned();
            review.origin = Some(Origin {
                path: self.document_path.clone(),
                range,
                original: review.input.clone(),
            });
        } else {
            review.notice = "选区过长，请缩小选区或自行输入内容".into();
        }
        state.review = review;
        self.candidates.clear();
    }

    fn write_ai_result(&mut self, ctx: &egui::Context, below: bool) -> Result<(), String> {
        let review = &self.ai.as_ref().ok_or("未打开助手")?.review;
        let origin = review
            .origin
            .as_ref()
            .ok_or("原文已变动，请复制结果或重新选择")?;
        if !self.settings.ai.enabled
            || self.ime
            || !review.completed
            || review.output.trim().is_empty()
        {
            return Err("请等待输入或生成完成".into());
        }
        let range = origin.range.clone();
        let start = editor::byte_at(&self.document, range.start);
        let end = start + editor::byte_at(&self.document[start..], range.len());
        if origin.path != self.document_path
            || range.end > self.book.chars
            || self.document[start..end] != origin.original
        {
            return Err("原文已变动，请复制结果或重新选择".into());
        }
        let first = self.book.index(range.start);
        let last = self.book.index(range.end);
        if self.book.locks.range(first..=last).next().is_some() {
            return Err("请先解锁原文所在行，或复制结果".into());
        }
        let (target, text) = if below {
            let pos = self
                .book
                .range(
                    self.book
                        .index(range.end.saturating_sub(1).max(range.start)),
                )
                .end;
            (pos..pos, format!("\n{}", review.output))
        } else {
            (range, review.output.clone())
        };
        self.checkpoint(ctx);
        self.replace(ctx, target, &text);
        self.checkpoint(ctx);
        self.focus_editor = true;
        self.candidates.clear();
        Ok(())
    }

    pub(super) fn ai_window(&mut self, ctx: &egui::Context) {
        if !self.settings.ai.enabled {
            self.ai = None;
            return;
        }
        let Some(state) = &mut self.ai else {
            return;
        };
        state.poll(ctx);
        if !state.review.open {
            return;
        }
        if let Some(below) = state.review_ui(ctx, &self.settings.ai) {
            let answer = self.write_ai_result(ctx, below);
            if let Some(state) = &mut self.ai {
                match answer {
                    Ok(()) => state.review.open = false,
                    Err(err) => state.review.notice = err,
                }
            }
        }
    }
}
