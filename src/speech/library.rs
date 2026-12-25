//! Check only known model locations, on demand and off the UI thread.
use super::{Settings, models};
use std::{path::PathBuf, sync::mpsc};

pub(super) struct Installed {
    pub path: PathBuf,
    pub name: String,
    pub languages: &'static str,
}

#[derive(Default)]
pub(super) struct Library {
    pub entries: Vec<Installed>,
    key: Vec<PathBuf>,
    receiver: Option<mpsc::Receiver<Vec<Installed>>>,
    dirty: bool,
}

impl Library {
    pub fn invalidate(&mut self) {
        self.dirty = true;
    }
    pub fn loading(&self) -> bool {
        self.receiver.is_some()
    }

    pub fn refresh(&mut self, ctx: &eframe::egui::Context, cfg: &Settings) {
        let mut paths: Vec<_> = models::Model::ALL
            .iter()
            .map(|m| m.folder(&cfg.storage_root()))
            .collect();
        paths.extend(cfg.saved_folders.iter().map(PathBuf::from));
        if !cfg.folder.is_empty() {
            paths.push(PathBuf::from(&cfg.folder));
        }
        if !cfg.active_folder.is_empty() {
            paths.push(PathBuf::from(&cfg.active_folder));
        }
        let mut unique = Vec::new();
        for path in paths {
            if !unique.contains(&path) {
                unique.push(path);
            }
        }
        if let Some(rx) = &self.receiver {
            match rx.try_recv() {
                Ok(entries) => {
                    self.entries = entries;
                    self.receiver = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.receiver = None;
                    self.dirty = true;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(100));
                    return;
                }
            }
        }
        if unique == self.key && !self.dirty {
            return;
        }
        self.key = unique.clone();
        self.dirty = false;
        let (tx, rx) = mpsc::channel();
        let repaint = ctx.clone();
        let viewport = ctx.viewport_id();
        match std::thread::Builder::new()
            .name("speech-library".into())
            .spawn(move || {
                let _ = tx.send(scan(unique));
                repaint.request_repaint_of(viewport);
            }) {
            Ok(_) => self.receiver = Some(rx),
            Err(_) => self.dirty = true,
        }
    }
}

fn scan(paths: Vec<PathBuf>) -> Vec<Installed> {
    let mut entries: Vec<Installed> = Vec::new();
    for path in paths {
        if entries.iter().any(|item| {
            item.path == path || same_file::is_same_file(&item.path, &path).unwrap_or(false)
        }) {
            continue;
        }
        let Ok(files) = models::detect(&path) else {
            continue;
        };
        let base = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("本地模型");
        let bilingual = base.contains("bilingual");
        let (name, languages) = if files[0] == "sense" {
            ("SenseVoiceSmall INT8", "中 / 英 / 日 / 韩 / 粤")
        } else if bilingual {
            ("Zipformer 中英双语 INT8", "中 / 英")
        } else if base.contains("zh-14M") {
            ("Zipformer 中文 14M", "中文")
        } else {
            (base, "以模型说明为准")
        };
        entries.push(Installed {
            path: path.clone(),
            name: name.into(),
            languages,
        });
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalog_includes_only_complete_models_and_deduplicates_paths() {
        let root = std::env::temp_dir().join(format!("linesum-library-{}", std::process::id()));
        let sense = models::Model::SenseVoice.folder(&root);
        std::fs::create_dir_all(&sense).unwrap();
        for name in ["tokens.txt", "model.int8.onnx"] {
            std::fs::write(sense.join(name), b"x").unwrap();
        }
        let entries = scan(vec![sense.clone(), sense.clone(), root.join("missing")]);
        assert_eq!(entries.len(), 1);
        assert!(entries[0].languages.contains("粤"));
        for name in ["tokens.txt", "model.int8.onnx"] {
            std::fs::remove_file(sense.join(name)).unwrap();
        }
        std::fs::remove_dir(sense).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
}
