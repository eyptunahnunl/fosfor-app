//! Klasör tarama: belgeleri bulur, yeni veya değişmiş olanları okuyup dizine yazar.
//!
//! Belgeler yalnızca okunur. Tarama tek iş parçacığında sırayla yapılır, çünkü pdfium
//! iş parçacığı güvenli değildir.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsStr;
use std::fs::{self, Metadata};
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

/// Gezintide aynı anda açık tutulan en çok klasör. walkdir 3'te kendiliğinden bir sınır yok;
/// çok derin bir ağaç, programın açabileceği dosya hakkını bitirirdi.
const MAX_OPEN_FOLDERS: usize = 10;

/// Henüz okuyamadığımız, ama Ayarlar'da sayısı gösterilen belge uzantıları. Hangi biçimin
/// önce destekleneceğine bakmak içindir. Okuyucusu olan dosya hiç sayılmaz; yine de bir
/// biçim desteklenince buradan silin.
const UNSUPPORTED: &[&str] = &[
    "doc", "xls", "ppt", "odt", "ods", "odp", "rtf", "eml", "msg", "eyp", "tif", "tiff", "png",
    "jpg", "jpeg",
];

/// İzlemenin bildirdiği yollar. Değer `true` ise yol bir klasör olduğunda içi de taranır
/// (yeni veya taşınmış klasör); `false` ise yalnızca yolun kendisi değişmiştir.
pub type Changes = BTreeMap<PathBuf, bool>;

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

/// Yalnızca verilen yolları dizinle eşitler; kurallar `scan` ile aynıdır. Taşıma, eski yolun
/// silinmesi ve yeni yolun eklenmesidir. Ekli bir klasörün içinde olmayan yollar atlanır.
/// İptal edilirse `false` döner; aynı değişikliklerle yeniden çağrılabilir.
pub fn scan_changes(
    folders: &[Folder],
    changes: &Changes,
    index: &mut Index,
    cancel: &AtomicBool,
) -> Result<bool, IndexError> {
    scan_changes_with(folders, changes, index, cancel, extractor_for)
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
    /// Okunmayan belgelerin (klasör, uzantı) başına sayısı. Adları ve yolları tutulmaz.
    unsupported: HashMap<(i64, &'static str), u64>,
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

    save_unsupported(folders, index, &walk)?;

    let known = known_files(folders, index)?;
    remove_missing(index, &known, &walk, |_| true)?;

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

/// Dizindeki dosyalar. Anahtar yoldur: iç içe iki klasörde dosyanın kaydı hangisine ait
/// olursa olsun bulunur.
fn known_files(
    folders: &[Folder],
    index: &Index,
) -> Result<HashMap<String, FileStamp>, IndexError> {
    let mut known = HashMap::new();
    for folder in folders {
        for stamp in index.file_stamps(folder.id)? {
            known.insert(stamp.path.clone(), stamp);
        }
    }
    Ok(known)
}

/// Okunmayan belge sayılarını yazar. Yalnızca tam gezintiden sonra çağrılır: klasör
/// izlemenin tek tek yollara bakan işleri sayımı değiştirmez.
fn save_unsupported(folders: &[Folder], index: &mut Index, walk: &Walk) -> Result<(), IndexError> {
    for folder in folders {
        // Klasörün kendisine erişilemiyorsa (çıkarılmış disk) eski sayım da kayıtlar gibi kalır.
        let root = Path::new(&folder.path);
        if walk.inaccessible.iter().any(|path| path == root) {
            continue;
        }
        let counts: Vec<(&str, u64)> = walk
            .unsupported
            .iter()
            .filter(|((folder_id, _), _)| *folder_id == folder.id)
            .map(|((_, extension), count)| (*extension, *count))
            .collect();
        index.set_unsupported(folder.id, &counts)?;
    }
    Ok(())
}

/// Uzantı sayılanlardan biriyse listedeki yazılışı.
fn unsupported_extension(path: &Path) -> Option<&'static str> {
    let extension = path.extension()?.to_str()?;
    UNSUPPORTED
        .iter()
        .copied()
        .find(|known| known.eq_ignore_ascii_case(extension))
}

/// `scan_changes` ile aynı; okuyucu seçimi parametredir.
fn scan_changes_with<'a>(
    folders: &[Folder],
    changes: &Changes,
    index: &mut Index,
    cancel: &AtomicBool,
    find_extractor: impl Fn(&Path) -> Option<&'a dyn Extractor>,
) -> Result<bool, IndexError> {
    index.fail_unfinished()?;

    // Erişilemeyen klasörün altındaki yollar "yok" görünür ama silinmiş sayılmaz.
    let available: Vec<&Folder> = folders
        .iter()
        .filter(|folder| fs::read_dir(&folder.path).is_ok())
        .collect();
    let mut walk = Walk::default();
    let mut seen = HashSet::new();
    // Durumu kesin bilinen yollar: bunların altında olup diskte bulunmayan kayıt silinir.
    let mut checked: HashSet<&Path> = HashSet::new();
    let mut affected: Vec<Folder> = Vec::new();

    for (path, deep) in changes {
        let Some(folder) = available.iter().find(|f| path.starts_with(&f.path)) else {
            continue;
        };
        match look_up(Path::new(&folder.path), path, *deep) {
            OnDisk::Unknown => continue,
            OnDisk::Nothing => {}
            OnDisk::Tree(start) => {
                walk_tree(
                    folder,
                    &start,
                    cancel,
                    &find_extractor,
                    &mut seen,
                    &mut walk,
                );
            }
        }
        if cancel.load(Ordering::Relaxed) {
            return Ok(false);
        }
        checked.insert(path);
        if !affected.iter().any(|f| f.id == folder.id) {
            affected.push(Folder::clone(folder));
        }
    }

    let known = known_files(&affected, index)?;
    remove_missing(index, &known, &walk, |path| {
        // `ancestors`: yolun kendisi, üst klasörü, onun üstü...
        path.ancestors().any(|part| checked.contains(part))
    })?;
    for file in &walk.files {
        if cancel.load(Ordering::Relaxed) {
            return Ok(false);
        }
        process(index, file, known.get(&file.path))?;
    }
    Ok(true)
}

/// Bildirilen bir yolun diskteki durumu.
enum OnDisk {
    /// Bu yoldan başlayarak gezilmeli.
    Tree(PathBuf),
    /// Burada taranacak bir şey yok: silinmiş, gizli veya sembolik bağ.
    Nothing,
    /// Bakılamadı veya bakmak gerekmiyor; kayıtlara dokunulmaz.
    Unknown,
}

fn look_up(root: &Path, path: &Path, deep: bool) -> OnDisk {
    let Ok(relative) = path.strip_prefix(root) else {
        return OnDisk::Unknown;
    };
    if has_skipped_name(relative) {
        return OnDisk::Nothing;
    }
    // Tam taramanın girmeyeceği bir klasörün içinde miyiz? Kökten aşağı doğru bakılır.
    let mut current = root.to_path_buf();
    let mut is_dir = true;
    for name in relative {
        current.push(name);
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.is_symlink() || is_hidden_dir(&metadata) => {
                return OnDisk::Nothing;
            }
            Ok(metadata) => is_dir = metadata.is_dir(),
            Err(error) => {
                return match error.kind() {
                    io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => OnDisk::Nothing,
                    _ => OnDisk::Unknown,
                };
            }
        }
    }
    if is_dir && !deep {
        return OnDisk::Unknown;
    }
    if path == root {
        return OnDisk::Tree(root.to_path_buf());
    }
    OnDisk::Tree(name_on_disk(root, path).unwrap_or_else(|| path.to_path_buf()))
}

/// Yolun diskteki yazılışı. macOS ve Windows'ta "A.docx" diye yeniden adlandırılan dosya
/// "a.docx" yoluyla da bulunur; diskteki ad kullanılmazsa iki ayrı dosya sanılırdı.
fn name_on_disk(root: &Path, path: &Path) -> Option<PathBuf> {
    let real_root = root.canonicalize().ok()?;
    let real = path.canonicalize().ok()?;
    Some(root.join(real.strip_prefix(real_root).ok()?))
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
        let start = Path::new(&folder.path);
        walk_tree(folder, start, cancel, &find_extractor, &mut seen, &mut walk);
    }
    walk
}

/// `start` klasörünü (veya dosyasını) gezip bulduklarını `walk`a ekler.
fn walk_tree<'a>(
    folder: &Folder,
    start: &Path,
    cancel: &AtomicBool,
    find_extractor: &impl Fn(&Path) -> Option<&'a dyn Extractor>,
    seen: &mut HashSet<String>,
    walk: &mut Walk<'a>,
) {
    // Sembolik bağlar izlenmez (walkdir'in varsayılanı); döngüye girilmez.
    let entries = WalkDir::new(start)
        .max_open(MAX_OPEN_FOLDERS)
        .sort_by_file_name()
        .into_iter()
        // `filter_entry` bir klasörü elerse içine de girilmez.
        .filter_entry(|entry| !is_skipped(entry));

    for entry in entries {
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                walk.inaccessible
                    .push(error.path().unwrap_or(start).to_path_buf());
                continue;
            }
        };
        if !entry.file_type().is_file() {
            continue;
        }
        let Some(extractor) = find_extractor(entry.path()) else {
            if let Some(extension) = unsupported_extension(entry.path())
                && seen.insert(entry.path().to_string_lossy().into_owned())
            {
                *walk.unsupported.entry((folder.id, extension)).or_default() += 1;
            }
            continue;
        };
        let (Some(path), Some(kind)) = (entry.path().to_str(), doc_kind(entry.path())) else {
            continue; // UTF-8 olmayan yol
        };
        // walkdir'in kendi `Metadata` türü bulut bayraklarını vermez; standart olanı gerekir.
        let Ok(metadata) = fs::symlink_metadata(entry.path()) else {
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

/// Gizli klasör ve dosyalar ile Word'ün `~$` geçici dosyaları atlanır.
fn is_skipped(entry: &DirEntry) -> bool {
    // Kullanıcının kendi seçtiği klasör (derinlik 0) gizli olsa da taranır.
    if entry.depth() == 0 {
        return false;
    }
    // `is_hidden`, Windows'ta gizli özniteliğine bakar (örneğin AppData).
    is_skipped_name(entry.file_name()) || (entry.file_type().is_dir() && entry.is_hidden())
}

fn is_skipped_name(name: &OsStr) -> bool {
    let name = name.to_string_lossy();
    name.starts_with('.') || name.starts_with("~$")
}

/// Ekli klasöre göre yazılmış yolun herhangi bir parçası adı yüzünden atlanıyor mu?
pub fn has_skipped_name(relative: &Path) -> bool {
    relative.iter().any(is_skipped_name)
}

/// Windows'ta gizlilik adla değil dosya özniteliğiyle belirtilir.
#[cfg(windows)]
fn is_hidden_dir(metadata: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
    metadata.is_dir() && metadata.file_attributes() & FILE_ATTRIBUTE_HIDDEN != 0
}

#[cfg(not(windows))]
fn is_hidden_dir(_metadata: &Metadata) -> bool {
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

pub fn doc_kind(path: &Path) -> Option<DocKind> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "docx" => Some(DocKind::Docx),
        "pdf" => Some(DocKind::Pdf),
        "udf" => Some(DocKind::Udf),
        "pptx" => Some(DocKind::Pptx),
        "xlsx" | "xlsm" => Some(DocKind::Xlsx),
        "txt" => Some(DocKind::Txt),
        "csv" => Some(DocKind::Csv),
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

/// Dosya dizine yazıldığı gibi mi duruyor ve açılabilir mi? Değişmiş dosyayı tarama, yalnızca
/// bulutta kalanı da kullanıcı indirince izleme ele alır.
pub fn is_as_indexed(path: &Path, size: u64, modified: i64) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| {
        metadata.is_file()
            && !is_online_only(&metadata)
            && metadata.len() == size
            && modified_ms(&metadata) == modified
    })
}

fn remove_missing(
    index: &Index,
    known: &HashMap<String, FileStamp>,
    walk: &Walk,
    in_scope: impl Fn(&Path) -> bool,
) -> Result<(), IndexError> {
    let on_disk: HashSet<&str> = walk.files.iter().map(|f| f.path.as_str()).collect();
    for stamp in known.values() {
        let path = Path::new(&stamp.path);
        if on_disk.contains(stamp.path.as_str()) || !in_scope(path) {
            continue;
        }
        // `Path::starts_with` ad ad karşılaştırır: "/a/bc", "/a/b" altında sayılmaz.
        let unknown = walk.inaccessible.iter().any(|dir| path.starts_with(dir));
        if !unknown {
            index.remove_file(stamp.id)?;
        }
    }
    Ok(())
}

/// Gerekiyorsa dosyayı okuyup dizine yazar. Dosya okunamayanlardaysa `true` döner.
fn process(index: &mut Index, file: &Found, known: Option<&FileStamp>) -> Result<bool, IndexError> {
    let version = file.extractor.version();
    // Değişmemiş dosya için dizinde zaten yazan neden; aynısı yeniden yazılmaz.
    let mut recorded = None;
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
        if unchanged {
            recorded = stamp.unreadable_reason.as_deref();
        }
    }

    // Açılmadan kaydedilir. Daha önce okunmuş ve değişmemiş dosya buraya gelmez:
    // metni dizinde kalır, aranmaya devam eder.
    if file.online_only {
        if recorded != Some("online_only") {
            index.save_unreadable(&file_info(file, version), ExtractError::OnlineOnly)?;
        }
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
                && fs::metadata(path).is_err_and(|e| e.kind() == io::ErrorKind::NotFound);
            if deleted {
                return Ok(false);
            }
            if !(reason == ExtractError::Io && recorded == Some("io")) {
                index.save_unreadable(&info, reason)?;
            }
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
    use std::fs::File;
    use std::time::SystemTime;

    use tempfile::TempDir;

    use super::*;
    use crate::extract::{Page, Place, init_pdfium};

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
                    place: Place::Paragraph { number: 1 },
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
            "d.pptx",
            "e.xlsx",
            "f.XLSM",
            "d.txt",
            "E.CSV",
            "not.log",
            "uzantisiz",
            "~$a.docx",
            ".gizli.docx",
            ".gizli/d.docx",
        ] {
            write(dir.path(), name, "metin");
        }
        let mut index = index_of(&[dir.path()]);

        let (result, _) = Fake::default().scan(&mut index);

        assert_eq!(
            names(&index),
            [
                "B.PDF", "E.CSV", "a.docx", "c.udf", "d.pptx", "d.txt", "e.xlsx", "f.XLSM"
            ]
        );
        assert_eq!(result.progress, progress(8, 8, 0));
        assert!(!result.cancelled);
        assert_eq!(index.counts().unwrap().indexed, 8);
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

    impl Fake {
        /// Yalnızca verilen yolları işler ve okunan dosyaların adlarını döner.
        fn scan_changes(&self, index: &mut Index, changes: &[(PathBuf, bool)]) -> Vec<String> {
            let done = scan_changes_with(
                &index.list_folders().unwrap(),
                &changes.iter().cloned().collect(),
                index,
                &AtomicBool::new(false),
                |path| doc_kind(path).map(|_| self as &dyn Extractor),
            )
            .unwrap();
            assert!(done);
            self.read.take()
        }
    }

    #[test]
    fn only_changed_paths_are_looked_at() {
        let dir = TempDir::new().unwrap();
        let path = |name: &str| dir.path().join(name);
        for name in ["a.docx", "b.docx", "alt/c.docx"] {
            write(dir.path(), name, "metin");
        }
        let mut index = index_of(&[dir.path()]);
        let fake = Fake::default();
        fake.scan(&mut index);

        write(dir.path(), "a.docx", "değişti");
        write(dir.path(), "b.docx", "bu da değişti ama bildirilmedi");
        write(dir.path(), "yeni.docx", "metin");
        write(dir.path(), "not.log", "metin");
        fs::remove_dir_all(path("alt")).unwrap();
        let changes = [
            (path("a.docx"), false),
            (path("yeni.docx"), false),
            (path("not.log"), false),
            (path("alt"), true),
            (path("hic-olmadi.docx"), true),
        ];
        assert_eq!(
            fake.scan_changes(&mut index, &changes),
            ["a.docx", "yeni.docx"]
        );
        assert_eq!(names(&index), ["a.docx", "b.docx", "yeni.docx"]);
        // Aynı bildirim yeniden gelirse dosya yeniden okunmaz.
        assert!(fake.scan_changes(&mut index, &changes).is_empty());
    }

    #[test]
    fn moved_folder_leaves_its_old_place() {
        let dir = TempDir::new().unwrap();
        write(dir.path(), "eski/a.docx", "metin");
        write(dir.path(), "eskisi/b.docx", "metin");
        let mut index = index_of(&[dir.path()]);
        let fake = Fake::default();
        fake.scan(&mut index);

        let (old, new) = (dir.path().join("eski"), dir.path().join("yeni"));
        fs::rename(&old, &new).unwrap();
        // Klasörün kendi bilgisinin değişmesi içinin taranmasını gerektirmez.
        assert!(
            fake.scan_changes(&mut index, &[(new.clone(), false)])
                .is_empty()
        );
        assert_eq!(
            fake.scan_changes(&mut index, &[(old, true), (new.clone(), true)]),
            ["a.docx"]
        );
        let folder = index.list_folders().unwrap().remove(0);
        let mut paths: Vec<_> = index
            .file_stamps(folder.id)
            .unwrap()
            .into_iter()
            .map(|stamp| PathBuf::from(stamp.path))
            .collect();
        paths.sort();
        assert_eq!(
            paths,
            [dir.path().join("eskisi/b.docx"), new.join("a.docx")]
        );
    }

    #[test]
    fn changed_paths_follow_the_same_rules_as_a_scan() {
        let dir = TempDir::new().unwrap();
        let outside = TempDir::new().unwrap();
        write(outside.path(), "dis.docx", "metin");
        let listed = dir.path().join(".ekli"); // kullanıcının seçtiği klasör gizli olabilir
        for name in ["~$a.docx", ".gizli.docx", ".gizli/b.docx", "c.docx"] {
            write(&listed, name, "metin");
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(outside.path(), listed.join("bag")).unwrap();
        let mut index = index_of(&[&listed]);

        let changes: Vec<_> = [
            "~$a.docx",
            ".gizli.docx",
            ".gizli",
            ".gizli/b.docx",
            "bag",
            "bag/dis.docx",
            "c.docx",
        ]
        .iter()
        .map(|name| (listed.join(name), true))
        .chain([(outside.path().join("dis.docx"), true)])
        .collect();
        assert_eq!(
            Fake::default().scan_changes(&mut index, &changes),
            ["c.docx"]
        );
        assert_eq!(names(&index), ["c.docx"]);
    }

    #[test]
    fn changes_under_an_unavailable_folder_delete_nothing() {
        let dir = TempDir::new().unwrap();
        let usb = dir.path().join("usb");
        write(&usb, "a.docx", "metin");
        let mut index = index_of(&[&usb]);
        let fake = Fake::default();
        fake.scan(&mut index);

        fs::rename(&usb, dir.path().join("cikarildi")).unwrap();
        fake.scan_changes(&mut index, &[(usb.join("a.docx"), true), (usb, true)]);

        assert_eq!(names(&index), ["a.docx"]);
    }

    /// Büyük/küçük harf ayırmayan disklerde (macOS, Windows) eski ad da dosyayı bulur.
    #[test]
    fn case_only_rename_does_not_leave_two_records() {
        let dir = TempDir::new().unwrap();
        write(dir.path(), "dava/a.docx", "metin");
        let mut index = index_of(&[dir.path()]);
        let fake = Fake::default();
        fake.scan(&mut index);

        let (old, new) = (dir.path().join("dava"), dir.path().join("DAVA"));
        fs::rename(&old, &new).unwrap();
        fs::rename(new.join("a.docx"), new.join("A.docx")).unwrap();
        let changes = [
            (old.join("a.docx"), true),
            (old, true),
            (new.join("A.docx"), true),
            (new, true),
        ];
        fake.scan_changes(&mut index, &changes);

        assert_eq!(names(&index), ["A.docx"]);
        assert!(fake.scan(&mut index).1.is_empty());
    }

    #[test]
    fn cancelled_changes_delete_nothing() {
        let dir = TempDir::new().unwrap();
        write(dir.path(), "a.docx", "metin");
        let mut index = index_of(&[dir.path()]);
        Fake::default().scan(&mut index);
        fs::remove_file(dir.path().join("a.docx")).unwrap();

        let changes = Changes::from([(dir.path().to_path_buf(), true)]);
        let folders = index.list_folders().unwrap();
        let done = scan_changes(&folders, &changes, &mut index, &AtomicBool::new(true)).unwrap();

        assert!(!done);
        assert_eq!(names(&index), ["a.docx"]);
    }

    /// walkdir 3, sınır verilmezse her düzey için bir klasörü açık tutar.
    #[cfg(unix)]
    #[test]
    fn very_deep_tree_does_not_run_out_of_open_files() {
        let dir = TempDir::new().unwrap();
        let deep = "k/".repeat(300) + "a.docx";
        write(dir.path(), &deep, "metin");
        let mut index = index_of(&[dir.path()]);

        Fake::default().scan(&mut index);

        assert_eq!(names(&index), ["a.docx"]);
    }

    /// Gezinti sırası: her klasörde ada göre, alt klasör kendi sırasında.
    #[test]
    fn files_are_read_in_name_order() {
        let dir = TempDir::new().unwrap();
        for name in ["c.docx", "b/z.docx", "a.docx", "b/y.docx"] {
            write(dir.path(), name, "metin");
        }
        let mut index = index_of(&[dir.path()]);
        let fake = Fake::default();
        let changes = [(dir.path().to_path_buf(), true)];
        assert_eq!(
            fake.scan_changes(&mut index, &changes),
            ["a.docx", "y.docx", "z.docx", "c.docx"]
        );
    }

    /// Bir biçim desteklenince listeden silinmesi unutulmasın.
    #[test]
    fn supported_extensions_are_not_listed_as_unsupported() {
        for extension in UNSUPPORTED {
            let path = format!("a.{extension}");
            assert!(extractor_for(Path::new(&path)).is_none(), "{extension}");
        }
    }

    #[test]
    fn unsupported_files_are_counted_by_extension() {
        let dir = TempDir::new().unwrap();
        let other = TempDir::new().unwrap();
        for name in [
            "a.doc",
            "b.DOC",
            "alt/c.xls",
            "d.docx",
            "e.exe",
            "uzantisiz",
            // Taramanın atladıkları sayılmaz.
            "~$f.doc",
            ".g.doc",
            ".gizli/h.doc",
        ] {
            write(dir.path(), name, "x");
        }
        write(other.path(), "i.doc", "x");
        let mut index = index_of(&[dir.path(), other.path()]);
        let fake = Fake::default();
        let counts = |index: &Index| -> Vec<(String, u64)> {
            let all = index.unsupported_summary().unwrap();
            all.into_iter().map(|c| (c.extension, c.count)).collect()
        };
        let expect = |list: &[(&str, u64)]| -> Vec<(String, u64)> {
            list.iter().map(|(e, c)| (e.to_string(), *c)).collect()
        };
        let run = |index: &mut Index| {
            let folders = index.list_folders().unwrap();
            let never = AtomicBool::new(false);
            scan_with(
                &folders,
                index,
                &never,
                |_| {},
                |path| doc_kind(path).map(|_| &fake as &dyn Extractor),
            )
            .unwrap();
        };

        run(&mut index);
        assert_eq!(counts(&index), expect(&[("doc", 3), ("xls", 1)]));

        // Yeniden sayılır, üst üste eklenmez. Erişilemeyen klasörün sayımı kalır.
        std::fs::remove_file(dir.path().join("a.doc")).unwrap();
        drop(other);
        run(&mut index);
        assert_eq!(counts(&index), expect(&[("doc", 2), ("xls", 1)]));

        let first = index.list_folders().unwrap()[0].id;
        index.remove_folder(first).unwrap();
        assert_eq!(counts(&index), expect(&[("doc", 1)]));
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
