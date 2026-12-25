//! Opt-in downloads only. Pin upstream archives and publish only the exact
//! recognition files, never scripts, sample audio, links or archive paths.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, BufReader, Read, Seek, Write},
    path::{Path, PathBuf},
};

mod migration;
pub(super) use migration::{Migration, plan_migration};

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub(crate) enum Model {
    #[default]
    SenseVoice,
    Zipformer,
    ZipformerBilingual,
}

struct Package {
    name: &'static str,
    digest: &'static str,
    limit: usize,
    decoded_limit: u64,
    files: &'static [&'static str],
}

// https://github.com/k2-fsa/sherpa-onnx/releases/tag/asr-models
const SENSE: Package = Package {
    name: "sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17",
    digest: "7d1efa2138a65b0b488df37f8b89e3d91a60676e416f515b952358d83dfd347e",
    limit: 163_002_883,
    decoded_limit: 384 * 1024 * 1024,
    files: &["model.int8.onnx", "tokens.txt"],
};
const ZIP: Package = Package {
    name: "sherpa-onnx-streaming-zipformer-zh-14M-2023-02-23",
    digest: "2cbd71b640d9c37d3784f29367333a4577b0398b62e9deeed418170b081cba8b",
    limit: 74_004_050,
    decoded_limit: 384 * 1024 * 1024,
    files: &[
        "encoder-epoch-99-avg-1.int8.onnx",
        "decoder-epoch-99-avg-1.int8.onnx",
        "joiner-epoch-99-avg-1.int8.onnx",
        "tokens.txt",
    ],
};
const BILINGUAL: Package = Package {
    name: "sherpa-onnx-streaming-zipformer-bilingual-zh-en-2023-02-20",
    digest: "27ffbd9ee24ad186d99acc2f6354d7992b27bcab490812510665fa8f9389c5f8",
    limit: 511_274_346,
    decoded_limit: 768 * 1024 * 1024,
    files: &[
        "encoder-epoch-99-avg-1.int8.onnx",
        "decoder-epoch-99-avg-1.onnx",
        "joiner-epoch-99-avg-1.int8.onnx",
        "tokens.txt",
    ],
};

pub(super) fn default_root() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::current_exe().ok()?.parent().map(Path::to_owned))
        .unwrap_or_default()
        .join("LineSum")
        .join("models")
}

fn check_root(root: &Path) -> Result<(), String> {
    if !root.is_absolute() {
        return Err("请填写模型存放文件夹的绝对路径。".into());
    }
    if root.is_file() {
        return Err("模型存放位置是文件，请选择文件夹。".into());
    }
    if root
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| {
            Model::ALL
                .iter()
                .any(|m| name.eq_ignore_ascii_case(m.package().name))
        })
        || (regular(&root.join("tokens.txt")) && detect(root).is_ok())
    {
        return Err(
            "请选择模型文件夹的上一级作为存放位置；直接使用解压好的模型请选「加载已有模型」。"
                .into(),
        );
    }
    Ok(())
}

/// Run on a worker when the user applies a path, never during startup.
/// Probe the same directory and file creation operations as a download.
pub(super) fn prepare_root(input: &str) -> Result<PathBuf, String> {
    let input = input.trim();
    let path = input
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(input)
        .trim();
    if path.is_empty() || path.contains('"') || path.chars().any(char::is_control) {
        return Err("请输入有效的模型存放路径。".into());
    }
    let root = PathBuf::from(path);
    check_root(&root)?;
    let probe = Stage::new(&root, &[])?;
    File::create_new(probe.dir.join("download.part"))
        .and_then(|mut file| file.write_all(b"x"))
        .map_err(|e| format!("无法写入模型存放文件夹：{e}"))?;
    Ok(root)
}

impl Model {
    pub(super) const ALL: [Self; 3] = [Self::SenseVoice, Self::Zipformer, Self::ZipformerBilingual];
    fn package(self) -> &'static Package {
        match self {
            Self::SenseVoice => &SENSE,
            Self::Zipformer => &ZIP,
            Self::ZipformerBilingual => &BILINGUAL,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::SenseVoice => "SenseVoiceSmall INT8 · 多语种",
            Self::Zipformer => "Zipformer 14M · 轻量中文",
            Self::ZipformerBilingual => "Zipformer INT8 · 中英双语",
        }
    }

    pub(crate) fn description(self) -> &'static str {
        match self {
            Self::SenseVoice => "下载约 155 MiB · 中文、英文、日语、韩语、粤语模型，当前按中文识别",
            Self::Zipformer => "下载约 71 MiB · 轻量中文模型",
            Self::ZipformerBilingual => {
                "下载约 488 MiB · 中英双语模型，仅安装识别需要的 INT8 组件及配套 decoder"
            }
        }
    }

    pub(crate) fn folder(self, root: &Path) -> PathBuf {
        root.join(self.package().name)
    }

    pub(crate) fn download(
        &self,
        root: &Path,
        mut progress: impl FnMut(u64) -> Result<(), String>,
    ) -> Result<(), String> {
        check_root(root)?;
        let package = self.package();
        let target = self.folder(root);
        if target.try_exists().map_err(io_error)? {
            if package.files.iter().all(|name| regular(&target.join(name))) {
                return Ok(());
            }
            return Err(format!(
                "目标文件夹不完整，请先将其移走：{}",
                target.display()
            ));
        }
        progress(0)?;
        let mut stage = Stage::new(root, package.files)?;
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
    let mut archive = tar::Archive::new(reader.take(package.decoded_limit));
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
        let mut decoder = format!("decoder{suffix}");
        let joiner = format!("joiner{suffix}");
        // Official bilingual INT8 uses a full-precision decoder with the
        // same checkpoint. Keep encoder/joiner precision and epoch paired.
        if !regular(&folder.join(&decoder))
            && let Some(stem) = suffix.strip_suffix(".int8.onnx")
        {
            decoder = format!("decoder{stem}.onnx");
        }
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

    #[test]
    fn custom_root_accepts_quoted_chinese_paths_and_leaves_no_probe() {
        let parent = Stage::new(&std::env::temp_dir(), &[]).unwrap();
        let path = parent.dir.join("公司账本 语音模型");
        let root = prepare_root(&format!("  \"{}\"  ", path.display())).unwrap();
        assert_eq!(root, path);
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
        assert_eq!(Model::SenseVoice.folder(&root), path.join(SENSE.name));
        assert_eq!(Model::Zipformer.folder(&root), path.join(ZIP.name));
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn invalid_storage_paths_do_not_create_nested_models_or_replace_files() {
        let parent = Stage::new(&std::env::temp_dir(), &["keep.txt"]).unwrap();
        let file = parent.dir.join("keep.txt");
        fs::write(&file, b"unchanged").unwrap();
        for bad in ["", "  ", "relative", file.to_str().unwrap()] {
            assert!(prepare_root(bad).is_err());
        }
        let nested = parent.dir.join(SENSE.name);
        assert!(prepare_root(nested.to_str().unwrap()).is_err());
        assert!(!nested.exists());
        assert_eq!(fs::read(&file).unwrap(), b"unchanged");
    }

    #[test]
    fn selected_root_reuses_installed_models_without_requesting_a_download() {
        let parent = Stage::new(&std::env::temp_dir(), &[]).unwrap();
        for model in Model::ALL {
            let package = model.package();
            let dir = parent.dir.join(package.name);
            fs::create_dir(&dir).unwrap();
            for file in package.files {
                fs::write(dir.join(file), b"existing").unwrap();
            }
            model
                .download(&parent.dir, |_| panic!("download attempted"))
                .unwrap();
            assert!(detect(&model.folder(&parent.dir)).is_ok());
            for file in package.files {
                assert_eq!(fs::read(dir.join(file)).unwrap(), b"existing");
                fs::remove_file(dir.join(file)).unwrap();
            }
            fs::remove_dir(dir).unwrap();
        }
    }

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

    #[test]
    fn bilingual_int8_accepts_same_checkpoint_float_decoder() {
        let stage = Stage::new(&std::env::temp_dir(), BILINGUAL.files).unwrap();
        for name in BILINGUAL.files {
            fs::write(stage.dir.join(name), b"x").unwrap();
        }
        assert_eq!(
            detect(&stage.dir).unwrap(),
            [
                "zip",
                "encoder-epoch-99-avg-1.int8.onnx",
                "decoder-epoch-99-avg-1.onnx",
                "joiner-epoch-99-avg-1.int8.onnx",
                "tokens.txt",
            ]
        );
        fs::remove_file(stage.dir.join(BILINGUAL.files[1])).unwrap();
        let wrong = stage.dir.join("decoder-epoch-98-avg-1.onnx");
        fs::write(&wrong, b"x").unwrap();
        assert!(detect(&stage.dir).is_err());
        fs::remove_file(wrong).unwrap();
        assert!(
            prepare_root(
                Model::ZipformerBilingual
                    .folder(&stage.dir)
                    .to_str()
                    .unwrap()
            )
            .is_err()
        );
    }

    #[test]
    fn bilingual_archive_extracts_only_required_components() {
        let mut builder = tar::Builder::new(Vec::new());
        for name in BILINGUAL
            .files
            .iter()
            .copied()
            .chain(["encoder-epoch-99-avg-1.onnx", "test_wavs/0.wav"])
        {
            let mut header = tar::Header::new_gnu();
            header.set_size(1);
            header.set_mode(0o644);
            builder
                .append_data(&mut header, format!("{}/{name}", BILINGUAL.name), &b"x"[..])
                .unwrap();
        }
        let data = builder.into_inner().unwrap();
        let stage = Stage::new(&std::env::temp_dir(), BILINGUAL.files).unwrap();
        extract(&BILINGUAL, data.as_slice(), &stage.dir, || Ok(())).unwrap();
        assert_eq!(
            fs::read_dir(&stage.dir).unwrap().count(),
            BILINGUAL.files.len()
        );
        assert!(detect(&stage.dir).is_ok());
    }
}
