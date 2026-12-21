//! [`typst::World`] implementation backed by a local project directory.
//!
//! Responsibilities:
//! * provides `main()` as the root entry `FileId`;
//! * serves source files (`source()`) and binary assets (`file()`) relative to `project_root`;
//! * exposes the font index (`book()`) and font bytes (`font()`);
//! * provides the current date/time for `datetime.today()`.
//!
//! Fonts combine `typst-assets` (DejaVu / Linux Libertine) with system font directories
//! (such as `/usr/share/fonts`) so layout passes via `typst::compile` can resolve common
//! document fonts while `.docx` styles declare their own font families in `styles.xml`.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Result, anyhow};
use parking_lot::Mutex;
use typst::diag::{FileError, FileResult};
use typst::foundations::{Bytes, Datetime, Duration};
use typst::syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot};
use typst::text::{Font, FontBook};
use typst::utils::LazyHash;
use typst::{Library, LibraryExt, World};

/// Single font slot (raw font bytes + face index inside `.ttc` collections).
struct FontSlot {
    bytes: Bytes,
    index: u32,
    // Lazy initialization because parsing OTF/TTF tables is expensive.
    font: once_cell::sync::OnceCell<Option<Font>>,
}

impl FontSlot {
    fn get(&self) -> Option<Font> {
        self.font
            .get_or_init(|| Font::new(self.bytes.clone(), self.index))
            .clone()
    }
}

struct FontBundle {
    book: LazyHash<FontBook>,
    slots: Vec<FontSlot>,
}

static SHARED_LIBRARY: once_cell::sync::Lazy<Arc<LazyHash<Library>>> =
    once_cell::sync::Lazy::new(|| Arc::new(LazyHash::new(Library::builder().build())));
static FONTS_WITH_SYSTEM: once_cell::sync::OnceCell<Arc<FontBundle>> =
    once_cell::sync::OnceCell::new();
static FONTS_EMBEDDED: once_cell::sync::OnceCell<Arc<FontBundle>> =
    once_cell::sync::OnceCell::new();

fn shared_fonts_in(
    cell: &once_cell::sync::OnceCell<Arc<FontBundle>>,
    load_system_fonts: bool,
    base_fonts: &mut dyn Iterator<Item = &[u8]>,
) -> Result<Arc<FontBundle>> {
    let bundle = cell.get_or_try_init(|| {
        let (book, slots) = load_fonts(load_system_fonts, base_fonts)?;
        Ok::<_, anyhow::Error>(Arc::new(FontBundle {
            book: LazyHash::new(book),
            slots,
        }))
    })?;
    Ok(Arc::clone(bundle))
}

fn shared_fonts(load_system_fonts: bool) -> Result<Arc<FontBundle>> {
    let cell = if load_system_fonts {
        &FONTS_WITH_SYSTEM
    } else {
        &FONTS_EMBEDDED
    };
    shared_fonts_in(cell, load_system_fonts, &mut typst_assets::fonts())
}

/// Cache of source files and binary bytes so `source(id)` and `file(id)` return
/// stable pointer-cached instances across `typst` evaluations.
#[derive(Default)]
struct FileCache {
    sources: HashMap<FileId, Source>,
    bytes: HashMap<FileId, Bytes>,
}

pub struct ProjectWorld {
    project_root: PathBuf,
    main_id: FileId,
    library: Arc<LazyHash<Library>>,
    fonts: Arc<FontBundle>,
    cache: Mutex<FileCache>,
    /// Extracted `#bibitem(...)` entries recorded on first read of each source file,
    /// deduplicated by key while preserving encounter order.
    bibitems: Mutex<Vec<crate::prep::RawBibItem>>,
    bibitem_keys: Mutex<std::collections::HashSet<String>>,
}

#[derive(Debug, Clone, Copy)]
pub struct WorldOptions {
    pub load_system_fonts: bool,
}

impl Default for WorldOptions {
    fn default() -> Self {
        Self {
            load_system_fonts: true,
        }
    }
}

impl ProjectWorld {
    pub fn new(project_root: &Path, entry: &Path) -> Result<Self> {
        Self::new_with_options(project_root, entry, WorldOptions::default())
    }

    pub fn new_with_options(
        project_root: &Path,
        entry: &Path,
        options: WorldOptions,
    ) -> Result<Self> {
        shared_fonts(options.load_system_fonts)
            .and_then(|fonts| Self::from_parts(project_root, entry, fonts))
    }

    #[cfg(test)]
    fn new_with_fonts(
        project_root: &Path,
        entry: &Path,
        options: WorldOptions,
        base_fonts: &mut dyn Iterator<Item = &[u8]>,
    ) -> Result<Self> {
        let (book, slots) = load_fonts(options.load_system_fonts, base_fonts)?;
        Self::from_parts(
            project_root,
            entry,
            Arc::new(FontBundle {
                book: LazyHash::new(book),
                slots,
            }),
        )
    }

    fn from_parts(project_root: &Path, entry: &Path, fonts: Arc<FontBundle>) -> Result<Self> {
        let project_root = project_root.to_path_buf();

        // Compute the `VirtualPath` relative to `project_root`.
        let vp = VirtualPath::virtualize(&project_root, entry)
            .or_else(|_| {
                let fallback = entry
                    .file_name()
                    .map(|n| n.to_string_lossy())
                    .unwrap_or_else(|| entry.to_string_lossy());
                VirtualPath::new(fallback.as_ref())
            })
            .map_err(|e| anyhow!("invalid entry path {}: {e}", entry.display()))?;
        let main_id = RootedPath::new(VirtualRoot::Project, vp).intern();

        Ok(Self {
            project_root,
            main_id,
            library: Arc::clone(&SHARED_LIBRARY),
            fonts,
            cache: Mutex::new(FileCache::default()),
            bibitems: Mutex::new(Vec::new()),
            bibitem_keys: Mutex::new(std::collections::HashSet::new()),
        })
    }

    /// Return all extracted `#bibitem("k", [body])` entries in first-seen order.
    pub fn bibitems(&self) -> Vec<crate::prep::RawBibItem> {
        self.bibitems.lock().clone()
    }

    /// Resolve a Typst `FileId` to a local filesystem path.
    fn resolve_path(&self, id: FileId) -> Result<PathBuf, FileError> {
        if matches!(id.root(), VirtualRoot::Package(_)) {
            // Remote `@preview/...` packages are unsupported in offline compilation.
            return Err(FileError::Package(typst::diag::PackageError::Other(Some(
                "пакеты @preview не поддерживаются typ2docx".into(),
            ))));
        }
        let vp = id.vpath();
        vp.realize(&self.project_root)
            .map_err(|_| FileError::AccessDenied)
    }

    fn read_bytes(&self, id: FileId) -> FileResult<Bytes> {
        if let Some(b) = self.cache.lock().bytes.get(&id) {
            return Ok(b.clone());
        }
        let path = self.resolve_path(id)?;
        let data = fs::read(&path).map_err(|e| FileError::from_io(e, &path))?;
        let bytes = Bytes::new(data);
        self.cache.lock().bytes.insert(id, bytes.clone());
        Ok(bytes)
    }
}

impl World for ProjectWorld {
    fn library(&self) -> &LazyHash<Library> {
        &self.library
    }

    fn book(&self) -> &LazyHash<FontBook> {
        &self.fonts.book
    }

    fn main(&self) -> FileId {
        self.main_id
    }

    fn source(&self, id: FileId) -> FileResult<Source> {
        if let Some(s) = self.cache.lock().sources.get(&id) {
            return Ok(s.clone());
        }
        let path = self.resolve_path(id)?;
        let raw = fs::read_to_string(&path).map_err(|e| FileError::from_io(e, &path))?;

        // Preprocess source: extract `#bibitem(...)` entries and replace `#src(...)`
        // with sentinel tokens so citation keys survive `context { ... }` evaluation.
        let prepped = crate::prep::preprocess(&raw);
        {
            let mut keys = self.bibitem_keys.lock();
            let mut all = self.bibitems.lock();
            for item in prepped.bibitems {
                if keys.insert(item.key.clone()) {
                    all.push(item);
                }
            }
        }

        let source = Source::new(id, prepped.text);
        self.cache.lock().sources.insert(id, source.clone());
        Ok(source)
    }

    fn file(&self, id: FileId) -> FileResult<Bytes> {
        self.read_bytes(id)
    }

    fn font(&self, index: usize) -> Option<Font> {
        self.fonts.slots.get(index)?.get()
    }

    fn today(&self, offset: Option<Duration>) -> Option<Datetime> {
        let hours = offset.map(|d| (d.seconds() / 3_600.0).round() as i64);
        let (year, month, day, _, _, _) = utc_now_parts(hours)?;
        Datetime::from_ymd(year, month, day)
    }
}

/// Convert Unix epoch days into proleptic Gregorian `(year, month, day)` using
/// Howard Hinnant's civil-from-days algorithm.
fn civil_from_days(days_since_epoch: i64) -> (i32, u8, u8) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);
    (year as i32, m as u8, d as u8)
}

fn utc_parts_from_unix_secs(
    unix_secs: i64,
    offset_hours: Option<i64>,
) -> Option<(i32, u8, u8, u8, u8, u8)> {
    let offset_secs = match offset_hours {
        Some(hours) if (-23..=23).contains(&hours) => hours * 3_600,
        Some(_) => return None,
        None => 0,
    };
    let shifted = unix_secs.checked_add(offset_secs)?;
    let days = shifted.div_euclid(86_400);
    let secs_of_day = shifted.rem_euclid(86_400) as u32;
    let (year, month, day) = civil_from_days(days);
    let hour = (secs_of_day / 3_600) as u8;
    let minute = ((secs_of_day % 3_600) / 60) as u8;
    let second = (secs_of_day % 60) as u8;
    Some((year, month, day, hour, minute, second))
}

/// Return current UTC (or fixed-hour offset) `(year, month, day, hour, minute, second)`.
///
/// Rejects offsets outside `-23..=23` hours.
pub(crate) fn utc_now_parts(offset_hours: Option<i64>) -> Option<(i32, u8, u8, u8, u8, u8)> {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    utc_parts_from_unix_secs(secs, offset_hours)
}

/// Build a `FontBook` and font slots from embedded `typst-assets` fonts plus OS directories.
fn load_fonts(
    load_system_fonts: bool,
    base_fonts: &mut dyn Iterator<Item = &[u8]>,
) -> Result<(FontBook, Vec<FontSlot>)> {
    let dirs = if load_system_fonts {
        system_font_dirs()
    } else {
        Vec::new()
    };
    load_fonts_from(base_fonts, &dirs)
}

fn load_fonts_from(
    base_fonts: &mut dyn Iterator<Item = &[u8]>,
    font_dirs: &[PathBuf],
) -> Result<(FontBook, Vec<FontSlot>)> {
    let mut book = FontBook::new();
    let mut slots: Vec<FontSlot> = Vec::new();

    for bytes in base_fonts {
        add_font_family(&mut book, &mut slots, bytes.to_vec());
    }
    for dir in font_dirs {
        collect_fonts_from_dir(dir, &mut book, &mut slots);
    }

    if slots.is_empty() {
        return Err(anyhow!(
            "ни один шрифт не загружен — включите feature 'fonts' у typst-assets"
        ));
    }

    Ok((book, slots))
}

/// Standard system and user font directories.
fn system_font_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![
        PathBuf::from("/usr/share/fonts"),
        PathBuf::from("/usr/local/share/fonts"),
    ];
    dirs.extend(std::env::var("HOME").iter().flat_map(|home| {
        [
            Path::new(home).join(".local/share/fonts"),
            Path::new(home).join(".fonts"),
        ]
    }));
    dirs
}

/// Recursively scan `dir` for font files and register them into `book` and `slots`.
fn collect_fonts_from_dir(dir: &Path, book: &mut FontBook, slots: &mut Vec<FontSlot>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return; // Silently skip missing or unreadable font directories.
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_fonts_from_dir(&path, book, slots);
            continue;
        }
        let is_font_file = path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| matches!(ext.to_ascii_lowercase().as_str(), "ttf" | "ttc" | "otf"));
        if !is_font_file {
            continue;
        }
        if let Ok(bytes) = fs::read(&path) {
            add_font_family(book, slots, bytes);
        }
    }
}

fn add_font_family(book: &mut FontBook, slots: &mut Vec<FontSlot>, data: Vec<u8>) {
    // `.ttc` collections can bundle multiple faces; load indices `0..` until None.
    let bytes = Bytes::new(data);
    for index in 0.. {
        let Some(font) = Font::new(bytes.clone(), index) else {
            break;
        };
        book.push(font.info().clone());
        slots.push(FontSlot {
            bytes: bytes.clone(),
            index,
            font: once_cell::sync::OnceCell::from(Some(font)),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_from_days_handles_epoch_leap_day_and_negative_days() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
        assert_eq!(civil_from_days(-719_469), (0, 2, 29));
        assert_eq!(civil_from_days(19_782), (2024, 2, 29));
    }

    #[test]
    fn utc_now_parts_rejects_out_of_range_offsets() {
        assert!(utc_now_parts(None).is_some());
        assert!(utc_now_parts(Some(3)).is_some());
        assert_eq!(utc_now_parts(Some(24)), None);
        assert_eq!(utc_now_parts(Some(-24)), None);
        assert_eq!(utc_parts_from_unix_secs(i64::MAX, Some(1)), None);
    }

    #[test]
    fn project_world_handles_paths_packages_fonts_today_and_bibitems() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let entry = tmp.path().join("main.typ");
        std::fs::write(
            &entry,
            "= Title\n\n#bibitem(\"k1\", [Acme Doc])\n#bibitem(\"k1\", [Duplicate Key])\n",
        )
        .expect("write");
        let outside = Path::new("/tmp/outside-entry.typ");

        let world = ProjectWorld::new_with_options(
            tmp.path(),
            outside,
            WorldOptions {
                load_system_fonts: false,
            },
        )
        .expect("fallback strip_prefix path");
        assert_eq!(
            world.main().vpath().get_without_slash(),
            "outside-entry.typ"
        );
        assert!(
            ProjectWorld::new_with_options(
                tmp.path(),
                Path::new(".."),
                WorldOptions {
                    load_system_fonts: false,
                },
            )
            .is_err()
        );

        let pkg_id = RootedPath::new(
            VirtualRoot::Package(typst::syntax::package::PackageSpec {
                namespace: "preview".into(),
                name: "acme".into(),
                version: typst::syntax::package::PackageVersion {
                    major: 0,
                    minor: 1,
                    patch: 0,
                },
            }),
            VirtualPath::new("lib.typ").expect("lib.typ vpath"),
        )
        .intern();
        assert!(world.source(pkg_id).is_err());
        assert!(world.file(pkg_id).is_err());

        let ok_world = ProjectWorld::new(tmp.path(), &entry).expect("world with system fonts");
        assert!(ok_world.source(ok_world.main()).is_ok());
        assert!(
            ok_world
                .source(
                    RootedPath::new(
                        VirtualRoot::Project,
                        VirtualPath::new("no_such_src.typ").expect("no_such_src vpath"),
                    )
                    .intern()
                )
                .is_err()
        );
        // Exercise cached and missing `file(id)` paths directly.
        assert!(ok_world.file(ok_world.main()).is_ok());
        assert!(ok_world.file(ok_world.main()).is_ok());
        assert!(
            ok_world
                .file(
                    RootedPath::new(
                        VirtualRoot::Project,
                        VirtualPath::new("no_such_asset.bin").expect("no_such_asset vpath"),
                    )
                    .intern()
                )
                .is_err()
        );
        assert_eq!(ok_world.bibitems().len(), 1);
        assert!(ok_world.font(0).is_some());
        assert!(ok_world.font(99_999).is_none());
        assert!(ok_world.today(None).is_some());
        assert!(
            ok_world
                .today(Some(Duration::construct(0, 0, 2, 0, 0)))
                .is_some()
        );
        assert!(
            ok_world
                .today(Some(Duration::construct(0, 0, 25, 0, 0)))
                .is_none()
        );

        // Trigger FontSlot::get() initialization closure explicitly.
        let sample_font = Bytes::new(typst_assets::fonts().next().expect("asset font").to_vec());
        let slot = FontSlot {
            bytes: sample_font.clone(),
            index: 0,
            font: once_cell::sync::OnceCell::new(),
        };
        assert!(slot.get().is_some());

        assert!(
            shared_fonts_in(
                &once_cell::sync::OnceCell::new(),
                false,
                &mut std::iter::empty(),
            )
            .is_err()
        );
        // Exercise load_fonts_from and ProjectWorld::new_with_fonts on empty and custom font dirs.
        assert!(
            ProjectWorld::new_with_fonts(
                tmp.path(),
                &entry,
                WorldOptions {
                    load_system_fonts: false,
                },
                &mut std::iter::empty(),
            )
            .is_err()
        );
        assert!(
            ProjectWorld::new_with_fonts(
                tmp.path(),
                &entry,
                WorldOptions {
                    load_system_fonts: false,
                },
                &mut std::iter::once(sample_font.as_slice()),
            )
            .is_ok()
        );
        assert!(load_fonts_from(&mut std::iter::empty(), &[]).is_err());
        let font_dir = tmp.path().join("fonts/nested");
        std::fs::create_dir_all(&font_dir).expect("mkdir");
        std::fs::write(font_dir.join("ignore.txt"), b"not a font").expect("write txt");
        std::fs::write(font_dir.join("custom.ttf"), sample_font.as_slice()).expect("write ttf");
        #[cfg(unix)]
        std::os::unix::fs::symlink("/nonexistent/broken-font.ttf", font_dir.join("broken.ttf"))
            .expect("symlink");
        let (_, custom_slots) =
            load_fonts_from(&mut std::iter::empty(), &[tmp.path().join("fonts")])
                .expect("load dir");
        assert!(!custom_slots.is_empty());
    }
}
