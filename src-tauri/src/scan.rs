//! Klasör tarama: belgeleri bulur, yeni veya değişmiş olanları okuyup dizine yazar.
//!
//! Belgeler yalnızca okunur. Tarama tek iş parçacığında sırayla yapılır, çünkü pdfium
//! iş parçacığı güvenli değildir.

use std::collections::{HashMap, HashSet};
use std::fs::Metadata;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, UNIX_EPOCH};

use walkdir::{DirEntry, WalkDir};

use crate::extract::{ExtractError, Extractor, extractor_for};
use crate::index::{DocKind, FileInfo, FileStamp, Folder, Index, IndexError};

/// İlerleme en çok bu sıklıkta bildirilir (ilk ve son bildirim her zaman yapılır).
const REPORT_EVERY: Duration = Duration::from_millis(200);

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Progress {
    /// İşlenen dosya sayısı (atlananlar dahil).
    pub done: u64,
    /// Bulunan dosya sayısı. Dosyalar sayılırken 0'dır.
    pub total: u64,
    /// İşlenenler içinde okunamayanlar (önceki taramadan kalanlar dahil).
    pub unreadable: u64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScanResult {
    pub progress: Progress,
    /// Tarama iptal bayrağı yüzünden yarıda kaldıysa `true`.
    pub cancelled: bool,
}

/// Verilen klasörleri tarar ve dizini günceller.
///
/// - Boyutu, değiştirilme zamanı ve okuyucu sürümü aynı olan dosya yeniden okunmaz.
///   Daha önce `io` veya `online_only` olanlar yeniden denenir: bunlar dosyayı
///   değiştirmeden düzelebilir.
/// - Yalnızca bulutta duran dosya açılmaz, `online_only` diye kaydedilir.
/// - Diskte artık olmayan dosyalar dizinden silinir. Erişilemeyen bir klasörün
///   (çıkarılmış USB, izin yok) altındaki kayıtlar silinmez.
/// - Yalnızca dizin hatasında `Err` döner; dosya hataları taramayı durdurmaz.
pub fn scan(
    folders: &[Folder],
    index: &mut Index,
    cancel: &AtomicBool,
    on_progress: impl FnMut(Progress),
) -> Result<ScanResult, IndexError> {
    scan_with(folders, index, cancel, on_progress, extractor_for)
}

/// Diskte bulunan ve okuyucusu olan bir dosya.
struct Found<'a> {
    folder_id: i64,
    path: String,
    kind: DocKind,
    size: u64,
    modified_ms: i64,
    /// İçeriği bu bilgisayarda değil; açmak indirme başlatır.
    online_only: bool,
    extractor: &'a dyn Extractor,
}

/// Klasörleri gezmenin sonucu.
#[derive(Default)]
struct Walk<'a> {
    files: Vec<Found<'a>>,
    /// Okunamayan klasör ve dosyalar: altlarında ne olduğu bilinmiyor.
    inaccessible: Vec<PathBuf>,
}

/// `scan` ile aynı; okuyucu seçimi parametredir, testler sahte okuyucu verebilsin diye.
fn scan_with<'a>(
    folders: &[Folder],
    index: &mut Index,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(Progress),
    find_extractor: impl Fn(&Path) -> Option<&'a dyn Extractor>,
) -> Result<ScanResult, IndexError> {
    let cancelled = || cancel.load(Ordering::Relaxed);
    let mut progress = Progress::default();
    on_progress(progress);
    // Önceki çalışmada programı çökerten dosya bu taramada yeniden okunmasın.
    index.fail_unfinished()?;

    let walk = walk_folders(folders, cancel, find_extractor);
    // Yarım gezintiden "bu dosya silinmiş" sonucu çıkarılamaz.
    if cancelled() {
        return Ok(ScanResult {
            progress,
            cancelled: true,
        });
    }

    // Anahtar yoldur: iç içe iki klasörde dosyanın kaydı hangisine ait olursa olsun bulunur.
    let mut known: HashMap<String, FileStamp> = HashMap::new();
    for folder in folders {
        for stamp in index.file_stamps(folder.id)? {
            known.insert(stamp.path.clone(), stamp);
        }
    }
    remove_missing(index, &known, &walk)?;

    progress.total = walk.files.len() as u64;
    on_progress(progress);
    let mut last_report = Instant::now();

    for file in &walk.files {
        if cancelled() {
            break;
        }
        if process(index, file, known.get(&file.path))? {
            progress.unreadable += 1;
        }
        progress.done += 1;
        if last_report.elapsed() >= REPORT_EVERY {
            on_progress(progress);
            last_report = Instant::now();
        }
    }

    on_progress(progress);
    Ok(ScanResult {
        progress,
        cancelled: progress.done < progress.total,
    })
}

fn walk_folders<'a>(
    folders: &[Folder],
    cancel: &AtomicBool,
    find_extractor: impl Fn(&Path) -> Option<&'a dyn Extractor>,
) -> Walk<'a> {
    let mut walk = Walk::default();
    // İç içe eklenen klasörlerde aynı dosya iki kez sayılmasın.
    let mut seen = HashSet::new();

    for folder in folders {
        // Sembolik bağlar izlenmez (walkdir'in varsayılanı); döngüye girilmez.
        let entries = WalkDir::new(&folder.path)
            .sort_by_file_name()
            .into_iter()
            // `filter_entry` bir klasörü elerse içine de girilmez.
            .filter_entry(|entry| !is_skipped(entry));

        for entry in entries {
            if cancel.load(Ordering::Relaxed) {
                return walk;
            }
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    let path = error.path().unwrap_or(Path::new(&folder.path));
                    walk.inaccessible.push(path.to_path_buf());
                    continue;
                }
            };
            if !entry.file_type().is_file() {
                continue;
            }
            let Some(extractor) = find_extractor(entry.path()) else {
                continue;
            };
            let (Some(path), Some(kind)) = (entry.path().to_str(), doc_kind(entry.path())) else {
                continue; // UTF-8 olmayan yol
            };
            let Ok(metadata) = entry.metadata() else {
                walk.inaccessible.push(entry.path().to_path_buf());
                continue;
            };
            if seen.insert(path.to_string()) {
                walk.files.push(Found {
                    folder_id: folder.id,
                    path: path.to_string(),
                    kind,
                    size: metadata.len(),
                    modified_ms: modified_ms(&metadata),
                    online_only: is_online_only(&metadata),
                    extractor,
                });
            }
        }
    }
    walk
}

/// Gizli klasör ve dosyalar ile Word'ün `~$` geçici dosyaları atlanır.
fn is_skipped(entry: &DirEntry) -> bool {
    // Kullanıcının kendi seçtiği klasör (derinlik 0) gizli olsa da taranır.
    if entry.depth() == 0 {
        return false;
    }
    let name = entry.file_name().to_string_lossy();
    name.starts_with('.') || name.starts_with("~$") || has_hidden_attribute(entry)
}

/// Windows'ta gizlilik adla değil dosya özniteliğiyle belirtilir (örneğin AppData).
#[cfg(windows)]
fn has_hidden_attribute(entry: &DirEntry) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
    entry.file_type().is_dir()
        && entry
            .metadata()
            .is_ok_and(|m| m.file_attributes() & FILE_ATTRIBUTE_HIDDEN != 0)
}

#[cfg(not(windows))]
fn has_hidden_attribute(_entry: &DirEntry) -> bool {
    false
}

// Yalnızca bulutta duran dosyalar (OneDrive "Dosya İsteğe Bağlı", iCloud "Mac depolamasını
// en iyi duruma getir"). Karar yalnızca dosya bilgisinden verilir; dosya açılmaz.

/// Windows. Değerler: Microsoft, "File Attribute Constants",
/// https://learn.microsoft.com/en-us/windows/win32/fileio/file-attribute-constants
#[cfg(windows)]
fn is_online_only(metadata: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    windows_online_only(metadata.file_attributes())
}

/// macOS. Bayrak: Apple XNU kaynağı, `bsd/sys/stat.h` (`SF_DATALESS`),
/// https://github.com/apple-oss-distributions/xnu/blob/main/bsd/sys/stat.h
#[cfg(target_os = "macos")]
fn is_online_only(metadata: &Metadata) -> bool {
    use std::os::macos::fs::MetadataExt;
    macos_online_only(metadata.st_flags())
}

/// Linux'ta ortak bir işaret yoktur.
#[cfg(not(any(windows, target_os = "macos")))]
fn is_online_only(_metadata: &Metadata) -> bool {
    false
}

// `test`: karar işlevleri testlerde her platformda derlenir.
#[cfg(any(windows, test))]
fn windows_online_only(attributes: u32) -> bool {
    const FILE_ATTRIBUTE_OFFLINE: u32 = 0x0000_1000;
    const FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;
    attributes & (FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS) != 0
}

#[cfg(any(target_os = "macos", test))]
fn macos_online_only(flags: u32) -> bool {
    const SF_DATALESS: u32 = 0x4000_0000;
    flags & SF_DATALESS != 0
}

fn doc_kind(path: &Path) -> Option<DocKind> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "docx" => Some(DocKind::Docx),
        "pdf" => Some(DocKind::Pdf),
        "udf" => Some(DocKind::Udf),
        _ => None,
    }
}

fn modified_ms(metadata: &Metadata) -> i64 {
    // Zamanı okunamayan (ya da 1970 öncesi) dosyada 0; boyut yine karşılaştırılır.
    metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_millis() as i64)
}

fn remove_missing(
    index: &Index,
    known: &HashMap<String, FileStamp>,
    walk: &Walk,
) -> Result<(), IndexError> {
    let on_disk: HashSet<&str> = walk.files.iter().map(|f| f.path.as_str()).collect();
    for stamp in known.values() {
        // `Path::starts_with` ad ad karşılaştırır: "/a/bc", "/a/b" altında sayılmaz.
        let unknown = walk
            .inaccessible
            .iter()
            .any(|dir| Path::new(&stamp.path).starts_with(dir));
        if !unknown && !on_disk.contains(stamp.path.as_str()) {
            index.remove_file(stamp.id)?;
        }
    }
    Ok(())
}

/// Gerekiyorsa dosyayı okuyup dizine yazar. Dosya okunamayanlardaysa `true` döner.
fn process(index: &mut Index, file: &Found, known: Option<&FileStamp>) -> Result<bool, IndexError> {
    let version = file.extractor.version();
    if let Some(stamp) = known {
        let unchanged = stamp.size == file.size
            && stamp.modified_ms == file.modified_ms
            && stamp.extractor_version == version;
        // İzin sorunu da indirme de dosyanın boyutunu ve tarihini değiştirmeden çözülebilir.
        let retry = matches!(
            stamp.unreadable_reason.as_deref(),
            Some("io" | "online_only")
        );
        if unchanged && !retry {
            return Ok(stamp.unreadable_reason.is_some());
        }
    }

    // Açılmadan kaydedilir. Daha önce okunmuş ve değişmemiş dosya buraya gelmez:
    // metni dizinde kalır, aranmaya devam eder.
    if file.online_only {
        index.save_unreadable(&file_info(file, version), ExtractError::OnlineOnly)?;
        return Ok(true);
    }

    let path = Path::new(&file.path);
    let info = file_info(file, version);
    // pdfium (C++) çökerse program kapanır ve panik gibi yakalanamaz. İşaret o zaman
    // kalır, sonraki tarama bu dosyayı atlar.
    index.mark_reading(&info)?;
    // Bir belgedeki okuyucu hatası (panik) bütün taramayı düşürmesin.
    // `AssertUnwindSafe`: panikten sonra yarım kalmış bir veri kullanmadığımızı söyler.
    let result = catch_unwind(AssertUnwindSafe(|| file.extractor.extract(path)))
        .unwrap_or(Err(ExtractError::Corrupt));
    index.unmark_reading(&file.path)?;

    match result {
        Ok(pages) => {
            index.save_pages(&info, &pages)?;
            Ok(false)
        }
        Err(reason) => {
            // Sayımdan sonra silinmiş dosya kaydedilmez; eski kaydı sonraki taramada düşer.
            let deleted = reason == ExtractError::Io
                && std::fs::metadata(path).is_err_and(|e| e.kind() == io::ErrorKind::NotFound);
            if deleted {
                return Ok(false);
            }
            index.save_unreadable(&info, reason)?;
            Ok(true)
        }
    }
}

fn file_info<'a>(file: &'a Found, extractor_version: u32) -> FileInfo<'a> {
    FileInfo {
        folder_id: file.folder_id,
        path: &file.path,
        kind: file.kind,
        size: file.size,
        modified_ms: file.modified_ms,
        extractor_version,
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use std::fs::{self, File};
    use std::time::SystemTime;

    use tempfile::TempDir;

    use super::*;
    use crate::extract::{Page, PageKind, init_pdfium};

    /// Dosyanın içeriğine göre davranan sahte okuyucu; hangi dosyaların okunduğunu tutar.
    #[derive(Default)]
    struct Fake {
        version: u32,
        read: RefCell<Vec<String>>,
    }

    impl Extractor for Fake {
        fn version(&self) -> u32 {
            self.version
        }

        fn extract(&self, path: &Path) -> Result<Vec<Page>, ExtractError> {
            let name = path.file_name().unwrap().to_str().unwrap();
            self.read.borrow_mut().push(name.to_string());
            match fs::read_to_string(path)?.as_str() {
                "panik" => panic!("sahte okuyucu paniği"),
                "io" => Err(ExtractError::Io),
                text => Ok(vec![Page {
                    number: 1,
                    kind: PageKind::Paragraph,
                    text: text.to_string(),
                }]),
            }
        }
    }

    impl Fake {
        /// Tarar ve bu taramada okunan dosyaların adlarını döner.
        fn scan(&self, index: &mut Index) -> (ScanResult, Vec<String>) {
            let result = scan_with(
                &index.list_folders().unwrap(),
                index,
                &AtomicBool::new(false),
                |_| {},
                |path| doc_kind(path).map(|_| self as &dyn Extractor),
            )
            .unwrap();
            let mut read = self.read.take();
            read.sort();
            (result, read)
        }
    }

    fn write(dir: &Path, name: &str, content: &str) {
        let path = dir.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn index_of(folders: &[&Path]) -> Index {
        let index = Index::open_in_memory().unwrap();
        for folder in folders {
            index.add_folder(folder.to_str().unwrap()).unwrap();
        }
        index
    }

    /// Dizindeki dosyalar: ad → okunamama nedeni.
    fn indexed(index: &Index) -> BTreeMap<String, Option<String>> {
        let mut files = BTreeMap::new();
        for folder in index.list_folders().unwrap() {
            for stamp in index.file_stamps(folder.id).unwrap() {
                let name = Path::new(&stamp.path).file_name().unwrap();
                files.insert(name.to_str().unwrap().to_string(), stamp.unreadable_reason);
            }
        }
        files
    }

    fn names(index: &Index) -> Vec<String> {
        indexed(index).into_keys().collect()
    }

    fn progress(done: u64, total: u64, unreadable: u64) -> Progress {
        Progress {
            done,
            total,
            unreadable,
        }
    }

    #[test]
    fn first_scan_takes_only_documents() {
        let dir = TempDir::new().unwrap();
        for name in [
            "a.docx",
            "B.PDF",
            "alt/c.udf",
            "not.txt",
            "uzantisiz",
            "~$a.docx",
            ".gizli.docx",
            ".gizli/d.docx",
        ] {
            write(dir.path(), name, "metin");
        }
        let mut index = index_of(&[dir.path()]);

        let (result, _) = Fake::default().scan(&mut index);

        assert_eq!(names(&index), ["B.PDF", "a.docx", "c.udf"]);
        assert_eq!(result.progress, progress(3, 3, 0));
        assert!(!result.cancelled);
        assert_eq!(index.counts().unwrap().indexed, 3);
    }

    #[cfg(unix)]
    #[test]
    fn symbolic_links_are_not_followed() {
        use std::os::unix::fs::symlink;

        let dir = TempDir::new().unwrap();
        let outside = TempDir::new().unwrap();
        write(outside.path(), "dis.docx", "metin");
        symlink(outside.path(), dir.path().join("klasor")).unwrap();
        symlink(outside.path().join("dis.docx"), dir.path().join("bag.docx")).unwrap();
        symlink(dir.path(), dir.path().join("dongu")).unwrap();
        let mut index = index_of(&[dir.path()]);

        Fake::default().scan(&mut index);

        assert!(names(&index).is_empty());
    }

    #[test]
    fn unchanged_files_are_not_read_again() {
        let dir = TempDir::new().unwrap();
        write(dir.path(), "a.docx", "metin");
        write(dir.path(), "b.docx", "metin");
        let mut index = index_of(&[dir.path()]);
        let mut fake = Fake::default();

        assert_eq!(fake.scan(&mut index).1, ["a.docx", "b.docx"]);
        let (result, read) = fake.scan(&mut index);
        assert!(read.is_empty());
        assert_eq!(result.progress, progress(2, 2, 0));

        // Boyut değişir.
        write(dir.path(), "a.docx", "daha uzun metin");
        assert_eq!(fake.scan(&mut index).1, ["a.docx"]);

        // Boyut aynı, yalnızca zaman değişir.
        let file = File::options()
            .write(true)
            .open(dir.path().join("b.docx"))
            .unwrap();
        file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1))
            .unwrap();
        drop(file);
        assert_eq!(fake.scan(&mut index).1, ["b.docx"]);

        // Okuyucu sürümü değişir.
        fake.version = 1;
        assert_eq!(fake.scan(&mut index).1, ["a.docx", "b.docx"]);
    }

    #[test]
    fn deleted_files_leave_the_index() {
        let dir = TempDir::new().unwrap();
        write(dir.path(), "a.docx", "metin");
        write(dir.path(), "alt/b.docx", "metin");
        let mut index = index_of(&[dir.path()]);
        let fake = Fake::default();
        fake.scan(&mut index);

        fs::remove_dir_all(dir.path().join("alt")).unwrap();
        fake.scan(&mut index);

        assert_eq!(names(&index), ["a.docx"]);
    }

    #[test]
    fn records_of_an_unavailable_folder_are_kept() {
        let dir = TempDir::new().unwrap();
        let usb = dir.path().join("usb");
        write(&usb, "a.docx", "metin");
        let mut index = index_of(&[&usb]);
        let fake = Fake::default();
        fake.scan(&mut index);

        fs::rename(&usb, dir.path().join("cikarildi")).unwrap();
        let (result, _) = fake.scan(&mut index);

        assert_eq!(names(&index), ["a.docx"]);
        assert_eq!(result.progress, progress(0, 0, 0));

        // Geri takılınca dosya yeniden okunmaz.
        fs::rename(dir.path().join("cikarildi"), &usb).unwrap();
        assert!(fake.scan(&mut index).1.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn records_under_a_forbidden_subfolder_are_kept() {
        use std::os::unix::fs::PermissionsExt;

        let dir = TempDir::new().unwrap();
        write(dir.path(), "kapali/a.docx", "metin");
        write(dir.path(), "b.docx", "metin");
        let mut index = index_of(&[dir.path()]);
        let fake = Fake::default();
        fake.scan(&mut index);

        let closed = dir.path().join("kapali");
        fs::set_permissions(&closed, fs::Permissions::from_mode(0o000)).unwrap();
        fake.scan(&mut index);
        fs::set_permissions(&closed, fs::Permissions::from_mode(0o755)).unwrap();

        assert_eq!(names(&index), ["a.docx", "b.docx"]);
    }

    #[test]
    fn nested_folders_count_each_file_once() {
        let dir = TempDir::new().unwrap();
        write(dir.path(), "alt/a.docx", "metin");
        let inner = dir.path().join("alt");
        let mut index = index_of(&[dir.path(), &inner]);
        let fake = Fake::default();

        assert_eq!(fake.scan(&mut index).0.progress, progress(1, 1, 0));
        assert!(fake.scan(&mut index).1.is_empty());
        assert_eq!(names(&index), ["a.docx"]);
    }

    #[test]
    fn online_only_flags() {
        // Sıradan dosya (ARCHIVE), "her zaman bu cihazda tut" (PINNED) ve yalnızca bulutta.
        assert!(!windows_online_only(0x20));
        assert!(!windows_online_only(0x0008_0020));
        assert!(windows_online_only(0x1000));
        assert!(windows_online_only(0x0040_0020));
        assert!(!macos_online_only(0));
        assert!(!macos_online_only(0x8000)); // UF_HIDDEN
        assert!(macos_online_only(0x4000_0000));
    }

    // Testte gerçek bir bulut dosyası yaratılamaz; `process` işaretli kayıtla çağrılır.
    #[test]
    fn online_only_file_is_not_opened_and_is_read_after_download() {
        let dir = TempDir::new().unwrap();
        write(dir.path(), "a.docx", "metin");
        let mut index = index_of(&[dir.path()]);
        let folder_id = index.list_folders().unwrap()[0].id;
        let fake = Fake::default();
        let path = dir.path().join("a.docx").to_str().unwrap().to_string();
        let found = |online_only| Found {
            folder_id,
            path: path.clone(),
            kind: DocKind::Docx,
            size: 5,
            modified_ms: 1,
            online_only,
            extractor: &fake,
        };
        let mut run = |online_only| {
            let stamp = index.file_stamps(folder_id).unwrap().pop();
            let unreadable = process(&mut index, &found(online_only), stamp.as_ref()).unwrap();
            let reason = indexed(&index).remove("a.docx").unwrap();
            (unreadable, reason, fake.read.take().len())
        };

        let online = (true, Some("online_only".to_string()), 0);
        assert_eq!(run(true), online);
        assert_eq!(run(true), online);
        // İndirildi: boyut ve tarih aynı olsa da okunur.
        assert_eq!(run(false), (false, None, 1));
        // Yeniden buluta alındı ama değişmedi: eldeki metin kalır.
        assert_eq!(run(true), (false, None, 0));
    }

    #[test]
    fn panic_and_io_error_do_not_stop_the_scan() {
        let dir = TempDir::new().unwrap();
        write(dir.path(), "a.docx", "panik");
        write(dir.path(), "b.docx", "io");
        write(dir.path(), "c.docx", "metin");
        let mut index = index_of(&[dir.path()]);
        let fake = Fake::default();

        let (result, _) = fake.scan(&mut index);

        assert_eq!(result.progress, progress(3, 3, 2));
        let files = indexed(&index);
        assert_eq!(files["a.docx"].as_deref(), Some("corrupt"));
        assert_eq!(files["b.docx"].as_deref(), Some("io"));
        assert_eq!(files["c.docx"], None);

        // `io` yeniden denenir, öbürleri denenmez ama sayılır.
        let (result, read) = fake.scan(&mut index);
        assert_eq!(read, ["b.docx"]);
        assert_eq!(result.progress, progress(3, 3, 2));
    }

    /// `crashed_file_is_skipped_until_it_changes` bunu ayrı bir süreçte çalıştırır.
    #[test]
    #[ignore = "programı kapatır; yalnızca başka bir test çağırır"]
    fn crash_while_reading() {
        struct Crash;
        impl Extractor for Crash {
            fn version(&self) -> u32 {
                0
            }
            fn extract(&self, path: &Path) -> Result<Vec<Page>, ExtractError> {
                if path.ends_with("b.docx") {
                    std::process::exit(42); // pdfium çökmüş gibi: hiçbir şey toparlanmaz
                }
                Ok(Vec::new())
            }
        }
        let data = std::env::var("FOSFOR_TEST_DIZIN").unwrap();
        let mut index = Index::open(Path::new(&data)).unwrap();
        let folders = index.list_folders().unwrap();
        let find = |_: &Path| Some(&Crash as &dyn Extractor);
        let _ = scan_with(&folders, &mut index, &AtomicBool::new(false), |_| {}, find);
    }

    #[test]
    fn crashed_file_is_skipped_until_it_changes() {
        let dir = TempDir::new().unwrap();
        let data = TempDir::new().unwrap();
        for name in ["a.docx", "b.docx", "c.docx"] {
            write(dir.path(), name, "metin");
        }
        let path = data.path().join("dizin.db");
        let index = Index::open(&path).unwrap();
        index.add_folder(dir.path().to_str().unwrap()).unwrap();
        drop(index);

        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "scan::tests::crash_while_reading"])
            .env("FOSFOR_TEST_DIZIN", &path)
            .output()
            .unwrap()
            .status;
        assert_eq!(status.code(), Some(42));

        // Program yeniden açıldı: yalnızca çökerten dosya atlanır.
        let mut index = Index::open(&path).unwrap();
        let fake = Fake::default();
        let (result, read) = fake.scan(&mut index);
        assert_eq!(read, ["c.docx"]);
        assert_eq!(result.progress, progress(3, 3, 1));
        assert_eq!(indexed(&index)["b.docx"].as_deref(), Some("corrupt"));
        assert!(fake.scan(&mut index).1.is_empty());

        // Dosya değişince yeniden denenir.
        write(dir.path(), "b.docx", "düzeltilmiş metin");
        assert_eq!(fake.scan(&mut index).1, ["b.docx"]);
        assert_eq!(indexed(&index)["b.docx"], None);
    }

    #[test]
    fn cancelled_scan_stops_and_deletes_nothing() {
        let dir = TempDir::new().unwrap();
        write(dir.path(), "a.docx", "metin");
        write(dir.path(), "b.docx", "metin");
        let mut index = index_of(&[dir.path()]);
        let fake = Fake::default();
        let folders = index.list_folders().unwrap();
        let find = |_: &Path| Some(&fake as &dyn Extractor);

        // Sayım bitip toplam bildirilince iptal edilir.
        let cancel = AtomicBool::new(false);
        let result = scan_with(
            &folders,
            &mut index,
            &cancel,
            |p| cancel.store(p.total > 0, Ordering::Relaxed),
            find,
        )
        .unwrap();
        assert!(result.cancelled);
        assert_eq!(result.progress, progress(0, 2, 0));
        assert!(fake.read.borrow().is_empty());

        // Baştan iptal edilmiş tarama, silinen dosyanın kaydına dokunmaz.
        fake.scan(&mut index);
        fs::remove_file(dir.path().join("a.docx")).unwrap();
        let result = scan_with(&folders, &mut index, &AtomicBool::new(true), |_| {}, find).unwrap();
        assert!(result.cancelled);
        assert_eq!(names(&index), ["a.docx", "b.docx"]);
    }

    fn copy_fixtures(dir: &Path, names: &[&str]) {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        for name in names {
            fs::copy(fixtures.join(name), dir.join(name)).unwrap();
        }
    }

    fn scan_real(index: &mut Index, reports: &mut Vec<Progress>) {
        init_pdfium(&Path::new(env!("CARGO_MANIFEST_DIR")).join("pdfium"));
        let folders = index.list_folders().unwrap();
        scan(&folders, index, &AtomicBool::new(false), |p| {
            reports.push(p)
        })
        .unwrap();
    }

    #[test]
    fn real_documents_and_unreadable_ones() {
        let dir = TempDir::new().unwrap();
        copy_fixtures(
            dir.path(),
            &[
                "sozlesme.docx",
                "iki-sayfa.pdf",
                "dilekce.udf",
                "bozuk.docx",
                "parolali.pdf",
                "taranmis.pdf",
            ],
        );
        let mut index = index_of(&[dir.path()]);
        let mut reports = Vec::new();

        scan_real(&mut index, &mut reports);

        let files = indexed(&index);
        let reason = |name: &str| files[name].as_deref();
        assert_eq!(reason("sozlesme.docx"), None);
        assert_eq!(reason("iki-sayfa.pdf"), None);
        assert_eq!(reason("dilekce.udf"), None);
        assert_eq!(reason("bozuk.docx"), Some("corrupt"));
        assert_eq!(reason("parolali.pdf"), Some("encrypted"));
        assert_eq!(reason("taranmis.pdf"), Some("no_text"));
        assert_eq!(reports.first(), Some(&progress(0, 0, 0)));
        assert_eq!(reports.last(), Some(&progress(6, 6, 3)));
    }

    #[test]
    fn documents_are_left_exactly_as_they_were() {
        let dir = TempDir::new().unwrap();
        copy_fixtures(
            dir.path(),
            &[
                "sozlesme.docx",
                "iki-sayfa.pdf",
                "dilekce.udf",
                "bozuk.docx",
                "parolali.pdf",
            ],
        );
        // Klasörün ve içindeki her şeyin içeriği ile değiştirilme zamanı.
        let snapshot = || {
            WalkDir::new(dir.path())
                .sort_by_file_name()
                .into_iter()
                .map(|entry| {
                    let entry = entry.unwrap();
                    let modified = entry.metadata().unwrap().modified().unwrap();
                    let content = fs::read(entry.path()).ok();
                    (entry.into_path(), modified, content)
                })
                .collect::<Vec<_>>()
        };
        let before = snapshot();
        let mut index = index_of(&[dir.path()]);

        scan_real(&mut index, &mut Vec::new());
        scan_real(&mut index, &mut Vec::new());

        assert_eq!(snapshot(), before);
    }
}
