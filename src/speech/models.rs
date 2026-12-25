//! Opt-in downloads only. Pin upstream archives and publish only the exact
//! recognition files, never scripts, sample audio, links or archive paths.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, BufReader, Read, Seek, Write},
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub(crate) enum Model {
    #[default]
    SenseVoice,
    Zipformer,
}

struct Package {
    name: &'static str,
    digest: &'static str,
    limit: usize,
    files: &'static [&'static str],
}

// https://github.com/k2-fsa/sherpa-onnx/releases/tag/asr-models
const SENSE: Package = Package {
    name: "sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17",
    digest: "7d1efa2138a65b0b488df37f8b89e3d91a60676e416f515b952358d83dfd347e",
    limit: 163_002_883,
    files: &["model.int8.onnx", "tokens.txt"],
};
const ZIP: Package = Package {
    name: "sherpa-onnx-streaming-zipformer-zh-14M-2023-02-23",
    digest: "2cbd71b640d9c37d3784f29367333a4577b0398b62e9deeed418170b081cba8b",
    limit: 74_004_050,
    files: &[
        "encoder-epoch-99-avg-1.int8.onnx",
        "decoder-epoch-99-avg-1.int8.onnx",
        "joiner-epoch-99-avg-1.int8.onnx",
        "tokens.txt",
    ],
};

impl Model {
    fn package(self) -> &'static Package {
        match self {
            Self::SenseVoice => &SENSE,
            Self::Zipformer => &ZIP,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::SenseVoice => "SenseVoice INT8 · 多语种",
            Self::Zipformer => "Zipformer 14M · 轻量中文",
        }
    }

    pub(crate) fn folder(self) -> PathBuf {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::current_exe().ok()?.parent().map(Path::to_owned))
            .unwrap_or_default()
            .join("LineSum")
            .join("models")
            .join(self.package().name)
    }

    pub(crate) fn download(
        &self,
        mut progress: impl FnMut(u64) -> Result<(), String>,
    ) -> Result<(), String> {
        progress(0)?;
        let package = self.package();
        let target = self.folder();
        if target.try_exists().map_err(io_error)? {
            if package.files.iter().all(|name| regular(&target.join(name))) {
                return Ok(());
            }
            return Err(format!(
                "目标文件夹不完整，请先将其移走：{}",
                target.display()
            ));
        }
        let mut stage = Stage::new(target.parent().ok_or("模型目录无效")?, package.files)?;
        let path = stage.dir.join("download.part");
        let mut file = File::create_new(&path).map_err(io_error)?;
        let mut bytes = 0_u64;
        let mut hash = Sha256::new();
        crate::update::fetch_speech_model(package.name, package.limit, |block| {
            file.write_all(block).map_err(io_error)?;
            hash.update(block);
            bytes += block.len() as u64;
            progress(bytes)
        })?;
        if bytes != package.limit as u64 || format!("{:x}", hash.finalize()) != package.digest {
            return Err("语音模型 SHA-256 校验失败，请重新下载。".into());
        }
        // Decode through the same open handle, not a new lookup by pathname.
        file.rewind().map_err(io_error)?;
        let file = BufReader::new(file);
        extract(
            package,
            bzip2::read::BzDecoder::new(file),
            &stage.dir,
            || progress(bytes),
        )?;
        fs::remove_file(path).map_err(io_error)?;
        progress(bytes)?;
        fs::rename(&stage.dir, target).map_err(io_error)?;
        stage.published = true;
        Ok(())
    }
}

fn io_error(e: io::Error) -> String {
    format!("语音模型文件处理失败：{e}")
}

struct Stage {
    dir: PathBuf,
    names: &'static [&'static str],
    published: bool,
}

impl Stage {
    fn new(parent: &Path, names: &'static [&'static str]) -> Result<Self, String> {
        fs::create_dir_all(parent).map_err(io_error)?;
        let pid = std::process::id();
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        for _ in 0..128 {
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let dir = parent.join(format!(".linesum-model-{pid}-{n}"));
            match fs::create_dir(&dir) {
                Ok(()) => {
                    return Ok(Self {
                        dir,
                        names,
                        published: false,
                    });
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(io_error(e)),
            }
        }
        Err("无法创建临时语音模型目录。".into())
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        if self.published {
            return;
        }
        for name in self.names.iter().copied().chain(["download.part"]) {
            let _ = fs::remove_file(self.dir.join(name));
        }
        let _ = fs::remove_dir(&self.dir);
    }
}

fn extract(
    package: &Package,
    reader: impl Read,
    dir: &Path,
    mut check: impl FnMut() -> Result<(), String>,
) -> Result<(), String> {
    let mut archive = tar::Archive::new(reader.take(384 * 1024 * 1024));
    let mut buffer = vec![0; 256 * 1024];
    let mut extracted = 0;
    for entry in archive.entries().map_err(io_error)? {
        check()?;
        let mut entry = entry.map_err(io_error)?;
        if !entry.header().entry_type().is_file() {
            continue;
        }
        // Match bytes against a complete fixed path and create a fresh file
        // using the local constant. No archive-supplied path is ever joined.
        let name = entry.path_bytes();
        let relative = name
            .strip_prefix(package.name.as_bytes())
            .and_then(|s| s.strip_prefix(b"/"));
        let mut out = package
            .files
            .iter()
            .find(|name| relative == Some(name.as_bytes()))
            .map(|name| File::create_new(dir.join(name)))
            .transpose()
            .map_err(io_error)?;
        if out.is_some() {
            if entry.size() == 0 {
                return Err("语音模型包含空文件。".into());
            }
            extracted += 1;
        }
        // Check cancellation while decoding skipped members as well.
        let mut remaining = entry.size();
        while remaining > 0 {
            check()?;
            let n = entry.read(&mut buffer).map_err(io_error)?;
            if n == 0 {
                return Err("模型文件不完整，请重新下载。".into());
            }
            remaining -= n as u64;
            if let Some(output) = &mut out {
                output.write_all(&buffer[..n]).map_err(io_error)?;
            }
        }
    }
    if extracted != package.files.len() {
        return Err("压缩包缺少必要的语音模型文件。".into());
    }
    Ok(())
}

fn regular(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.len() > 0)
}

/// Accept both upstream INT8 and full-precision manual installs. Never mix
/// checkpoints when several matching transducer components are present.
pub(crate) fn detect(folder: &Path) -> Result<Vec<String>, String> {
    if !folder.is_dir() {
        return Err("未找到语音模型目录，请下载模型或选择解压后的文件夹。".into());
    }
    if !regular(&folder.join("tokens.txt")) {
        return Err("模型目录缺少 tokens.txt，请选择包含模型文件的文件夹。".into());
    }
    for name in ["model.int8.onnx", "model.onnx", "sense-voice.onnx"] {
        if regular(&folder.join(name)) {
            return Ok(vec!["sense".into(), name.into(), "tokens.txt".into()]);
        }
    }
    let mut suffixes = Vec::new();
    for entry in fs::read_dir(folder).map_err(io_error)? {
        let item = entry.map_err(io_error)?;
        let name = item.file_name();
        if let Some(suffix) = name.to_str().and_then(|s| s.strip_prefix("encoder"))
            && suffix.ends_with(".onnx")
            && regular(&item.path())
        {
            suffixes.push(suffix.to_owned());
        }
    }
    suffixes.sort_by(|a, b| {
        b.ends_with(".int8.onnx")
            .cmp(&a.ends_with(".int8.onnx"))
            .then_with(|| a.cmp(b))
    });
    for suffix in suffixes {
        let decoder = format!("decoder{suffix}");
        let joiner = format!("joiner{suffix}");
        if regular(&folder.join(&decoder)) && regular(&folder.join(&joiner)) {
            return Ok(vec![
                "zip".into(),
                format!("encoder{suffix}"),
                decoder,
                joiner,
                "tokens.txt".into(),
            ]);
        }
    }
    Err("未找到完整模型：需要 SenseVoice 的 model，或 Zipformer 的 encoder、decoder、joiner 三个同版本 ONNX 文件。".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn archive(names: &[&str]) -> Vec<u8> {
        let mut tar = tar::Builder::new(Vec::new());
        for name in names {
            let mut header = tar::Header::new_gnu();
            header.set_size(1);
            header.set_mode(0o644);
            tar.append_data(&mut header, format!("{}/{name}", SENSE.name), &b"x"[..])
                .unwrap();
        }
        tar.into_inner().unwrap()
    }

    #[test]
    fn installs_only_expected_regular_files_and_detects_sense_voice() {
        let data = archive(&[
            "other/tokens.txt",
            "export.py",
            "model.onnx",
            "tokens.txt",
            "model.int8.onnx",
        ]);
        let stage = Stage::new(&std::env::temp_dir(), SENSE.files).unwrap();
        extract(&SENSE, data.as_slice(), &stage.dir, || Ok(())).unwrap();
        assert_eq!(fs::read_dir(&stage.dir).unwrap().count(), 2);
        assert_eq!(
            detect(&stage.dir).unwrap(),
            ["sense", "model.int8.onnx", "tokens.txt"]
        );
    }

    #[test]
    fn partial_duplicate_and_cancelled_extractions_leave_no_model() {
        for names in [
            &["model.int8.onnx"][..],
            &["tokens.txt", "tokens.txt", "model.int8.onnx"],
        ] {
            let stage = Stage::new(&std::env::temp_dir(), SENSE.files).unwrap();
            let data = archive(names);
            assert!(extract(&SENSE, data.as_slice(), &stage.dir, || Ok(())).is_err());
        }
        let stage = Stage::new(&std::env::temp_dir(), SENSE.files).unwrap();
        let data = archive(SENSE.files);
        let result = extract(&SENSE, data.as_slice(), &stage.dir, || {
            if stage.dir.join(SENSE.files[0]).exists() {
                Err("已取消".into())
            } else {
                Ok(())
            }
        });
        assert_eq!(result.unwrap_err(), "已取消");
        let path = stage.dir.clone();
        drop(stage);
        assert!(!path.exists());
    }

    #[test]
    fn manual_zipformer_requires_matching_files_and_prefers_int8() {
        let stage = Stage::new(
            &std::env::temp_dir(),
            &[
                "tokens.txt",
                "encoder.onnx",
                "decoder.onnx",
                "joiner.onnx",
                "encoder.int8.onnx",
                "decoder.int8.onnx",
                "joiner.int8.onnx",
            ],
        )
        .unwrap();
        for name in [
            "tokens.txt",
            "encoder.onnx",
            "decoder.onnx",
            "joiner.int8.onnx",
        ] {
            fs::write(stage.dir.join(name), b"x").unwrap();
        }
        assert!(detect(&stage.dir).is_err());
        fs::write(stage.dir.join("joiner.onnx"), b"x").unwrap();
        assert_eq!(detect(&stage.dir).unwrap()[1], "encoder.onnx");
        for name in ["encoder.int8.onnx", "decoder.int8.onnx"] {
            fs::write(stage.dir.join(name), b"x").unwrap();
        }
        assert_eq!(
            detect(&stage.dir).unwrap(),
            [
                "zip",
                "encoder.int8.onnx",
                "decoder.int8.onnx",
                "joiner.int8.onnx",
                "tokens.txt"
            ]
        );
    }
}
