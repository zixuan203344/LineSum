use super::{Backend, Route, Settings, capture, cloud, local};
use eframe::egui;
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

pub(super) enum Event {
    Result(Backend, String, bool),
    Failure(String),
    Error(String),
    End,
}

type SendEvent = Arc<dyn Fn(Event) + Send + Sync>;

#[derive(Default)]
struct Meter {
    received: u64,
    level: f32,
}

#[derive(Default)]
struct Control {
    stop: AtomicBool,
    cancel: AtomicBool,
    samples: AtomicUsize,
    meter: Mutex<Meter>,
}

impl Control {
    fn observe(&self, count: usize, rms: f64) {
        // The meter never holds audio. Lock only the two scalar readings, not
        // capture, recognition, UI rendering or event delivery.
        let mut meter = self.meter.lock().unwrap();
        if count == 0 || self.stop.load(Ordering::Acquire) {
            return; // Still recognize the final buffers, but freeze the clock.
        }
        meter.received += count as u64;
        // Map RMS 64..32768 logarithmically. Immediate attack, then decay
        // over ~420 ms at 20 ms/frame; cut off the inaudible tail completely.
        let signal = ((rms.max(64.) as f32 / 64.).log2() / 9.).min(1.);
        let level = signal.max(meter.level * 0.8);
        meter.level = if level < 0.01 { 0. } else { level };
    }
}

pub(super) struct Session {
    control: Arc<Control>,
    responses: mpsc::Sender<Option<Settings>>,
    pub events: mpsc::Receiver<Event>,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.control.cancel.store(true, Ordering::Release);
        self.stop();
    }
}

impl Session {
    pub fn stop(&self) {
        self.control.stop.store(true, Ordering::Release);
    }
    pub fn recording(&self) -> bool {
        !self.control.stop.load(Ordering::Acquire)
    }
    pub fn ready(&self) -> bool {
        self.control.meter.lock().unwrap().received != 0
    }
    pub fn level(&self) -> f32 {
        if self.recording() {
            self.control.meter.lock().unwrap().level
        } else {
            0.
        }
    }
    pub fn elapsed(&self) -> Duration {
        let received = self.control.meter.lock().unwrap().received;
        Duration::from_secs_f64(received as f64 / capture::RATE as f64)
    }
    pub fn seconds(&self) -> usize {
        self.control
            .samples
            .load(Ordering::Relaxed)
            .div_ceil(capture::RATE)
    }
    pub fn retry(&self, cfg: Option<Settings>) {
        let _ = self.responses.send(cfg);
    }

    pub fn start(ctx: egui::Context, settings: Settings) -> Result<Self, String> {
        if settings.route == Route::Local && settings.offline_disabled {
            return Err("请先在设置 → 语音的模型列表中启用一个离线模型".into());
        }
        if settings.route == Route::Cloud {
            settings.check_api()?;
        }
        let control = Arc::new(Control::default());
        let (tx, events) = mpsc::channel();
        let (responses, rx) = mpsc::channel();
        let notify: SendEvent = Arc::new(move |event| {
            if tx.send(event).is_ok() {
                ctx.request_repaint_of(egui::ViewportId::ROOT);
            }
        });
        let ctrl = control.clone();
        thread::Builder::new()
            .name("speech-recognize".into())
            .spawn(move || {
                if let Err(e) = run(settings, ctrl.clone(), rx, &notify) {
                    notify(Event::Error(e));
                }
                ctrl.stop.store(true, Ordering::Release);
                notify(Event::End);
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            control,
            events,
            responses,
        })
    }
}

fn run(
    config: Settings,
    control: Arc<Control>,
    responses: mpsc::Receiver<Option<Settings>>,
    notify: &SendEvent,
) -> Result<(), String> {
    if config.route == Route::Local {
        local::check(&config.folder())?;
    }
    let (tx, audio) = mpsc::channel();
    let ctrl = control.clone();
    let send = notify.clone();
    thread::Builder::new()
        .name("speech-capture".into())
        .spawn(move || {
            // Do not block a device callback on inference, networking or UI. The
            // limit concerns *unprocessed* audio only, not the length of a session.
            let result = capture::record(
                &ctrl.stop,
                |n, rms| ctrl.observe(n, rms),
                |samples| {
                    let n = ctrl.samples.fetch_add(samples.len(), Ordering::Relaxed);
                    tx.send(samples).map_err(|_| "识别线程已退出")?;
                    if n >= capture::RATE * 60 * 60 {
                        ctrl.stop.store(true, Ordering::Release);
                    }
                    Ok(())
                },
            );
            ctrl.stop.store(true, Ordering::Release);
            if let Err(e) = result {
                send(Event::Error(e));
            } else if ctrl.samples.load(Ordering::Relaxed) >= capture::RATE * 60 * 60 {
                send(Event::Error(
                    "待处理录音积压超过一小时，已停止收音，仍将处理全部已录片段".into(),
                ));
            }
            drop(tx);
        })
        .map_err(|e| e.to_string())?;
    process(config, &control, audio, responses, notify);
    Ok(())
}

struct Recognizer {
    settings: Settings,
    engine: Option<local::Engine>,
}

impl Recognizer {
    fn decode(
        &mut self,
        samples: &[i16],
        cancel: &AtomicBool,
    ) -> Result<(Backend, String, bool), String> {
        let cfg = &self.settings;
        route(cfg.route, |backend| {
            if cancel.load(Ordering::Acquire) {
                return Err("已取消".into());
            }
            match backend {
                Backend::Local => {
                    if cfg.offline_disabled {
                        return Err("离线模型已禁用，请在语音设置中启用".into());
                    }
                    if self.engine.is_none() {
                        self.engine = Some(local::Engine::open(&cfg.folder(), cancel)?);
                    }
                    let result = self.engine.as_mut().unwrap().recognize(samples, cancel);
                    if result.is_err() {
                        self.engine = None;
                    }
                    result
                }
                Backend::Cloud => {
                    cfg.check_api()?;
                    cloud::recognize(
                        cfg.dashscope,
                        &cfg.endpoint,
                        &cfg.api_model,
                        &cfg.key,
                        samples,
                    )
                }
            }
        })
    }
}

fn route(
    mode: Route,
    mut call: impl FnMut(Backend) -> Result<String, String>,
) -> Result<(Backend, String, bool), String> {
    let mut errors = vec![];
    for &backend in mode.order() {
        let e = match call(backend) {
            Ok(text) if !text.trim().is_empty() => return Ok((backend, text, !errors.is_empty())),
            Ok(_) => "未听清本段".into(),
            Err(e) => e,
        };
        errors.push(format!("{}：{e}", backend.label()));
    }
    Err(errors.join("；"))
}

fn process(
    settings: Settings,
    control: &Control,
    audio: mpsc::Receiver<Vec<i16>>,
    responses: mpsc::Receiver<Option<Settings>>,
    notify: &SendEvent,
) {
    let mut recognizer = Recognizer {
        settings,
        engine: None,
    };
    for samples in audio {
        loop {
            if control.cancel.load(Ordering::Acquire) {
                return;
            }
            match recognizer.decode(&samples, &control.cancel) {
                Ok((provider, text, fallback)) => {
                    notify(Event::Result(provider, text, fallback));
                    break;
                }
                Err(e) => {
                    // Arrival order is part of the calculation. Hold this buffer
                    // for an explicit retry/skip while recording later speech.
                    notify(Event::Failure(e));
                    match responses.recv() {
                        Ok(Some(settings)) => {
                            recognizer = Recognizer {
                                settings,
                                engine: None,
                            }
                        }
                        Ok(None) => break,
                        Err(_) => return,
                    }
                }
            }
        }
        control.samples.fetch_sub(samples.len(), Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn simulated() -> Session {
        Session {
            control: Default::default(),
            events: mpsc::channel().1,
            responses: mpsc::channel().0,
        }
    }

    #[test]
    fn clock_follows_received_samples_not_backlog_or_drain() {
        let active = simulated();
        let ctrl = &active.control;
        ctrl.observe(0, 500.);
        assert!(!active.ready());
        assert_eq!(active.elapsed(), Duration::ZERO);
        assert_eq!(active.level(), 0.);
        ctrl.observe(320, 0.);
        assert!(active.ready());
        assert_eq!(active.elapsed(), Duration::from_millis(20));
        assert_eq!(active.seconds(), 0);
        ctrl.samples.store(capture::RATE * 3, Ordering::Relaxed);
        assert_eq!(active.seconds(), 3);
        for _ in 1..50 {
            ctrl.observe(320, 0.);
        }
        ctrl.observe(1, 1024.);
        let total = Duration::from_secs(1) + Duration::from_nanos(62_500);
        assert_eq!(active.elapsed(), total);
        assert!(active.level() > 0.);
        active.stop();
        ctrl.observe(320, 8192.);
        ctrl.samples.store(0, Ordering::Relaxed);
        assert_eq!(active.elapsed(), total);
        assert_eq!(active.level(), 0.);
        assert!(active.ready());
    }

    #[test]
    fn meter_tracks_real_levels_and_decays_to_zero_in_silence() {
        let active = simulated();
        let ctrl = &active.control;
        ctrl.observe(320, 32.);
        assert_eq!(active.level(), 0.);
        ctrl.observe(320, 1024.);
        assert!((0.0..1.0).contains(&active.level()) && active.level() > 0.);
        ctrl.observe(320, 32768.);
        assert_eq!(active.level(), 1.);
        ctrl.observe(320, 0.);
        let fading = active.level();
        assert!(fading > 0. && fading < 1.);
        for _ in 0..24 {
            let previous = active.level();
            ctrl.observe(320, 0.);
            assert!((0.0..=previous).contains(&active.level()));
        }
        assert_eq!(active.level(), 0.);
    }

    #[test]
    fn explicit_fallback_only_once_and_no_double_count() {
        use Backend::*;
        for (mode, expected) in [
            (Route::Local, vec![Local]),
            (Route::Cloud, vec![Cloud]),
            (Route::CloudFirst, vec![Cloud, Local]),
            (Route::LocalFirst, vec![Local, Cloud]),
        ] {
            let mut calls = vec![];
            let result = route(mode, |b| {
                calls.push(b);
                if calls.len() == 1 {
                    Ok(String::new())
                } else {
                    Ok("五二".into())
                }
            });
            assert_eq!(calls, expected);
            assert_eq!(result.is_ok(), calls.len() == 2);
            let mut n = 0;
            let _ = route(mode, |_| {
                n += 1;
                Ok("二六".into())
            })
            .unwrap();
            assert_eq!(n, 1);
        }
    }

    #[test]
    fn queued_results_are_drained_once_even_after_stop() {
        let (tx, events) = mpsc::channel();
        let (responses, _) = mpsc::channel();
        let mut speech = super::super::Speech::default();
        let active = Session {
            control: Default::default(),
            events,
            responses,
        };
        active.stop();
        speech.session = Some(active);
        speech.draft.math = true;
        let ctx = egui::Context::default();
        for i in 1..=1000 {
            tx.send(Event::Result(Backend::Local, i.to_string(), false))
                .unwrap();
        }
        tx.send(Event::End).unwrap();
        for _ in 0..33 {
            speech.poll(&ctx);
        }
        assert!(speech.session.is_none());
        assert_eq!(speech.draft.parser.count(), 1000);
        assert_eq!(
            speech.draft.expression,
            (1..=1000)
                .map(|i| i.to_string())
                .collect::<Vec<_>>()
                .join("+")
        );
    }
}
