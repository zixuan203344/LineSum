//! No shell, service or elevated helper. The portable EXE is the only file
//! being updated. Preserve its predecessor, and roll back a failed second move.
use super::{Asset, CURRENT};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

#[derive(Clone, Default)]
pub(super) struct InstallGate(Arc<Mutex<bool>>);

impl InstallGate {
    // Downloads need not block closing. If the two final renames are in
    // progress, closing waits just for this critical section, never for HTTP.
    pub(super) fn shutdown(&self) {
        if let Ok(mut closed) = self.0.lock() {
            *closed = true;
        }
    }
}

struct Staged(PathBuf);
impl Drop for Staged {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        use windows::{
            Win32::Storage::FileSystem::{MOVEFILE_WRITE_THROUGH, MoveFileExW},
            core::HSTRING,
        };
        // SAFETY: paths are siblings obtained from the current executable.
        // MOVEFILE_REPLACE_EXISTING is deliberately not set.
        unsafe {
            MoveFileExW(
                &HSTRING::from(from),
                &HSTRING::from(to),
                MOVEFILE_WRITE_THROUGH,
            )
        }
        .map_err(|e| io::Error::from_raw_os_error(e.code().0 & 0xffff))
    }
    #[cfg(not(windows))]
    {
        fs::hard_link(from, to)?;
        fs::remove_file(from)
    }
}

fn replace_with(
    target: &Path,
    stage: &Path,
    backup: &Path,
    mut rename: impl FnMut(&Path, &Path) -> io::Result<()>,
) -> Result<(), String> {
    rename(target, backup).map_err(|e| format!("原程序正在使用或目录不可写，原版本保留。{e}"))?;
    if let Err(error) = rename(stage, target) {
        if rename(backup, target).is_err() {
            return Err(format!(
                "安装未完成，请将备份 {} 还原为 LineSum.exe。",
                backup.display()
            ));
        }
        return Err(format!("无法安装新版，已还原旧版本。{error}"));
    }
    Ok(())
}

pub(super) fn install(
    dest: &Path,
    asset: &Asset,
    bytes: &[u8],
    gate: &InstallGate,
) -> Result<PathBuf, String> {
    if bytes.len() != asset.size || !bytes.starts_with(b"MZ") {
        return Err("下载不完整或不是 Windows 程序，已取消更新。".into());
    }
    let actual = format!("{:x}", Sha256::digest(bytes));
    if actual != asset.sha256 {
        return Err("SHA-256 校验失败，未替换原程序。".into());
    }
    let file = fs::symlink_metadata(dest).map_err(|e| format!("无法读取当前程序：{e}"))?;
    if !file.is_file()
        || file.permissions().readonly()
        || !dest
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("LineSum.exe"))
    {
        return Err("请从可写目录的 LineSum.exe 运行，或前往发布页手动下载。".into());
    }
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let stage_path = dest.with_file_name(format!(".LineSum-{nonce}.tmp"));
    let backup = dest.with_file_name(format!("LineSum-v{CURRENT}-{nonce}.bak"));
    let mut output = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&stage_path)
        .map_err(|e| format!("无法写入程序目录，请手动下载。{e}"))?;
    let stage = Staged(stage_path);
    output
        .write_all(bytes)
        .and_then(|_| output.sync_all())
        .map_err(|e| format!("写入更新失败：{e}"))?;
    drop(output);
    let mut verify = File::open(&stage.0).map_err(|e| format!("无法复核更新文件：{e}"))?;
    let mut digest = Sha256::new();
    io::copy(&mut verify, &mut digest).map_err(|e| format!("无法读取更新文件：{e}"))?;
    if format!("{:x}", digest.finalize()) != actual {
        return Err("写入后的文件校验失败，原版本保留。".into());
    }
    drop(verify);
    let closed = gate.0.lock().map_err(|_| "更新已取消")?;
    if *closed {
        return Err("正在退出，取消安装。".into());
    }
    replace_with(dest, &stage.0, &backup, move_new)?;
    Ok(backup)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn verify_before_replacing_and_keep_the_previous_file() {
        let dir = std::env::temp_dir().join(format!(
            "linesum-test-install-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let exe = dir.join("LineSum.exe");
        let bytes = b"MZ test fixture only";
        let old = b"old fixture";
        fs::write(&exe, old).unwrap();
        let asset = Asset {
            tag: "v1.0.0".to_owned(),
            size: bytes.len(),
            sha256: format!("{:x}", Sha256::digest(bytes)),
        };
        let gate = InstallGate::default();
        let mut corrupt = bytes.to_vec();
        corrupt[4] = b'x';
        assert!(install(&exe, &asset, &corrupt, &gate).is_err());
        assert!(install(&exe, &asset, &bytes[..4], &gate).is_err());
        assert_eq!(fs::read(&exe).unwrap(), old);
        let shutdown = InstallGate::default();
        shutdown.shutdown();
        assert!(install(&exe, &asset, bytes, &shutdown).is_err());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        let backup = install(&exe, &asset, bytes, &gate).unwrap();
        assert_eq!(fs::read(&exe).unwrap(), bytes);
        assert_eq!(fs::read(&backup).unwrap(), old);
        fs::remove_file(backup).unwrap();
        fs::remove_file(exe).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn an_install_failure_after_backup_rolls_back() {
        let original = Path::new("LineSum.exe");
        let backup = Path::new("previous.bak");
        let stage = Path::new("staged.tmp");
        let mut step = 0;
        let err = replace_with(original, stage, backup, |a, b| {
            step += 1;
            match step {
                1 => assert_eq!((a, b), (original, backup)),
                2 => {
                    assert_eq!((a, b), (stage, original));
                    return Err(io::ErrorKind::PermissionDenied.into());
                }
                3 => assert_eq!((a, b), (backup, original)),
                _ => panic!(),
            }
            Ok(())
        })
        .unwrap_err();
        assert_eq!(step, 3);
        assert!(err.contains("已还原"));
    }
}
