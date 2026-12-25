//! On-demand font discovery. Check portable fonts by the executable and in fonts/ and font/
//! first, then scan just the metadata of the installed system families.
use std::{
    borrow::Cow,
    collections::HashSet,
    fs::{self, File},
    io::{Read, Seek, SeekFrom},
    path::{Component, Path, PathBuf},
    sync::OnceLock,
};
use ttf_parser::{Face as Font, PlatformId, RawFace, RawFaceTables, Tag, name_id};

const MAX_FILE: u64 = 128 * 1024 * 1024;
const MAX_FACES: u32 = 128;
const MAX_TABLE: u32 = 2 * 1024 * 1024;
const PORTABLE_DIRS: [&str; 3] = ["", "fonts", "font"];

// Keep only the fallback for the lifetime of the process. Epaint can borrow
// this TTC for the UI and editor too, avoiding large copies on startup or DPI
// changes. Arbitrary fonts selected in the picker remain reclaimable.
pub(crate) fn cjk_fallback() -> Option<(&'static Path, &'static [u8])> {
    static CJK: OnceLock<Option<(PathBuf, Vec<u8>)>> = OnceLock::new();
    CJK.get_or_init(|| {
        let fonts = std::env::var_os("WINDIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| "C:/Windows".into())
            .join("Fonts");
        [
            fonts.join("msyh.ttc"),
            fonts.join("simhei.ttf"),
            fonts.join("simsun.ttc"),
            "/System/Library/Fonts/PingFang.ttc".into(),
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc".into(),
            "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc".into(),
        ]
        .into_iter()
        .find_map(|path| {
            let bytes = fs::read(&path).ok()?;
            Some((path.canonicalize().unwrap_or(path), bytes))
        })
    })
    .as_ref()
    .map(|(path, bytes)| (path.as_path(), bytes.as_slice()))
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Face {
    pub name: String,
    pub mono: bool,
    pub cjk: bool,
    pub digits: bool,
    pub index: u32,
    // System files retain their canonical absolute paths. A portable font
    // stores a relative path so the entire directory can be moved.
    file: PathBuf,
    // Prepared once by the background scanner, including translated names.
    // Older saved settings simply have no search keys; the list is always
    // searched against the freshly scanned catalogue, never the saved face.
    #[serde(default)]
    keys: Vec<String>,
}

pub(crate) fn search_key(name: &str) -> String {
    name.chars()
        .filter(|c| !c.is_whitespace())
        .map(crate::engine::normalize_char)
        .flat_map(char::to_lowercase)
        .collect()
}

fn search_keys(font: &Font<'_>, display: &str, family: &str, file: &Path) -> Vec<String> {
    let mut keys = vec![search_key(display)];
    let mut add = |name: &str| {
        let key = search_key(name.trim_matches('\0'));
        if !key.is_empty() && keys.len() < 16 && !keys.contains(&key) {
            keys.push(key);
        }
    };
    add(family);
    if let Some(stem) = file.file_stem().and_then(|s| s.to_str()) {
        add(stem);
    }
    if let Some(relative) = local_name(file) {
        let filename = relative.rsplit('/').next().unwrap_or(relative);
        add(filename);
        add(relative);
    }
    for record in font.names().into_iter().take(2048) {
        if matches!(
            record.name_id,
            name_id::FAMILY
                | name_id::TYPOGRAPHIC_FAMILY
                | name_id::FULL_NAME
                | name_id::POST_SCRIPT_NAME
        ) && record.name.len() <= 512
            && (record.platform_id == PlatformId::Unicode
                || matches!(record.language_id & 0x03ff, 4 | 9))
            && let Some(name) = record.to_string()
        {
            add(&name);
        }
    }
    keys
}

impl Face {
    pub(crate) fn local_filename(&self) -> Option<&str> {
        local_name(&self.file)
    }

    /// Display name wins ties with aliases, but any exact match beats a prefix.
    pub(crate) fn match_rank(&self, query: &str) -> Option<u8> {
        self.keys
            .iter()
            .enumerate()
            .filter_map(|(index, name)| {
                let rank = if name == query {
                    0
                } else if name.starts_with(query) {
                    2
                } else if name.contains(query) {
                    4
                } else {
                    return None;
                };
                Some(rank + u8::from(index != 0))
            })
            .min()
    }

    #[cfg(test)]
    pub(crate) fn test_face(name: &str, alias: &str) -> Self {
        Self {
            name: name.to_owned(),
            mono: false,
            cjk: true,
            digits: true,
            index: 0,
            file: PathBuf::new(),
            keys: vec![search_key(name), search_key(alias)],
        }
    }

    #[cfg(test)]
    pub(crate) fn test_local(name: &str, file: &str) -> Self {
        Self {
            file: file.into(),
            ..Self::test_face(name, file)
        }
    }

    fn local_bytes(&self, root: &Path) -> Option<Cow<'static, [u8]>> {
        if self.index != 0 {
            return None;
        }
        let (face, bytes) = read_local(root, &self.file)?;
        (self.name == face.name && self.digits == face.digits && self.cjk == face.cjk)
            .then_some(Cow::Owned(bytes))
    }

    /// Revalidate saved settings and TTC membership on use. A font may have
    /// been moved, uninstalled, or replaced since the last session.
    pub fn bytes(&self) -> Option<Cow<'static, [u8]>> {
        if self.index >= MAX_FACES {
            return None;
        }
        if self.file.is_relative() {
            return self.local_bytes(&executable_directory()?);
        }
        let (file, size) = directories()
            .iter()
            .find_map(|root| open(root, &self.file))?;
        let bytes = if let Some((path, cached)) = cjk_fallback()
            && self.file == path
            && cached.len() as u64 == size
        {
            Cow::Borrowed(cached)
        } else {
            Cow::Owned(read_bytes(file, size)?)
        };
        let font = outline_font(&bytes, self.index)?;
        if family(&font)?.0 != self.name {
            return None;
        }
        Some(bytes)
    }
}

fn executable_directory() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    if !dir.is_absolute() {
        return None;
    }
    dir.canonicalize().ok()
}

fn local_name(file: &Path) -> Option<&str> {
    let name = file.to_str()?;
    // Portable settings use forward slashes on every OS. Accept only the
    // three explicitly supported locations, never arbitrary nested paths.
    if name.contains(['\\', ':', '\0']) {
        return None;
    }
    if let Some((dir, leaf)) = name.split_once('/')
        && (dir.is_empty() || !PORTABLE_DIRS.contains(&dir) || leaf.contains('/'))
    {
        return None;
    }
    let ext = file.extension()?.to_str()?;
    (ext.eq_ignore_ascii_case("ttf") || ext.eq_ignore_ascii_case("otf")).then_some(name)
}

fn portable_directory(root: &Path, dir: &str) -> Option<PathBuf> {
    if dir.is_empty() {
        return Some(root.to_owned());
    }
    let path = root.join(dir);
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_dir() || meta.is_symlink() {
        return None;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Do not follow directory junctions to another folder or drive.
        if meta.file_attributes() & 0x400 != 0 {
            return None;
        }
    }
    Some(path)
}

fn read_bytes(file: File, size: u64) -> Option<Vec<u8>> {
    let mut bytes = Vec::with_capacity(size as usize);
    (file.take(size + 1).read_to_end(&mut bytes).ok()? as u64 == size).then_some(bytes)
}

fn outline_font(bytes: &[u8], index: u32) -> Option<Font<'_>> {
    let font = Font::parse(bytes, index).ok()?;
    let tables = font.tables();
    (tables.glyf.is_some() || tables.cff.is_some() || tables.cff2.is_some()).then_some(font)
}

// Inspect one local file at a time. Unlike the system metadata scan, also
// validate outlines before listing a newly dropped, possibly truncated file.
fn read_local(root: &Path, file: &Path) -> Option<(Face, Vec<u8>)> {
    let relative = local_name(file)?;
    let (dir, leaf) = relative.split_once('/').unwrap_or(("", relative));
    let folder = portable_directory(root, dir)?;
    let path = folder.join(leaf);
    if !root.is_absolute() || !path.symlink_metadata().ok()?.is_file() {
        return None;
    }
    let (handle, size) = open(&folder, &path)?;
    let bytes = read_bytes(handle, size)?;
    if ttf_parser::fonts_in_collection(&bytes).is_some() {
        return None;
    }
    let font = outline_font(&bytes, 0)?;
    if font.ascender() <= font.descender() {
        return None;
    }
    let (_, _, face) = describe(&font, file, 0, true)?;
    Some((face, bytes))
}

fn directories() -> Vec<PathBuf> {
    let mut dirs = Vec::<PathBuf>::new();
    #[cfg(windows)]
    {
        let windows = std::env::var_os("WINDIR").unwrap_or_else(|| "C:/Windows".into());
        dirs.push(PathBuf::from(windows).join("Fonts"));
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            dirs.push(PathBuf::from(local).join("Microsoft/Windows/Fonts"));
        }
    }
    #[cfg(target_os = "macos")]
    {
        dirs.extend([
            PathBuf::from("/System/Library/Fonts"),
            "/Library/Fonts".into(),
        ]);
        if let Some(home) = std::env::var_os("HOME") {
            dirs.push(PathBuf::from(home).join("Library/Fonts"));
        }
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        dirs.extend([
            PathBuf::from("/usr/share/fonts"),
            "/usr/local/share/fonts".into(),
        ]);
        if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
            dirs.push(home.join(".local/share/fonts"));
            dirs.push(home.join(".fonts"));
        }
    }
    dirs.into_iter()
        .filter_map(|p| p.canonicalize().ok())
        .collect()
}

fn allowed(root: &Path, file: &Path) -> bool {
    file.strip_prefix(root).is_ok_and(|relative| {
        relative.components().all(
            |c| matches!(c, Component::Normal(s) if s.to_str().is_some_and(|s| !s.contains(':'))),
        )
    }) && file
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|ext| {
            ["ttf", "otf", "ttc", "otc"]
                .iter()
                .any(|e| ext.eq_ignore_ascii_case(e))
        })
}

fn open(root: &Path, file: &Path) -> Option<(File, u64)> {
    if !allowed(root, file) {
        return None;
    }
    let path = file.canonicalize().ok()?;
    if !allowed(root, &path) || !path.is_file() {
        return None;
    }
    let file = File::open(path).ok()?;
    let size = file.metadata().ok()?.len();
    (12..=MAX_FILE).contains(&size).then_some((file, size))
}

// Prefer the translated family name in the UI, but use a stable typographic
// family for grouping: Windows may put "Light" or "Semibold" in a legacy name.
fn family(font: &Font<'_>) -> Option<(String, String)> {
    let mut display = (u8::MAX, String::new());
    let mut key = (u8::MAX, String::new());
    for record in font.names().into_iter().take(2048) {
        let legacy: u8 = match record.name_id {
            name_id::TYPOGRAPHIC_FAMILY => 0,
            name_id::FAMILY => 1,
            _ => continue,
        };
        if record.name.len() > 512 {
            continue;
        }
        let Some(raw) = record.to_string().or_else(|| {
            (record.platform_id == PlatformId::Macintosh && record.name.is_ascii())
                .then(|| String::from_utf8_lossy(record.name).into_owned())
        }) else {
            continue;
        };
        let name = raw.trim_matches(['\0', ' ']);
        if name.is_empty() || name.starts_with('@') || name.contains(char::is_control) {
            continue;
        }
        let locale = match (record.platform_id, record.language_id) {
            (PlatformId::Windows, 0x0804 | 0x1004) => 0,
            (PlatformId::Windows, id) if id & 0x03ff == 4 => 1,
            _ if name.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c)) => 2,
            (PlatformId::Windows, 0x0409) => 3,
            _ => 4,
        };
        let priority = 2 * locale + legacy;
        if priority < display.0 {
            display = (priority, name.to_owned());
        }
        let identity = 2 * legacy + u8::from(locale != 3);
        if identity < key.0 {
            key = (identity, name.to_lowercase());
        }
    }
    if display.1.is_empty()
        || [
            "icon",
            "emoji",
            "symbol",
            "dingbat",
            "wingdings",
            "webdings",
            "marlett",
            "mdl2 assets",
            "fontawesome",
            "font awesome",
            "barcode",
            "图标",
            "条码",
        ]
        .iter()
        .any(|&s| key.1.contains(s) || display.1.contains(s))
    {
        return None;
    }
    Some((display.1, key.1))
}

type Rank = (bool, u16, u16, bool, bool);

fn describe(font: &Font<'_>, file: &Path, index: u32, local: bool) -> Option<(Rank, String, Face)> {
    let (name, family) = family(font)?;
    let advance = |c| {
        let glyph = font.glyph_index(c)?;
        font.glyph_hor_advance(glyph).filter(|&w| w != 0)
    };
    let covers = |sample: &str| sample.chars().all(|c| advance(c).is_some());
    let cjk = covers("中文米元");
    let digits = covers("0123456789");
    let numeric_only = !cjk && !covers("AaMiWz");
    if numeric_only && !(local && digits) {
        return None;
    }
    // Some Chinese fonts are dual-width without setting post.isFixedPitch.
    let mono = font.is_monospaced()
        || numeric_only && "123456789".chars().all(|c| advance(c) == advance('0'))
        || advance('i').is_some_and(|half| {
            let close = |ch, target| advance(ch).is_some_and(|w| w.abs_diff(target) <= 1);
            "WmM10 .+".chars().all(|c| close(c, half))
                && (!cjk || "中文米".chars().all(|c| close(c, half.saturating_mul(2))))
        });
    let rank = (
        font.is_italic() || font.is_oblique(),
        font.width().to_number().abs_diff(5),
        font.weight().to_number().abs_diff(400),
        font.is_bold(),
        !font.is_regular(),
    );
    let keys = search_keys(font, &name, &family, file);
    Some((
        rank,
        family,
        Face {
            name,
            mono,
            cjk,
            digits,
            index,
            file: file.into(),
            keys,
        },
    ))
}

fn block(file: &mut (impl Read + Seek), size: u64, offset: u64, length: u32) -> Option<Vec<u8>> {
    if length > MAX_TABLE || offset.checked_add(u64::from(length))? > size {
        return None;
    }
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut bytes = vec![0; length as usize];
    file.read_exact(&mut bytes).ok()?;
    Some(bytes)
}

// Table offsets in TTC records, just like standalone fonts, are relative to
// the file start. Load only the directory and the tables used by describe().
fn inspect(
    file: &mut (impl Read + Seek),
    size: u64,
    offset: u64,
    path: &Path,
    index: u32,
) -> Option<(Rank, String, Face)> {
    let header = block(
        file,
        size,
        offset,
        size.checked_sub(offset)?.min(4096) as u32,
    )?;
    let raw = RawFace::parse(&header, 0).ok()?;
    let record = |tag: &[u8; 4]| {
        let tag = Tag::from_bytes(tag);
        raw.table_records
            .binary_search_by(|r| r.tag.cmp(&tag))
            .map(|(_, r)| r)
    };
    if record(b"glyf").is_none() && record(b"CFF ").is_none() && record(b"CFF2").is_none() {
        return None;
    }
    let mut read = |tag| {
        let r = record(tag)?;
        block(file, size, u64::from(r.offset), r.length)
    };
    let head = read(b"head")?;
    let hhea = read(b"hhea")?;
    let maxp = read(b"maxp")?;
    let name = read(b"name")?;
    let cmap = read(b"cmap")?;
    let hmtx = read(b"hmtx")?;
    let os2 = read(b"OS/2");
    let post = read(b"post");
    let font = Font::from_raw_tables(RawFaceTables {
        head: &head,
        hhea: &hhea,
        maxp: &maxp,
        name: Some(&name),
        cmap: Some(&cmap),
        hmtx: Some(&hmtx),
        os2: os2.as_deref(),
        post: post.as_deref(),
        ..Default::default()
    })
    .ok()?;
    describe(&font, path, index, false)
}

fn visit(root: &Path, dir: &Path, depth: u8, out: &mut Vec<(Rank, String, Face)>) {
    let Ok(files) = fs::read_dir(dir) else { return };
    for entry in files.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if kind.is_dir() && depth < 4 {
            if let Ok(sub) = path.canonicalize()
                && sub.starts_with(root)
            {
                visit(root, &sub, depth + 1, out);
            }
            continue;
        }
        if !kind.is_file() {
            continue;
        }
        let Some((mut file, size)) = open(root, &path) else {
            continue;
        };
        let mut head = [0; 12];
        if file.read_exact(&mut head).is_err() {
            continue;
        }
        if let Some(count) = ttf_parser::fonts_in_collection(&head) {
            if count > MAX_FACES {
                continue;
            }
            let Some(offsets) = block(&mut file, size, 12, count * 4) else {
                continue;
            };
            for (i, bytes) in offsets.as_chunks::<4>().0.iter().enumerate() {
                let offset = u32::from_be_bytes(*bytes);
                out.extend(inspect(&mut file, size, u64::from(offset), &path, i as u32));
            }
        } else {
            out.extend(inspect(&mut file, size, 0, &path, 0));
        }
    }
}

pub(crate) fn scan() -> Vec<Face> {
    scan_in(executable_directory().as_deref(), &directories())
}

fn scan_in(local: Option<&Path>, installed: &[PathBuf]) -> Vec<Face> {
    let mut faces = Vec::new();
    if let Some(root) = local {
        for dir in PORTABLE_DIRS {
            let Some(folder) = portable_directory(root, dir) else {
                continue;
            };
            let Ok(files) = fs::read_dir(folder) else {
                continue;
            };
            let first = faces.len();
            for entry in files.flatten() {
                let Ok(mut name) = entry.file_name().into_string() else {
                    continue;
                };
                if !dir.is_empty() {
                    name = format!("{dir}/{name}");
                }
                if let Some((face, _)) = read_local(root, Path::new(&name)) {
                    faces.push(face);
                }
            }
            // Group by location first; same-name files remain distinct.
            faces[first..].sort_by_cached_key(|f| (f.name.to_lowercase(), f.file.clone()));
        }
    }
    let mut candidates = Vec::new();
    for root in installed {
        visit(root, root, 0, &mut candidates);
    }
    candidates.sort_unstable_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.2.file.cmp(&b.2.file))
            .then_with(|| a.2.index.cmp(&b.2.index))
    });
    let mut families = HashSet::new();
    let mut names = HashSet::new();
    let mut system: Vec<_> = candidates
        .into_iter()
        .filter_map(|(_, key, face)| {
            (families.insert(key) && names.insert(face.name.to_lowercase())).then_some(face)
        })
        .collect();
    system.sort_by_cached_key(|f| f.name.to_lowercase());
    faces.extend(system);
    faces
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new() -> Self {
            use std::sync::atomic::{AtomicUsize, Ordering};
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let nonce = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path = std::env::temp_dir()
                .join(format!("linesum-fonts-{}-{nonce}-{id}", std::process::id()));
            fs::create_dir(&path).unwrap();
            Self(path.canonicalize().unwrap())
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn portable_fonts_are_first_distinct_searchable_and_relocatable() {
        let defs = eframe::egui::FontDefinitions::default();
        let hack = defs.font_data["Hack"].font.as_ref();
        let temp = TestDirectory::new();
        let app = temp.0.join("app");
        let installed = temp.0.join("system");
        fs::create_dir_all(app.join("sub")).unwrap();
        fs::create_dir(&installed).unwrap();
        for file in ["Regular.TtF", "Bold.oTf", "Other.ttc", "sub/Hidden.ttf"] {
            fs::write(app.join(file), hack).unwrap();
        }
        fs::write(app.join("Broken.ttf"), &hack[..64]).unwrap();
        fs::write(
            app.join("Icons.otf"),
            defs.font_data["NotoEmoji-Regular"].font.as_ref(),
        )
        .unwrap();
        fs::write(installed.join("Hack.ttf"), hack).unwrap();
        fs::write(installed.join("Duplicate.ttf"), hack).unwrap();
        let faces = scan_in(Some(&app), &[installed]);
        assert_eq!(
            faces.iter().map(Face::local_filename).collect::<Vec<_>>(),
            [Some("Bold.oTf"), Some("Regular.TtF"), None]
        );
        assert!(faces.iter().all(|f| f.name == "Hack"));
        assert_ne!(faces[0], faces[1]);
        assert_eq!(faces[0].match_rank(&search_key("bold.OTF")), Some(1));
        assert_eq!(faces[1].match_rank(&search_key("Regular")), Some(1));
        assert_eq!(faces[2].match_rank(&search_key("Hack")), Some(0));
        let mut saved = serde_json::to_value(&faces[0]).unwrap();
        assert_eq!(saved["file"], "Bold.oTf");
        saved.as_object_mut().unwrap().remove("keys");
        let mut restored: Face = serde_json::from_value(saved).unwrap();
        let moved = temp.0.join("moved");
        fs::rename(&app, &moved).unwrap();
        assert!(restored.local_bytes(&app).is_none());
        assert_eq!(restored.local_bytes(&moved).unwrap().as_ref(), hack);
        restored.index = 1;
        assert!(restored.local_bytes(&moved).is_none());
        restored.index = 0;
        restored.name.push('!');
        assert!(restored.local_bytes(&moved).is_none());
        fs::write(moved.join("Bold.oTf"), &hack[..64]).unwrap();
        assert!(faces[0].local_bytes(&moved).is_none());
    }

    #[test]
    fn portable_fonts_follow_directory_priority_and_survive_a_move() {
        let defs = eframe::egui::FontDefinitions::default();
        let hack = defs.font_data["Hack"].font.as_ref();
        let temp = TestDirectory::new();
        let root = temp.0.join("LineSum");
        let system = temp.0.join("installed");
        fs::create_dir_all(root.join("fonts/nested")).unwrap();
        fs::create_dir_all(root.join("font")).unwrap();
        fs::create_dir(&system).unwrap();
        for name in [
            "Same.ttf",
            "fonts/Same.ttf",
            "font/Same.ttf",
            "fonts/nested/Skip.otf",
        ] {
            fs::write(root.join(name), hack).unwrap();
        }
        fs::write(system.join("Same.ttf"), hack).unwrap();
        let faces = scan_in(Some(&root), &[system]);
        assert_eq!(
            faces.iter().map(Face::local_filename).collect::<Vec<_>>(),
            [
                Some("Same.ttf"),
                Some("fonts/Same.ttf"),
                Some("font/Same.ttf"),
                None
            ]
        );
        let moved = temp.0.join("Moved");
        fs::rename(&root, &moved).unwrap();
        for face in &faces[..3] {
            assert_eq!(face.match_rank(&search_key("same.ttf")), Some(1));
            let restored: Face =
                serde_json::from_str(&serde_json::to_string(face).unwrap()).unwrap();
            assert_eq!(restored.local_bytes(&moved).unwrap().as_ref(), hack);
        }
        assert_eq!(faces[1].match_rank(&search_key("fonts/Same.ttf")), Some(1));
        fs::remove_file(moved.join("fonts/Same.ttf")).unwrap();
        assert!(faces[1].local_bytes(&moved).is_none());
        assert!(faces[2].local_bytes(&moved).is_some());
    }

    #[test]
    fn portable_settings_only_accept_files_in_named_locations() {
        for path in [
            "fonts/../Local.ttf",
            "font/sub/Local.ttf",
            "fonts//Local.ttf",
            "fonts/./Local.ttf",
            "font/Local.ttc",
            "font/D:Other.otf",
            "fonts/Local.ttf:Other.ttf",
            "sub/Local.ttf",
            r"sub\Local.ttf",
            "../Local.ttf",
            r"..\Local.ttf",
            "./Local.ttf",
            "/Local.ttf",
            r"D:\Local.ttf",
            "a:b.ttf",
            "Local.ttc",
            "Local.otc",
            "Local.txt",
            "",
        ] {
            let face = Face::test_local("Hack", path);
            assert_eq!(face.local_filename(), None, "{path}");
        }
        assert_eq!(
            Face::test_local("Hack", "字体.OTF").local_filename(),
            Some("字体.OTF")
        );
    }

    #[test]
    fn only_portable_fonts_can_have_just_the_ten_digits() {
        let defs = eframe::egui::FontDefinitions::default();
        let mut bytes = defs.font_data["Hack"].font.to_vec();
        // Replace the test font's character map with a single format-6
        // subtable containing only the ten decimal digits, retaining the
        // original glyphs, outlines, advances and family names.
        let font = Font::parse(&bytes, 0).unwrap();
        let record = font
            .raw_face()
            .table_records
            .binary_search_by(|r| r.tag.cmp(&Tag::from_bytes(b"cmap")))
            .unwrap()
            .1;
        let cmap: Vec<u8> = [0u16, 1, 3, 1, 0, 12, 6, 30, 0, 48, 10]
            .into_iter()
            .chain(('0'..='9').map(|c| font.glyph_index(c).unwrap().0))
            .flat_map(u16::to_be_bytes)
            .collect();
        let start = record.offset as usize;
        bytes[start..start + cmap.len()].copy_from_slice(&cmap);
        let temp = TestDirectory::new();
        fs::write(temp.0.join("Display.ttf"), &bytes).unwrap();
        let local = scan_in(Some(&temp.0), &[]);
        assert_eq!(local.len(), 1);
        assert!(local[0].digits && !local[0].cjk);
        assert_eq!(local[0].local_bytes(&temp.0).unwrap().as_ref(), bytes);
        assert!(scan_in(None, std::slice::from_ref(&temp.0)).is_empty());
    }

    #[test]
    fn font_paths_stay_below_the_allowed_root() {
        let root = Path::new("Fonts");
        assert!(allowed(root, Path::new("Fonts/local/中文.TTC")));
        for bad in [
            "Other/num.ttf",
            "Fonts/../num.otf",
            "Fonts/x.ttf:data.ttf",
            "Fonts/x.txt",
        ] {
            assert!(!allowed(root, Path::new(bad)), "{bad}");
        }
    }

    #[test]
    fn custom_fallback_reuses_bytes_and_still_validates_the_face() {
        let Some((path, data)) = cjk_fallback() else {
            return;
        };
        let Some((_, _, mut face)) = Font::parse(data, 0)
            .ok()
            .and_then(|font| describe(&font, path, 0, false))
        else {
            return;
        };
        if !directories().iter().any(|root| allowed(root, path)) {
            return;
        }
        let bytes = face.bytes().unwrap();
        assert!(std::ptr::eq(data, bytes.as_ref()));
        face.name.push('!');
        assert!(face.bytes().is_none());
    }

    #[test]
    fn metadata_scan_uses_bounded_tables_and_rejects_icons() {
        let defs = eframe::egui::FontDefinitions::default();
        let sample = |name: &str| {
            let data = defs.font_data[name].font.as_ref();
            inspect(
                &mut Cursor::new(data),
                data.len() as u64,
                0,
                Path::new("sample.ttf"),
                0,
            )
        };
        let (_, _, mut face) = sample("Hack").unwrap();
        assert!(face.mono && face.digits && !face.cjk);
        assert_eq!(face.match_rank(&search_key("Ｈ a C k")), Some(0));
        assert_eq!(face.match_rank(&search_key("sample")), Some(1));
        assert!(sample("NotoEmoji-Regular").is_none());
        face.index = u32::MAX;
        assert!(face.bytes().is_none());
        let mut tiny = Cursor::new([0u8; 16]);
        assert!(block(&mut tiny, 16, 8, 9).is_none());
        assert!(block(&mut tiny, u64::MAX, 0, MAX_TABLE + 1).is_none());
    }
}
