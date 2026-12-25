//! Migrate only complete, managed packages. Never recurse through a user's
//! storage root, and never delete anything until all copies have verified.
use super::{Model, Stage, io_error};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, Metadata},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};

#[derive(Clone, Debug, PartialEq)]
struct Item {
    model: Model,
    files: Vec<(u64, Option<SystemTime>)>,
}

#[derive(Clone, Debug)]
pub(in crate::speech) struct Migration {
    from: PathBuf,
    to: PathBuf,
    items: Vec<Item>,
    total: u64,
}

fn linked(meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
    }
    #[cfg(not(windows))]
    {
        meta.is_symlink()
    }
}

fn plain_dir(dir: &Path) -> bool {
    fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir() && !linked(&m))
}

// Snapshot the exact allowlist when asking for consent. An incomplete
// directory, a link or a manually named installation is never a candidate.
fn inspect(root: &Path, model: Model) -> Option<Item> {
    let dir = model.folder(root);
    if !plain_dir(&dir) {
        return None;
    }
    let mut files = Vec::new();
    for name in model.package().files {
        let meta = fs::symlink_metadata(dir.join(name)).ok()?;
        if !meta.is_file() || linked(&meta) || meta.len() == 0 {
            return None;
        }
        files.push((meta.len(), meta.modified().ok()));
    }
    Some(Item { model, files })
}

pub(in crate::speech) fn plan_migration(
    from: &Path,
    to: &Path,
) -> Result<Option<Migration>, String> {
    if from == to || !from.is_absolute() || !plain_dir(from) {
        return Ok(None);
    }
    let items: Vec<_> = Model::ALL
        .into_iter()
        .filter_map(|m| inspect(from, m))
        .collect();
    if items.is_empty() {
        return Ok(None);
    }
    if !to.is_absolute() || !plain_dir(to) {
        return Err("迁移目标必须是可用的非链接文件夹。".into());
    }
    // Directory identity catches aliases beyond a textual path comparison.
    if same_file::is_same_file(from, to).map_err(io_error)? {
        return Ok(None);
    }
    let total = items
        .iter()
        .flat_map(|i| &i.files)
        .try_fold(0_u64, |sum, (size, _)| sum.checked_add(*size))
        .ok_or("模型文件大小异常")?;
    Ok(Some(Migration {
        from: from.to_owned(),
        to: to.to_owned(),
        items,
        total,
    }))
}

type Progress<'a> = dyn FnMut(u64, u64) -> Result<(), String> + 'a;

impl Migration {
    pub(in crate::speech) fn description(&self) -> String {
        let names = self
            .items
            .iter()
            .map(|i| i.model.label())
            .collect::<Vec<_>>()
            .join("、");
        format!(
            "{names}，共 {} 个，约 {:.1} MiB。目标同名模型仅在内容一致时复用。",
            self.items.len(),
            self.total as f64 / 1048576.
        )
    }

    fn verify_source(&self) -> Result<(), String> {
        if !plain_dir(&self.from)
            || !plain_dir(&self.to)
            || same_file::is_same_file(&self.from, &self.to).map_err(io_error)?
            || self
                .items
                .iter()
                .any(|item| inspect(&self.from, item.model).as_ref() != Some(item))
        {
            return Err("模型文件或存放路径已变化，请重新选择。原文件未清理。".into());
        }
        Ok(())
    }

    pub(in crate::speech) fn execute(
        &self,
        mut progress: impl FnMut(u64, u64) -> Result<(), String>,
    ) -> Result<String, String> {
        progress(0, self.total)?;
        self.verify_source()?;
        let mut copies = Vec::new();
        let mut done = 0;
        let mut buffer = vec![0; 512 * 1024];
        for item in &self.items {
            let src = item.model.folder(&self.from);
            let target = item.model.folder(&self.to);
            let names = item.model.package().files;
            let conflict = || {
                format!(
                    "新位置已有不同或不完整的同名模型，未覆盖：{}",
                    target.display()
                )
            };
            let stage = match fs::symlink_metadata(&target) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => Some(Stage::new(&self.to, names)?),
                Err(e) => return Err(io_error(e)),
                Ok(_) => {
                    if inspect(&self.to, item.model).is_none()
                        || same_file::is_same_file(&src, &target).map_err(io_error)?
                    {
                        return Err(conflict());
                    }
                    None
                }
            };
            let mut hashes = Vec::new();
            for (name, (size, _)) in names.iter().zip(&item.files) {
                let mut output = stage
                    .as_ref()
                    .map(|s| File::create_new(s.dir.join(name)))
                    .transpose()
                    .map_err(io_error)?;
                let mut input = File::open(src.join(name)).map_err(io_error)?;
                let mut remaining = *size;
                let mut hash = Sha256::new();
                while remaining > 0 {
                    let n = remaining.min(buffer.len() as u64) as usize;
                    input.read_exact(&mut buffer[..n]).map_err(io_error)?;
                    hash.update(&buffer[..n]);
                    if let Some(writer) = &mut output {
                        writer.write_all(&buffer[..n]).map_err(io_error)?;
                    }
                    remaining -= n as u64;
                    done += n as u64;
                    progress(done, self.total)?;
                }
                if let Some(file) = output {
                    file.sync_all().map_err(io_error)?;
                }
                let digest: [u8; 32] = hash.finalize().into();
                let copy = stage.as_ref().map_or(&target, |s| &s.dir).join(name);
                if checksum(&copy, &mut buffer, &mut progress, done, self.total)? != digest {
                    return Err(conflict());
                }
                hashes.push(digest);
            }
            copies.push((target, stage, hashes));
        }
        // Everything must pass (including existing copies) before publishing.
        progress(done, self.total)?;
        self.verify_source()?;
        for (dest, stage, _) in &mut copies {
            if let Some(s) = stage {
                if fs::symlink_metadata(&*dest).is_ok() {
                    return Err("目标已存在，迁移中止，原文件未清理。".into());
                }
                fs::rename(&s.dir, &*dest).map_err(io_error)?;
                s.published = true;
            }
        }
        // Once published, recheck source/target identity and contents before
        // cleanup. Failure at this point still leaves every original intact.
        for (item, (dest, _, hashes)) in self.items.iter().zip(&copies) {
            let src = item.model.folder(&self.from);
            if inspect(&self.to, item.model).is_none()
                || same_file::is_same_file(&src, dest).map_err(io_error)?
            {
                return Err("目标文件夹已变化，原文件未清理。".into());
            }
            for (name, expected) in item.model.package().files.iter().zip(hashes) {
                for dir in [&src, dest] {
                    if checksum(
                        &dir.join(name),
                        &mut buffer,
                        &mut progress,
                        done,
                        self.total,
                    )? != *expected
                    {
                        return Err("模型文件校验失败，原文件未清理。".into());
                    }
                }
            }
        }
        self.verify_source()?;
        let mut retained = false;
        for item in &self.items {
            let src = item.model.folder(&self.from);
            for name in item.model.package().files {
                if fs::remove_file(src.join(name)).is_err() {
                    retained = true;
                }
            }
            // Empty-only removal: unrelated files in this folder always stay.
            let _ = fs::remove_dir(src);
        }
        let suffix = if retained {
            "；部分旧副本未能清理，已保留"
        } else {
            ""
        };
        Ok(format!("已迁移 {} 个离线模型{suffix}", self.items.len()))
    }
}

fn checksum(
    path: &Path,
    buf: &mut [u8],
    progress: &mut Progress<'_>,
    done: u64,
    total: u64,
) -> Result<[u8; 32], String> {
    let mut f = File::open(path).map_err(io_error)?;
    let mut hash = Sha256::new();
    loop {
        let n = f.read(buf).map_err(io_error)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
        progress(done, total)?;
    }
    Ok(hash.finalize().into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roots() -> (Stage, Stage) {
        let root = || Stage::new(&std::env::temp_dir(), &[]).unwrap();
        (root(), root())
    }

    fn fixture(root: &Path, model: Model, bytes: &[u8]) -> Stage {
        let dir = model.folder(root);
        fs::create_dir(&dir).unwrap();
        let names = model.package().files;
        for name in names {
            fs::write(dir.join(name), bytes).unwrap();
        }
        Stage {
            dir,
            names,
            published: false,
        }
    }

    fn plan(from: &Stage, to: &Stage) -> Migration {
        plan_migration(&from.dir, &to.dir).unwrap().unwrap()
    }

    #[test]
    fn bilingual_model_is_included_in_storage_migration() {
        let (from, to) = roots();
        let source = fixture(&from.dir, Model::ZipformerBilingual, b"bilingual");
        let migration = plan(&from, &to);
        assert!(migration.description().contains("中英双语"));
        migration.execute(|_, _| Ok(())).unwrap();
        assert!(!source.dir.exists());
        let copied = Stage {
            dir: Model::ZipformerBilingual.folder(&to.dir),
            names: source.names,
            published: false,
        };
        for name in copied.names {
            assert_eq!(fs::read(copied.dir.join(name)).unwrap(), b"bilingual");
        }
    }

    #[test]
    fn migrates_complete_models_and_preserves_unmanaged_data() {
        let (from, to) = roots();
        let sense = fixture(&from.dir, Model::SenseVoice, b"first");
        let zip = fixture(&from.dir, Model::Zipformer, b"second");
        let reused = fixture(&to.dir, Model::Zipformer, b"second");
        let extra = sense.dir.join("notes.txt");
        fs::write(&extra, b"keep").unwrap();
        let mut last = 0;
        let result = plan(&from, &to)
            .execute(|n, total| {
                assert!(n >= last && n <= total);
                assert_eq!(total, 2 * 5 + 4 * 6);
                last = n;
                Ok(())
            })
            .unwrap();
        assert!(result.contains("2 个"));
        assert_eq!(last, 34);
        assert_eq!(fs::read(&extra).unwrap(), b"keep");
        assert!(!sense.dir.join("tokens.txt").exists());
        assert!(!zip.dir.exists());
        assert_eq!(fs::read(reused.dir.join("tokens.txt")).unwrap(), b"second");
        let copied = Stage {
            dir: Model::SenseVoice.folder(&to.dir),
            names: sense.names,
            published: false,
        };
        for name in copied.names {
            assert_eq!(fs::read(copied.dir.join(name)).unwrap(), b"first");
        }
        fs::remove_file(extra).unwrap();
    }

    #[test]
    fn unchanged_paths_and_incomplete_packages_are_ignored() {
        let (from, to) = roots();
        let sense = fixture(&from.dir, Model::SenseVoice, b"x");
        assert!(
            plan_migration(&from.dir, &from.dir.join("."))
                .unwrap()
                .is_none()
        );
        assert!(plan_migration(&from.dir, &from.dir).unwrap().is_none());
        fs::remove_file(sense.dir.join("tokens.txt")).unwrap();
        assert!(plan_migration(&from.dir, &to.dir).unwrap().is_none());
    }

    #[test]
    fn second_package_conflict_keeps_both_originals_and_target_untouched() {
        let (from, to) = roots();
        let one = fixture(&from.dir, Model::SenseVoice, b"a");
        let two = fixture(&from.dir, Model::Zipformer, b"b");
        let conflict = fixture(&to.dir, Model::Zipformer, b"c");
        assert!(plan(&from, &to).execute(|_, _| Ok(())).is_err());
        assert_eq!(fs::read(one.dir.join("tokens.txt")).unwrap(), b"a");
        assert_eq!(fs::read(two.dir.join("tokens.txt")).unwrap(), b"b");
        assert_eq!(fs::read(conflict.dir.join("tokens.txt")).unwrap(), b"c");
        assert_eq!(fs::read_dir(&to.dir).unwrap().count(), 1);
    }

    #[test]
    fn interruption_and_changed_source_leave_no_partials() {
        let (from, to) = roots();
        let model = fixture(&from.dir, Model::SenseVoice, b"x");
        let p = plan(&from, &to);
        let err = p
            .execute(|n, _| {
                if n > 0 {
                    Err("已取消".into())
                } else {
                    Ok(())
                }
            })
            .unwrap_err();
        assert_eq!(err, "已取消");
        let token = model.dir.join("tokens.txt");
        assert_eq!(fs::read(&token).unwrap(), b"x");
        fs::write(&token, b"changed").unwrap();
        assert!(p.execute(|_, _| Ok(())).is_err());
        assert_eq!(fs::read(token).unwrap(), b"changed");
        assert_eq!(fs::read_dir(&to.dir).unwrap().count(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn linked_sources_and_destinations_are_not_followed() {
        use std::os::unix::fs::symlink;
        let (from, to) = roots();
        let sense = fixture(&from.dir, Model::SenseVoice, b"x");
        let link = Model::SenseVoice.folder(&to.dir);
        symlink(&sense.dir, &link).unwrap();
        assert!(plan_migration(&to.dir, &from.dir).unwrap().is_none());
        assert!(plan(&from, &to).execute(|_, _| Ok(())).is_err());
        assert_eq!(fs::read(sense.dir.join("tokens.txt")).unwrap(), b"x");
        fs::remove_file(link).unwrap();
    }
}
