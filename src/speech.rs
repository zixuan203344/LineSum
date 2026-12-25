//! Opt-in dictation. No device, model, helper process or network is touched
//! on startup. Only finalized segments cross from recognition to the UI.
mod capture;
mod cloud;
mod local;
mod models;
mod parse;
mod session;
mod ui;

use eframe::egui;
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
enum Route {
    #[default]
    Local,
    Cloud,
    LocalFirst,
    CloudFirst,
}

impl Route {
    fn label(self) -> &'static str {
        match self {
            Self::Local => "仅本地离线",
            Self::Cloud => "仅在线 API",
            Self::LocalFirst => "本地优先 · 在线备用",
            Self::CloudFirst => "在线优先 · 本地备用",
        }
    }

    fn order(self) -> &'static [Backend] {
        use Backend::*;
        match self {
            Self::Local => &[Local],
            Self::Cloud => &[Cloud],
            Self::LocalFirst => &[Local, Cloud],
            Self::CloudFirst => &[Cloud, Local],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Backend {
    Local,
    Cloud,
}

impl Backend {
    fn label(self) -> &'static str {
        match self {
            Self::Local => "本地",
            Self::Cloud => "在线",
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Settings {
    pub(crate) enabled: bool,
    route: Route,
    model: models::Model,
    custom: bool,
    folder: String,
    dashscope: bool,
    endpoint: String,
    api_model: String,
    #[serde(skip)]
    key: String,
    math: bool,
    sum: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: false,
            route: Route::Local,
            model: Default::default(),
            custom: false,
            folder: String::new(),
            dashscope: true,
            endpoint: cloud::DASH_URL.into(),
            api_model: cloud::DASH_MODEL.into(),
            key: String::new(),
            math: true,
            sum: false,
        }
    }
}

impl Settings {
    fn folder(&self) -> PathBuf {
        if self.custom {
            PathBuf::from(self.folder.trim())
        } else {
            self.model.folder()
        }
    }

    fn check_api(&self) -> Result<(), String> {
        if self.dashscope && self.key.trim().is_empty() {
            return Err("请先在设置 → 语音填写百炼 API Key".into());
        }
        if self.api_model.trim().is_empty() {
            return Err("请填写在线语音模型名".into());
        }
        cloud::parse_endpoint(self.dashscope, self.endpoint.trim()).map(|_| ())
    }
}

#[derive(Default)]
struct Draft {
    parser: parse::Parser,
    math: bool,
    expression: String,
    transcript: String,
    latest: String,
    source: String,
    issue: String,
    failed: Option<String>,
    skipped: usize,
    edited: bool,
    open: bool,
}

impl Draft {
    fn append(&mut self, backend: Backend, text: &str, fallback: bool) {
        let text = text.trim();
        self.source = format!(
            "{}{}",
            backend.label(),
            if fallback { "（备用）" } else { "" }
        );
        self.latest = text.to_owned();
        if !self.transcript.is_empty() {
            self.transcript.push('\n');
        }
        self.transcript.push_str(text);
        if self.math {
            self.expression.push_str(&self.parser.feed(text));
        } else {
            self.expression.push_str(text);
        }
    }
}

enum Progress {
    Bytes(u64),
    Done(Result<String, String>),
}

struct Task {
    cancel: Arc<AtomicBool>,
    progress: mpsc::Receiver<Progress>,
}

impl Drop for Task {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

#[derive(Default)]
pub(crate) struct Speech {
    session: Option<session::Session>,
    draft: Draft,
    task: Option<Task>,
    notice: String,
}

impl Speech {
    #[cfg(test)]
    pub(crate) fn simulate_dictation(&mut self, segments: &[&str]) -> String {
        self.draft.math = true;
        for segment in segments {
            self.draft.append(Backend::Local, segment, false);
        }
        self.draft.expression.clone()
    }

    pub(crate) fn toggle(&mut self, ctx: &egui::Context, settings: &Settings) {
        if !settings.enabled {
            return;
        }
        self.draft.open = true;
        if let Some(active) = &self.session {
            active.stop();
            return;
        }
        // Resume an intact batch after F9 without resetting the parser, e.g.
        // if recording paused between an operator and its next operand.
        if self.draft.edited {
            self.draft.issue = "请先插入或清空手动修改过的算式，再开始新一批。".into();
            return;
        }
        if !self.draft.transcript.is_empty() {
            self.start(ctx, settings);
            return;
        }
        self.draft = Draft {
            math: settings.math,
            open: true,
            ..Default::default()
        };
        self.draft.parser.set_sum(settings.sum && settings.math);
        self.start(ctx, settings);
    }

    fn start(&mut self, ctx: &egui::Context, settings: &Settings) {
        self.draft.failed = None;
        self.draft.issue.clear();
        match session::Session::start(ctx.clone(), settings.clone()) {
            Ok(s) => self.session = Some(s),
            Err(e) => self.draft.issue = e,
        }
    }

    pub(crate) fn poll(&mut self, ctx: &egui::Context) {
        use session::Event;
        if let Some(active) = &self.session {
            for _ in 0..32 {
                match active.events.try_recv() {
                    Ok(Event::Result(backend, text, fallback)) => {
                        self.draft.append(backend, &text, fallback)
                    }
                    Ok(Event::Failure(e)) => {
                        self.draft.failed = Some(e);
                        self.draft.open = true;
                    }
                    Ok(Event::Error(e)) => {
                        self.draft.issue = e;
                        self.draft.open = true;
                    }
                    Ok(Event::End) => {
                        self.session = None;
                        self.draft.open = true;
                        return;
                    }
                    Err(mpsc::TryRecvError::Empty) => return,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.session = None;
                        self.draft.issue = "语音线程意外停止，请核对已识别内容".into();
                        self.draft.open = true;
                        return;
                    }
                }
            }
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unconfigured_cloud_fails_before_capture() {
        let cfg = Settings {
            enabled: true,
            route: Route::Cloud,
            ..Default::default()
        };
        let mut speech = Speech::default();
        speech.toggle(&egui::Context::default(), &cfg);
        assert!(speech.session.is_none());
        assert!(speech.draft.open && speech.draft.issue.contains("API Key"));
    }

    #[test]
    fn opt_in_only_and_key_never_persisted() {
        let mut config: Settings = serde_json::from_str("{}").unwrap();
        assert!(!config.enabled);
        assert_eq!(config.route, Route::Local);
        config.key = "session-only-key".into();
        let json = serde_json::to_string(&config).unwrap();
        assert!(!json.contains("session-only-key"));
        let cfg: Settings = serde_json::from_str(&json).unwrap();
        assert!(cfg.key.is_empty());
        let mut state = Speech::default();
        state.toggle(&egui::Context::default(), &config);
        assert!(state.session.is_none() && !state.draft.open);
    }
}
