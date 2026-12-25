use super::models;
use std::{
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

fn executable() -> Result<PathBuf, String> {
    std::env::current_exe()
        .ok()
        .and_then(|p| {
            p.parent().map(|d| {
                d.join("speech").join(if cfg!(windows) {
                    "LineSumSpeech.exe"
                } else {
                    "LineSumSpeech"
                })
            })
        })
        .filter(|p| p.is_file())
        .ok_or_else(|| {
            "缺少 speech/LineSumSpeech 离线识别组件，请下载并完整解压 Windows ZIP 安装包".into()
        })
}

pub(super) fn check(folder: &Path) -> Result<Vec<String>, String> {
    executable()?;
    models::detect(folder)
}

// The native runtime is isolated from the editor. A bad model can at most
// terminate the worker: keep the original chunk available for a retry.
pub(super) struct Engine {
    child: Child,
    lines: mpsc::Receiver<String>,
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Engine {
    pub(super) fn open(folder: &Path, cancel: &AtomicBool) -> Result<Self, String> {
        let args = models::detect(folder)?;
        let mut cmd = Command::new(executable()?);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        let child = cmd
            .current_dir(folder)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("启动离线组件失败：{e}"))?;
        let (tx, lines) = mpsc::channel();
        let mut engine = Self { child, lines };
        let pipe = engine.child.stdout.take().unwrap();
        std::thread::Builder::new()
            .name("speech-reply".into())
            .spawn(move || {
                let mut buf = BufReader::new(pipe);
                loop {
                    let mut line = String::new();
                    match (&mut buf).take(65536).read_line(&mut line) {
                        Ok(1..=65535) if line.ends_with('\n') => {}
                        _ => break,
                    }
                    if tx.send(line).is_err() {
                        break;
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        if engine.read(cancel)?.trim() != "READY" {
            return Err("离线组件版本不匹配".into());
        }
        Ok(engine)
    }

    fn read(&self, cancel: &AtomicBool) -> Result<String, String> {
        let start = Instant::now();
        while !cancel.load(Ordering::Relaxed) && start.elapsed() < Duration::from_secs(120) {
            match self.lines.recv_timeout(Duration::from_millis(200)) {
                Ok(line) => return Ok(line),
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err("离线组件已退出，请检查模型类型、文件和可用内存".into());
                }
                Err(_) => {}
            }
        }
        Err("离线识别已取消或超时".into())
    }

    pub(super) fn recognize(
        &mut self,
        samples: &[i16],
        cancel: &AtomicBool,
    ) -> Result<String, String> {
        let mut frame = Vec::with_capacity(samples.len() * 2 + 4);
        frame.extend_from_slice(&(samples.len() as u32).to_le_bytes());
        for sample in samples {
            frame.extend_from_slice(&sample.to_le_bytes());
        }
        self.child
            .stdin
            .as_mut()
            .unwrap()
            .write_all(&frame)
            .map_err(|_| "离线组件连接中断")?;
        serde_json::from_str(&self.read(cancel)?).map_err(|_| "离线识别结果无效".into())
    }
}
