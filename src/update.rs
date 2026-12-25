//! Checks run off the UI thread. Only the explicit install button can
//! request an executable, never a startup check or a link in release notes.
use eframe::egui::{self, RichText};
use semver::Version;
use serde::Deserialize;
use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, Sender, TryRecvError},
    time::{Duration, Instant},
};

#[cfg(windows)]
mod http;
mod install;

const CURRENT: &str = env!("CARGO_PKG_VERSION");
const RELEASES: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/releases");
const MAX_BYTES: usize = 64 * 1024 * 1024;
const START_DELAY: Duration = Duration::from_secs(3);

#[derive(Deserialize)]
struct Response {
    tag_name: String,
    body: Option<String>,
    draft: bool,
    prerelease: bool,
    assets: Vec<ReleaseFile>,
}
#[derive(Deserialize)]
struct ReleaseFile {
    name: String,
    browser_download_url: String,
    size: usize,
    digest: Option<String>,
    state: String,
}
#[derive(Debug, Clone)]
struct Asset {
    tag: String,
    size: usize,
    sha256: String,
}
#[derive(Debug)]
struct Release {
    version: Version,
    notes: String,
    asset: Option<Asset>,
}

fn parse_release(data: &[u8], current: &str) -> Result<Option<Release>, String> {
    let response: Response =
        serde_json::from_slice(data).map_err(|_| "无法识别 GitHub 的版本信息。")?;
    let tag = response.tag_name;
    let version = Version::parse(tag.strip_prefix(['v', 'V']).unwrap_or(&tag))
        .map_err(|_| "GitHub 发布标签不是有效的版本号。")?;
    let current = Version::parse(current).map_err(|_| "本地版本号无效。")?;
    if response.draft
        || response.prerelease
        || !version.pre.is_empty()
        || !version.cmp_precedence(&current).is_gt()
    {
        return Ok(None);
    }
    let url = format!("{RELEASES}/download/{tag}/LineSum.exe");
    let asset = response.assets.into_iter().find_map(|item| {
        if item.name != "LineSum.exe"
            || item.browser_download_url != url
            || item.state != "uploaded"
            || !(1..=MAX_BYTES).contains(&item.size)
        {
            return None;
        }
        let hash = item.digest.as_deref()?.strip_prefix("sha256:")?;
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        Some(Asset {
            tag: tag.clone(),
            size: item.size,
            sha256: hash.to_ascii_lowercase(),
        })
    });
    let notes = response.body.unwrap_or_default();
    let notes = if notes.trim().is_empty() {
        "该版本未提供更新说明。".to_owned()
    } else {
        let mut chars = notes.trim().chars();
        let mut text: String = chars.by_ref().take(12000).collect();
        if chars.next().is_some() {
            text.push_str("\n…完整说明请在发布页查看。");
        }
        text
    };
    Ok(Some(Release {
        version,
        notes,
        asset,
    }))
}

#[derive(Clone, Copy)]
enum Source<'a> {
    Latest,
    Asset(&'a str),
    SpeechModel(&'static str),
}

impl Source<'_> {
    fn endpoint(self) -> (String, String) {
        match self {
            Self::Latest => (
                "api.github.com".into(),
                "/repos/zixuan203344/LineSum/releases/latest".into(),
            ),
            Self::Asset(tag) => (
                "github.com".into(),
                format!("/zixuan203344/LineSum/releases/download/{tag}/LineSum.exe"),
            ),
            Self::SpeechModel(name) => (
                "github.com".into(),
                format!("/k2-fsa/sherpa-onnx/releases/download/asr-models/{name}.tar.bz2"),
            ),
        }
    }
}

// Share transport and the redirect allowlist, not the executable installer.
pub(crate) fn fetch_speech_model(
    name: &'static str,
    limit: usize,
    chunk: impl FnMut(&[u8]) -> Result<(), String>,
) -> Result<(), String> {
    if !name.starts_with("sherpa-onnx-")
        || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Err("语音模型资源名无效".into());
    }
    http::get(Source::SpeechModel(name), limit, chunk)
}

#[cfg(any(windows, test))]
fn trusted_redirect(url: &str) -> Option<(String, String)> {
    if !url.is_ascii() || url.bytes().any(|c| c <= 32 || c == 127 || c == b'\\') {
        return None;
    }
    let (host, path) = url.strip_prefix("https://")?.split_once('/')?;
    if !matches!(
        host,
        "release-assets.githubusercontent.com"
            | "objects.githubusercontent.com"
            | "github-releases.githubusercontent.com"
    ) {
        return None;
    }
    Some((host.to_owned(), format!("/{path}")))
}

#[cfg(not(windows))]
mod http {
    use super::Source;
    pub(super) fn get(
        src: Source<'_>,
        _: usize,
        _: impl FnMut(&[u8]) -> Result<(), String>,
    ) -> Result<(), String> {
        let _ = src.endpoint();
        if matches!(src, Source::SpeechModel(_)) {
            Err("当前系统请手动下载模型并选择解压后的文件夹。".into())
        } else {
            Err("当前系统请前往 GitHub 发布页查看新版。".into())
        }
    }
}

fn fetch_latest() -> Result<Option<Release>, String> {
    let mut data = Vec::new();
    http::get(Source::Latest, 2 * 1024 * 1024, |b| {
        data.extend_from_slice(b);
        Ok(())
    })?;
    parse_release(&data, CURRENT)
}

enum Event {
    Checked(Option<Release>),
    Progress(usize),
    Installed(PathBuf),
    Failed(String),
}

#[derive(Default)]
pub(crate) struct Updater {
    scheduled: Option<Instant>,
    job: Option<Receiver<Event>>,
    available: Option<Release>,
    received: Option<usize>,
    installed: Option<PathBuf>,
    checked: bool,
    error: Option<String>,
    details: bool,
    notify: bool,
    gate: install::InstallGate,
}

impl Drop for Updater {
    fn drop(&mut self) {
        self.gate.shutdown()
    }
}

impl Updater {
    pub(crate) fn schedule(&mut self, ctx: &egui::Context) {
        self.scheduled = Some(Instant::now() + START_DELAY);
        ctx.request_repaint_after(START_DELAY);
    }

    fn begin(&mut self, ctx: &egui::Context, asset: Option<Asset>) {
        if self.job.is_some() || self.installed.is_some() {
            return;
        }
        self.scheduled = None;
        self.error = None;
        if asset.is_none() {
            // A retry must not offer an asset from a superseded release.
            self.available = None;
            self.details = false;
        }
        self.received = asset.as_ref().map(|_| 0);
        self.notify = false;
        let (tx, rx) = mpsc::channel();
        let gate = self.gate.clone();
        let ctx = ctx.clone();
        let task = std::thread::Builder::new()
            .name("LineSum release".into())
            .spawn(move || {
                let result = match asset {
                    None => fetch_latest().map(Event::Checked),
                    Some(a) => download(&a, &tx, &ctx, &gate).map(Event::Installed),
                };
                let _ = tx.send(result.unwrap_or_else(Event::Failed));
                ctx.request_repaint_of(egui::ViewportId::ROOT);
            });
        match task {
            Ok(_) => self.job = Some(rx),
            Err(e) => self.finish(Event::Failed(format!("无法启动更新任务：{e}"))),
        }
    }

    fn finish(&mut self, event: Event) {
        if let Event::Progress(n) = event {
            self.received = Some(n);
            return;
        }
        self.job = None;
        self.received = None;
        match event {
            Event::Checked(info) => {
                self.checked = true;
                self.details = info.is_some();
                self.notify = self.details;
                self.available = info;
            }
            Event::Installed(backup) => {
                self.installed = Some(backup);
                self.notify = true;
                self.details = true;
            }
            Event::Failed(error) => {
                // Background check failures are quiet. A requested installation
                // failure should still be visible if the dialog was dismissed.
                self.notify = self.available.is_some();
                self.error = Some(error);
            }
            Event::Progress(_) => unreachable!(),
        }
    }

    pub(crate) fn poll(&mut self, ctx: &egui::Context, auto: bool) {
        if let Some(deadline) = self.scheduled {
            if !auto {
                self.scheduled = None;
            } else if Instant::now() >= deadline {
                self.begin(ctx, None);
            } else {
                ctx.request_repaint_after(deadline.saturating_duration_since(Instant::now()));
            }
        }
        while let Some(job) = &self.job {
            match job.try_recv() {
                Ok(event) => self.finish(event),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.finish(Event::Failed("网络任务已停止，请重试。".into()))
                }
            }
        }
    }

    pub(crate) fn notification(&mut self, ctx: &egui::Context) -> bool {
        if !self.notify {
            return false;
        }
        let Some(release) = &self.available else {
            return false;
        };
        let mut open = false;
        egui::Area::new(egui::Id::new("release-notice"))
            .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-28., 98.))
            .order(egui::Order::Foreground)
            .movable(false)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let action = if self.error.is_some() {
                            "更新未完成"
                        } else if self.installed.is_some() {
                            "已安装，重启生效"
                        } else {
                            "发现新版本"
                        };
                        ui.label(format!("{action}  v{}", release.version));
                        open = ui.button("查看详情").clicked();
                        if open || ui.button("稍后").clicked() {
                            self.notify = false;
                        }
                    });
                });
            });
        self.details = open;
        open
    }

    pub(crate) fn about_ui(&mut self, ui: &mut egui::Ui) {
        self.notify = false;
        let busy = self.job.is_some();
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    !busy && self.installed.is_none(),
                    egui::Button::new("检查更新"),
                )
                .clicked()
            {
                self.begin(ui.ctx(), None);
            }
            if let Some(backup) = &self.installed {
                ui.label("已安装，重新打开行算后生效")
                    .on_hover_text(backup.display().to_string());
            } else if let Some(loaded) = self.received {
                ui.label(format!("正在下载  {:.1} MB", loaded as f32 / 1048576.));
            } else if self.job.is_some() {
                ui.spinner();
                ui.weak("正在检查…");
            } else if self.error.is_some() {
                ui.colored_label(ui.visuals().error_fg_color, "更新未完成");
            } else if self.available.is_none() {
                ui.weak(if self.checked {
                    "没有可用的新版本"
                } else {
                    "从 GitHub Releases 获取正式版"
                });
            }
            if let Some(info) = &self.available {
                if ui.button(format!("查看 v{} 详情", info.version)).clicked() {
                    self.details = true;
                }
            } else if self.error.is_some() {
                ui.hyperlink_to("打开发布页", RELEASES);
            }
        });
        if let Some(error) = &self.error
            && !self.details
        {
            ui.weak(error);
        }
        if !self.details {
            return;
        }
        let Some(info) = &self.available else { return };
        let ctx = ui.ctx().clone();
        let mut close = false;
        let mut start = None;
        let modal = egui::Modal::new(egui::Id::new("linesum-release")).show(&ctx, |ui| {
            ui.set_width((ctx.screen_rect().width() - 68.).clamp(220., 470.));
            ui.spacing_mut().item_spacing.y = 8.;
            ui.heading(format!("行算 · LineSum  v{}", info.version));
            ui.weak(format!("当前运行版本 v{CURRENT}"));
            ui.separator();
            egui::ScrollArea::vertical()
                .max_height((ctx.screen_rect().height() - 266.).clamp(68., 240.))
                .show(ui, |ui| {
                    ui.add(egui::Label::new(&info.notes).wrap().selectable(true));
                });
            ui.separator();
            if let Some(backup) = &self.installed {
                ui.strong("更新已安装。请退出并重新打开行算。");
                ui.weak(format!("上个版本已备份至 {}", backup.display()));
            } else if let Some(asset) = &info.asset {
                if let Some(count) = self.received {
                    let progress = count as f32 / asset.size as f32;
                    ui.add(egui::ProgressBar::new(progress).show_percentage());
                    ui.weak(if count == asset.size {
                        "正在校验和安装…"
                    } else {
                        "可关闭此窗口继续计算，下载将在后台进行。"
                    });
                } else {
                    ui.weak("仅替换程序，保留原版本备份。重启生效，笔记与设置不变。");
                }
            } else {
                ui.weak("发布页未提供可校验的 LineSum.exe，请前往 GitHub 查看。");
            }
            if let Some(error) = &self.error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            ui.horizontal_wrapped(|ui| {
                if let Some(asset) = &info.asset
                    && self.installed.is_none()
                    && self.job.is_none()
                    && cfg!(all(windows, target_arch = "x86_64"))
                    && ui
                        .button(
                            RichText::new(format!(
                                "下载并更新  {:.1} MB",
                                asset.size as f32 / 1048576.
                            ))
                            .strong(),
                        )
                        .clicked()
                {
                    start = Some(asset.clone());
                }
                close = ui.button("关闭").clicked();
                ui.hyperlink_to("GitHub 发布页", RELEASES);
            });
        });
        if close || modal.should_close() {
            self.details = false;
        }
        if let Some(asset) = start {
            self.begin(&ctx, Some(asset));
        }
    }
}

fn download(
    asset: &Asset,
    tx: &Sender<Event>,
    ctx: &egui::Context,
    gate: &install::InstallGate,
) -> Result<PathBuf, String> {
    let mut data = Vec::with_capacity(asset.size);
    let mut last = Instant::now();
    http::get(Source::Asset(&asset.tag), asset.size, |b| {
        data.extend_from_slice(b);
        if last.elapsed() >= Duration::from_millis(150) || data.len() == asset.size {
            tx.send(Event::Progress(data.len()))
                .map_err(|_| "更新已取消")?;
            ctx.request_repaint_of(egui::ViewportId::ROOT);
            last = Instant::now();
        }
        Ok(())
    })?;
    let target = std::env::current_exe().map_err(|_| "无法定位当前程序。")?;
    install::install(&target, asset, &data, gate)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn response(tag: &str) -> serde_json::Value {
        json!({
            "tag_name": tag, "draft": false, "prerelease": false, "body":"- 新增换算\n- 修复字号",
            "assets":[{"name":"LineSum.exe","size":9999,"state":"uploaded",
                "digest":format!("sha256:{}","ad".repeat(32)),
                "browser_download_url":format!("{RELEASES}/download/{tag}/LineSum.exe")}]
        })
    }
    #[test]
    fn stable_versions_are_compared_numerically_and_prereleases_are_skipped() {
        let check = |tag: &str, current: &str| {
            parse_release(response(tag).to_string().as_bytes(), current).unwrap()
        };
        assert!(check("v0.1.0", "0.1.1-dev").is_none());
        assert!(check("0.1.2", "0.1.2").is_none());
        assert!(check("v0.1.2+4", "0.1.2+3").is_none());
        assert!(check("v0.1.1", "0.1.1-dev").is_some());
        assert!(check("v2.0.0-beta", "0.1.0").is_none());
        let r = check("v0.10.0", "0.9.2").unwrap();
        assert!(r.notes.contains("新增换算"));
        assert_eq!(r.asset.unwrap().size, 9999);
        for flag in ["draft", "prerelease"] {
            let mut obj = response("v1.0.0");
            obj[flag] = json!(true);
            assert!(
                parse_release(obj.to_string().as_bytes(), "0.1.0")
                    .unwrap()
                    .is_none()
            );
        }
    }

    #[test]
    fn absent_or_untrusted_assets_disable_one_click_install() {
        for (field, value) in [
            ("digest", json!(null)),
            ("digest", json!("sha256:ab")),
            ("size", json!(MAX_BYTES + 1)),
            ("size", json!(0)),
            ("name", json!("Other.exe")),
            ("state", json!("pending")),
            (
                "browser_download_url",
                json!("https://example.com/LineSum.exe"),
            ),
        ] {
            let mut obj = response("v1.0.0");
            obj["assets"][0][field] = value;
            let r = parse_release(obj.to_string().as_bytes(), "0.1.0")
                .unwrap()
                .unwrap();
            assert!(r.asset.is_none());
            assert!(!r.notes.is_empty());
        }
        assert!(
            trusted_redirect(
                "https://release-assets.githubusercontent.com/package/linesum.exe?token=example"
            )
            .is_some()
        );
        for url in [
            "http://objects.githubusercontent.com/test",
            "https://example.com/LineSum.exe",
            "https://release-assets.githubusercontent.com.invalid/",
            "https://objects.githubusercontent.com/\r\n",
        ] {
            assert!(trusted_redirect(url).is_none());
        }
        assert!(parse_release(b"{}", "0.1.0").is_err());
    }

    #[test]
    fn the_startup_check_is_deferred_cancellable_and_does_not_download() {
        let ctx = egui::Context::default();
        let mut check = Updater::default();
        check.schedule(&ctx);
        check.poll(&ctx, true);
        assert!(check.scheduled.is_some() && check.job.is_none());
        check.poll(&ctx, false);
        assert!(check.scheduled.is_none() && check.job.is_none());
        let (tx, rx) = mpsc::channel();
        check.job = Some(rx);
        tx.send(Event::Checked(
            parse_release(response("v1.0.0").to_string().as_bytes(), "0.1.0").unwrap(),
        ))
        .unwrap();
        check.poll(&ctx, true);
        assert!(check.notify && check.details && check.available.is_some());
        assert!(check.job.is_none() && check.received.is_none() && check.installed.is_none());
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| check.about_ui(ui));
        });
        assert!(check.job.is_none());
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "live read-only GitHub release smoke test; no executable is saved or launched"]
    fn github_live_release() {
        use sha2::{Digest, Sha256};
        let mut payload = Vec::new();
        http::get(Source::Latest, 2 * 1024 * 1024, |b| {
            payload.extend_from_slice(b);
            Ok(())
        })
        .unwrap();
        let release = parse_release(&payload, "0.0.0").unwrap().unwrap();
        let asset = release.asset.unwrap();
        let mut sha = Sha256::new();
        let mut length = 0;
        http::get(Source::Asset(&asset.tag), asset.size, |b| {
            length += b.len();
            sha.update(b);
            Ok(())
        })
        .unwrap();
        assert_eq!(length, asset.size);
        assert_eq!(format!("{:x}", sha.finalize()), asset.sha256);
        eprintln!(
            "GitHub release {} verified: {length} bytes",
            release.version
        );
    }
}
