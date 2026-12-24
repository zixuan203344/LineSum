//! Text documents only. Never truncate a live document or delete it to make way
//! for a replacement. The UI confirms recycling before calling this module.
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

fn explain(err: io::Error) -> String {
    match err.kind() {
        io::ErrorKind::AlreadyExists => "同名文件已存在",
        io::ErrorKind::NotFound => "文件或目录不存在",
        io::ErrorKind::InvalidData => "文件不是有效的 UTF-8 文本",
        io::ErrorKind::PermissionDenied => "文件只读、被占用或无访问权限",
        io::ErrorKind::StorageFull => "磁盘空间不足",
        _ => "文件操作失败，请检查磁盘和文件权限",
    }
    .into()
}

fn valid_leaf(name: &str) -> bool {
    if name.trim().is_empty()
        || name.ends_with([' ', '.'])
        || name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        || name.chars().any(char::is_control)
        || name.encode_utf16().count() > 255
    {
        return false;
    }
    // Windows reserves device names even when followed by multiple extensions.
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    !matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CLOCK$" | "CONIN$" | "CONOUT$"
    ) && !stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"))
        .is_some_and(|n| {
            matches!(
                n,
                "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
}

pub(super) fn is_txt(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("txt"))
        && path
            .to_str()
            .is_some_and(|s| !s.contains('\0') && !s.ends_with(['/', '\\', '.']))
        && path
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(valid_leaf)
}

fn check_path(path: &Path) -> Result<(), String> {
    if !is_txt(path) {
        return Err("请选择名称有效的 .txt 文件".into());
    }
    Ok(())
}

/// Resolve a settings draft only after confirmation. Never probe by creating a
/// file: a destination that appears after this check still goes through create().
pub(super) fn save_target(input: &str, current_name: &str) -> Result<(PathBuf, bool), String> {
    let text = input.trim();
    // Explorer's “Copy as path” surrounds paths (including spaces) with quotes.
    let text = text
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(text);
    if text.trim().is_empty() {
        return Err("请输入自动保存路径。".into());
    }
    let mut path = PathBuf::from(text);
    if !path.is_absolute() {
        return Err("请输入完整的绝对路径，或点击“浏览…”选择位置。".into());
    }
    #[cfg(windows)]
    if let Some(std::path::Component::Prefix(prefix)) = path.components().next()
        && matches!(
            prefix.kind(),
            std::path::Prefix::DeviceNS(_) | std::path::Prefix::Verbatim(_)
        )
    {
        return Err("不支持设备路径，请选择普通文件夹。".into());
    }
    if path.components().any(|c| match c {
        std::path::Component::Normal(part) => !part.to_str().is_some_and(valid_leaf),
        _ => false,
    }) {
        return Err("路径包含无效字符、保留名称或过长的文件名。".into());
    }
    let inspect = |p: &Path| match fs::symlink_metadata(p) {
        Ok(m) => Ok(Some(m)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) if e.kind() == io::ErrorKind::NotADirectory => Err("父路径不是文件夹。"),
        Err(_) => Err("无法访问该路径，请检查目录和权限。"),
    };
    let mut target = inspect(&path)?;
    if target.as_ref().is_some_and(fs::Metadata::is_dir) {
        if !valid_leaf(current_name) {
            return Err("当前文件名不可用，请指定完整的 .txt 文件路径。".into());
        }
        path.push(current_name);
        target = inspect(&path)?;
    }
    if !is_txt(&path) {
        return Err("请输入以 .txt 结尾的文件路径，或选择已存在的文件夹。".into());
    }
    if let Some(m) = target {
        if !m.is_file() {
            return Err("目标不是普通文件，请避开同名文件夹或链接。".into());
        }
        if m.permissions().readonly() {
            return Err("目标文件为只读，请另选保存位置。".into());
        }
        return Ok((path, true));
    }
    let parent = path.parent().ok_or("缺少保存文件夹。")?;
    match fs::metadata(parent) {
        Ok(m) if m.is_dir() => Ok((path, false)),
        Ok(_) => Err("父路径不是文件夹。".into()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            Err("保存文件夹不存在，请先创建或重新选择。".into())
        }
        Err(_) => Err("无法访问保存文件夹，请检查路径和权限。".into()),
    }
}

fn existing(path: &Path) -> Result<fs::Metadata, String> {
    check_path(path)?;
    let metadata = fs::symlink_metadata(path).map_err(explain)?;
    if !metadata.is_file() {
        return Err("仅支持普通文本文件，不支持目录或链接".into());
    }
    Ok(metadata)
}

pub(super) fn read(path: &Path) -> Result<String, String> {
    existing(path)?;
    fs::read_to_string(path).map_err(explain)
}

pub(super) fn save(path: &Path, text: &str) -> Result<(), String> {
    let metadata = existing(path)?;
    if metadata.permissions().readonly() {
        return Err("文件只读，请另存为新文件".into());
    }
    write_document(path, text, Some(metadata))
}

pub(super) fn create(path: &Path, text: &str) -> Result<(), String> {
    check_path(path)?;
    write_document(path, text, None)
}

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

fn write_document(path: &Path, text: &str, replacing: Option<fs::Metadata>) -> Result<(), String> {
    // Claim the temporary name exclusively; a stale temp file belongs to someone else.
    for _ in 0..64 {
        let id = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let temp = path.with_file_name(format!(".linesum-{}-{id}.tmp", std::process::id()));
        let mut file = match fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&temp)
        {
            Ok(file) => file,
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(explain(err)),
        };
        let result = (|| -> io::Result<()> {
            #[cfg(unix)]
            if let Some(old) = replacing.as_ref() {
                file.set_permissions(old.permissions())?;
            }
            file.write_all(text.as_bytes())?;
            file.sync_all()?;
            drop(file);
            if replacing.is_some() {
                fs::rename(&temp, path)
            } else {
                move_new(&temp, path)
            }
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temp);
        }
        return result.map_err(explain);
    }
    Err("无法创建临时文件，请稍后重试".into())
}

fn renamed_path(path: &Path, name: &str) -> Result<PathBuf, String> {
    if !valid_leaf(name) {
        return Err("请输入有效文件名，不能包含路径或保留名称".into());
    }
    let target = if name.to_ascii_lowercase().ends_with(".txt") {
        path.with_file_name(name)
    } else {
        path.with_file_name(format!("{name}.txt"))
    };
    check_path(&target)?;
    Ok(target)
}

pub(super) fn rename(path: &Path, new_name: &str) -> Result<PathBuf, String> {
    existing(path)?;
    let target = renamed_path(path, new_name)?;
    if target != path {
        move_new(path, &target).map_err(explain)?;
    }
    Ok(target)
}

#[cfg(windows)]
fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    use windows::{
        Win32::Storage::FileSystem::{MOVEFILE_WRITE_THROUGH, MoveFileExW},
        core::HSTRING,
    };
    // Both paths are validated, NUL-free siblings. Do not set MOVEFILE_REPLACE_EXISTING:
    // the no-overwrite condition must hold at the move, not only when the UI checks.
    unsafe {
        MoveFileExW(
            &HSTRING::from(from),
            &HSTRING::from(to),
            MOVEFILE_WRITE_THROUGH,
        )
    }
    .map_err(|err| io::Error::from_raw_os_error(err.code().0 & 0xffff))
}

#[cfg(not(windows))]
fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    // POSIX rename would replace an existing target. Link first, or fail without
    // touching either file if the volume does not support hard links.
    fs::hard_link(from, to)?;
    fs::remove_file(from)
}

pub(super) fn recycle(path: &Path) -> Result<(), String> {
    existing(path)?;
    #[cfg(windows)]
    {
        recycle_local(path)
    }
    #[cfg(not(windows))]
    {
        Err("当前系统不支持移入回收站，文件已保留".into())
    }
}

#[cfg(windows)]
fn recycle_local(path: &Path) -> Result<(), String> {
    use windows::{
        Win32::{
            Foundation::HANDLE,
            Storage::FileSystem::{GetDriveTypeW, GetVolumePathNameW},
            System::{
                Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
                WindowsProgramming::DRIVE_FIXED,
            },
            UI::Shell::{
                BHID_Transfer, FOLDERID_RecycleBinFolder, IShellItem, ITransferSource,
                KF_FLAG_DEFAULT, SHCreateItemFromParsingName, SHGetKnownFolderItem, TSF_NORMAL,
            },
        },
        core::{HSTRING, PCWSTR},
    };

    let absolute = path.canonicalize().map_err(explain)?;
    let name = absolute.to_str().ok_or("无法识别文件路径")?;
    let name = name.strip_prefix(r"\\?\").unwrap_or(name);
    let unsupported = "仅支持将本地固定磁盘的文件移入回收站";
    if name.as_bytes().get(1..3) != Some(b":\\") {
        return Err(unsupported.into());
    }
    let wide = HSTRING::from(name);
    let mut root = vec![0u16; 32768];
    // GetVolumePathNameW returns a NUL-terminated volume path on success.
    unsafe {
        GetVolumePathNameW(&wide, &mut root).map_err(|_| unsupported)?;
        if GetDriveTypeW(PCWSTR(root.as_ptr())) != DRIVE_FIXED {
            return Err(unsupported.into());
        }
        CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .ok()
            .map_err(|_| "无法初始化系统回收站")?;
    }
    // Only ask the shell to recycle. Do not issue a delete with an optional
    // undo flag: on unsupported volumes that could permanently delete the file.
    let result = (|| -> windows::core::Result<()> {
        unsafe {
            let item: IShellItem = SHCreateItemFromParsingName(&wide, None)?;
            let source: ITransferSource = item.GetParent()?.BindToHandler(None, &BHID_Transfer)?;
            let bin: IShellItem = SHGetKnownFolderItem(
                &FOLDERID_RecycleBinFolder,
                KF_FLAG_DEFAULT,
                HANDLE::default(),
            )?;
            source.RecycleItem(&item, &bin, TSF_NORMAL.0 as u32)?;
        }
        Ok(())
    })();
    // All shell interfaces have dropped, including on failure.
    unsafe { CoUninitialize() };
    result.map_err(|_| "无法移入回收站，请检查磁盘支持和文件权限".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_text_names() {
        let path = Path::new("目录/原件.txt");
        assert!(is_txt(path));
        assert!(!is_txt(Path::new("账簿.txt.bak")));
        assert!(!is_txt(Path::new("无效\0目录/原件.txt")));
        assert_eq!(
            renamed_path(path, "账单.二月").unwrap(),
            Path::new("目录/账单.二月.txt")
        );
        assert_eq!(
            renamed_path(path, "收入.TXT").unwrap(),
            Path::new("目录/收入.TXT")
        );
        for name in [
            "",
            " ",
            ".",
            "..",
            ".txt",
            "../x",
            r"..\x",
            r"C:\x",
            "x:y",
            "a/b",
            "a.",
            "a ",
            "*",
            "a\0b",
            "NUL",
            "cOn.Txt",
            "prn.tmp",
            "aux .txt",
            "COM1",
            "Lpt9.txt",
            "COM¹",
            "CONOUT$",
            "NUL.test.txt",
        ] {
            assert!(renamed_path(path, name).is_err(), "{name:?}");
        }
        assert!(renamed_path(path, &"中".repeat(252)).is_err());
    }

    #[test]
    fn isolated_utf8_writes_and_rename_never_clobber() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("linesum-test-{}-{nonce}", std::process::id()));
        fs::create_dir(&dir).unwrap(); // Must be a new, exclusively owned directory.
        let a = dir.join("工作表.txt");
        let b = dir.join("已有.TXT");
        create(&a, "结果 = 3 米").unwrap();
        create(&b, "保留").unwrap();
        assert!(create(&a, "不应写入").is_err());
        assert!(rename(&a, "已有.TXT").is_err());
        assert_eq!(read(&a).unwrap(), "结果 = 3 米");
        assert_eq!(read(&b).unwrap(), "保留");
        save(&a, "一行\n二行").unwrap();
        let c = rename(&a, "修改后").unwrap();
        assert_eq!(c, dir.join("修改后.txt"));
        assert!(!a.exists());
        assert_eq!(read(&c).unwrap(), "一行\n二行");
        fs::write(&b, [0xff, 0xfe]).unwrap();
        assert!(read(&b).is_err());
        fs::remove_file(&b).unwrap();
        fs::remove_file(&c).unwrap();
        fs::remove_dir(&dir).unwrap(); // Also verifies no temporary file leaked.
    }
}
