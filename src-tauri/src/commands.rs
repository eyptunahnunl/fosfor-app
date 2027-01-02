//! Arayüzün çağırdığı komutlar. Sözleşme: docs/ARCHITECTURE.md, "Komut sözleşmesi".
//!
//! Hata metinleri kullanıcıya gösterilir.
//! `command(async)`: komut arka planda çalışır; yoksa uzun arama pencereyi dondurur.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_opener::OpenerExt;

use crate::index::{
    DocKind, Folder, Index, IndexSummary, RecentFile, RecentSearch, SearchResult, UnreadableFile,
    UnsupportedCount,
};
use crate::ocr::Ocr;
use crate::ocr_queue::{self, OcrStatus};
use crate::scan::{Progress, scan, scan_changes};
use crate::scanner::{ScanStatus, Scanner, Work};
use crate::snippet::PreviewSnippet;
use crate::watcher::{FolderWatcher, Timing};

/// Kapanışta süren taramanın durması için beklenen en uzun süre.
const SHUT_DOWN_WAIT: Duration = Duration::from_secs(3);

/// `index-changed` en çok bu sıklıkta yayılır.
const CHANGE_EVERY: Duration = Duration::from_secs(1);

/// Tauri'nin komutlara verdiği ortak durum. Dizin açılamadıysa nedeni saklanır:
/// program yine açılır, komutlar bu hatayı döner.
pub struct AppState(Result<Ready, String>);

struct Ready {
    /// Komutların kullandığı bağlantı. Tarama kendi bağlantısını açar, aramayı bekletmez.
    index: Mutex<Index>,
    scanner: Scanner,
    watcher: FolderWatcher,
    /// Tesseract bulundu mu?
    ocr_available: bool,
    notify_ocr: Arc<dyn Fn(OcrStatus) + Send + Sync>,
}

impl AppState {
    pub fn open(app: &AppHandle) -> AppState {
        AppState(
            app.path()
                .app_local_data_dir()
                .map_err(|error| format!("Uygulamanın veri klasörü bulunamadı: {error}"))
                .and_then(|dir| {
                    // Pencere yoksa (kapanış sırasında) bildirimler düşer, önemi yok.
                    let (progress, change, ocr_progress) = (app.clone(), app.clone(), app.clone());
                    let resources = app.path().resource_dir().ok();
                    let ocr = resources.and_then(|dir| Ocr::open(&dir.join("tesseract")));
                    Ready::open(
                        &dir,
                        Timing::default(),
                        move |status| {
                            let _ = progress.emit("scan-progress", status);
                        },
                        at_most_every(CHANGE_EVERY, move || {
                            let _ = change.emit("index-changed", ());
                        }),
                        ocr,
                        move |status| {
                            let _ = ocr_progress.emit("ocr-progress", status);
                        },
                    )
                }),
        )
    }

    fn ready(&self) -> Result<&Ready, String> {
        self.0.as_ref().map_err(String::clone)
    }

    /// Program açılırken çağrılır.
    pub fn scan_if_folders_exist(&self) {
        let started = self.ready().and_then(|ready| {
            if ready.folders()?.is_empty() {
                return Ok(());
            }
            ready.scanner.start()
        });
        if let Err(error) = started {
            eprintln!("{error}");
        }
    }

    pub fn shut_down(&self) {
        if let Ok(ready) = self.ready() {
            ready.shut_down(SHUT_DOWN_WAIT);
        }
    }
}

// Komutların Tauri gerektirmeyen kısmı; testler bunları çağırır.
impl Ready {
    fn open(
        dir: &Path,
        timing: Timing,
        notify: impl Fn(ScanStatus) + Send + Sync + 'static,
        on_change: impl Fn() + Clone + Send + Sync + 'static,
        ocr: Option<Ocr>,
        notify_ocr: impl Fn(OcrStatus) + Send + Sync + 'static,
    ) -> Result<Ready, String> {
        fs::create_dir_all(dir)
            .map_err(|error| format!("Uygulamanın veri klasörü oluşturulamadı: {error}"))?;
        make_private(dir);
        let path = dir.join("dizin.db");
        let mut index = Index::open(&path).map_err(text)?;
        index.set_on_change(on_change.clone());
        let unreadable = index.counts().map_err(text)?.unreadable;

        let ocr_available = ocr.is_some();
        let notify_ocr: Arc<dyn Fn(OcrStatus) + Send + Sync> = Arc::new(notify_ocr);
        let report_ocr = Arc::clone(&notify_ocr);
        let scanner = Scanner::new(
            unreadable,
            move |work, cancel, on_progress| {
                let mut index = Index::open(&path).map_err(text)?;
                index.set_on_change(on_change.clone());
                let folders = index.list_folders().map_err(text)?;
                match work {
                    Work::Full => {
                        let result =
                            scan(&folders, &mut index, cancel, on_progress).map_err(text)?;
                        // Yarıda kalan tarama "son tarama" sayılmaz.
                        if !result.cancelled {
                            index.set_last_scan(now_ms()).map_err(text)?;
                        }
                    }
                    Work::Changes(changes) => {
                        scan_changes(&folders, changes, &mut index, cancel).map_err(text)?;
                    }
                    Work::Scans => {
                        let Some(ocr) = &ocr else {
                            return Err("Tesseract bulunamadı.".to_string());
                        };
                        let workers = ocr_queue::worker_count();
                        ocr_queue::read_scans(&mut index, ocr, workers, cancel, |index, status| {
                            report_ocr(status);
                            if let Ok(counts) = index.counts() {
                                on_progress(Progress {
                                    unreadable: counts.unreadable,
                                    ..Progress::default()
                                });
                            }
                        })
                        .map_err(text)?;
                    }
                }
                Ok(index.counts().map_err(text)?.unreadable)
            },
            notify,
        );
        if ocr_available {
            scanner.enable_ocr();
        }
        let watcher = FolderWatcher::start(scanner.clone(), timing);
        let ready = Ready {
            index: Mutex::new(index),
            scanner,
            watcher,
            ocr_available,
            notify_ocr,
        };
        ready.watch_folders(&*ready.index()?)?;
        Ok(ready)
    }

    fn index(&self) -> Result<MutexGuard<'_, Index>, String> {
        self.index
            .lock()
            .map_err(|_| "Arama dizini kullanılamıyor. Programı yeniden başlatın.".to_string())
    }

    fn shut_down(&self, timeout: Duration) {
        self.scanner.shut_down(timeout);
        // Büyük bir dosya süre içinde bitmediyse işareti kalır. Kullanıcı programı
        // kapattı diye sağlam dosya sonraki açılışta bozuk sayılmasın.
        if let Err(error) = self.index().and_then(|i| i.forget_reading().map_err(text)) {
            eprintln!("{error}");
        }
    }

    /// İzlenen klasörleri dizindeki listeyle eşitler. Dizin kilitliyken çağrılır: aynı
    /// anda eklenen iki klasörün listeleri ters sırada gitmesin.
    fn watch_folders(&self, index: &Index) -> Result<(), String> {
        let folders = index.list_folders().map_err(text)?;
        let paths = folders.into_iter().map(|f| PathBuf::from(f.path)).collect();
        self.watcher.set_folders(paths);
        Ok(())
    }

    fn ocr_status(&self) -> Result<OcrStatus, String> {
        let reading = self.scanner.is_reading_scans();
        ocr_queue::status(&*self.index()?, self.ocr_available, reading).map_err(text)
    }

    /// Duraklatma dizine yazılır; program yeniden açılınca da sürer.
    fn pause_ocr(&self, paused: bool) -> Result<(), String> {
        self.index()?.set_ocr_paused(paused).map_err(text)?;
        if paused {
            self.scanner.interrupt_scans();
        } else {
            self.scanner.read_scans();
        }
        (self.notify_ocr)(self.ocr_status()?);
        Ok(())
    }

    fn folders(&self) -> Result<Vec<Folder>, String> {
        self.index()?.list_folders().map_err(text)
    }

    fn add_folder(&self, path: &str) -> Result<FolderInfo, String> {
        // Kilit denetimden eklemeye kadar tutulur: aynı anda gelen iki istek birbirini görür.
        let index = self.index()?;
        check_new_folder(path, &index.list_folders().map_err(text)?)?;
        let id = index.add_folder(path).map_err(text)?;
        self.watch_folders(&index)?;
        Ok(FolderInfo {
            id,
            path: path.to_string(),
            available: true,
            file_count: 0,
        })
    }

    fn remove_folder(&self, id: i64) -> Result<(), String> {
        self.scanner.while_paused(|| {
            let index = self.index()?;
            index.remove_folder(id).map_err(text)?;
            self.watch_folders(&index)?;
            // Duraklatma bitmeden bildirilir; yeniden başlayan taramanın sonucunu ezmesin.
            let unreadable = index.counts().map_err(text)?.unreadable;
            self.scanner.set_unreadable(unreadable);
            Ok(())
        })
    }
}

/// Unix zamanı, milisaniye.
fn now_ms() -> i64 {
    // Saat 1970 öncesine ayarlıysa 0 sayılır.
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |time| time.as_millis() as i64)
}

/// Dizin belgelerin metnini içerir; bilgisayardaki öbür kullanıcılar okuyamasın.
/// Ayarlanamazsa (bazı disk biçimleri izin tutmaz) program yine çalışır.
#[cfg(unix)]
fn make_private(dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
}

/// Windows'ta AppData klasörü zaten yalnızca kullanıcının kendisine açıktır.
#[cfg(not(unix))]
fn make_private(_dir: &Path) {}

/// `action`ı arka planda çağıran bir işlev döner. İlk çağrı hemen iletilir; `interval`
/// dolmadan gelenler, süre dolunca tek çağrı olur. Son değişiklik hiç kaybolmaz.
fn at_most_every(
    interval: Duration,
    action: impl Fn() + Send + 'static,
) -> impl Fn() + Clone + Send + Sync + 'static {
    // Tek yerlik kanal "bekleyen çağrı var" bayrağıdır; doluysa yenisi zaten gereksizdir.
    let (sender, calls) = sync_channel(1);
    // `calls` döngüsü, bütün göndericiler bırakılınca biter.
    thread::spawn(move || {
        for () in calls {
            action();
            thread::sleep(interval);
        }
    });
    move || {
        let _ = sender.try_send(());
    }
}

/// Hatayı kullanıcıya gösterilecek metne çevirir.
fn text(error: impl ToString) -> String {
    error.to_string()
}

/// docs/ARCHITECTURE.md içindeki `Folder` ile aynıdır.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderInfo {
    id: i64,
    path: String,
    /// Klasörün içi şu an okunabiliyor mu? (Çıkarılmış disk, izin yok)
    available: bool,
    file_count: u64,
}

impl From<Folder> for FolderInfo {
    fn from(folder: Folder) -> Self {
        FolderInfo {
            available: fs::read_dir(&folder.path).is_ok(),
            id: folder.id,
            path: folder.path,
            file_count: folder.file_count,
        }
    }
}

/// Yeni klasörün eklenip eklenemeyeceğini denetler. İç içe klasörler kabul edilmez:
/// bir dosya tek klasöre ait olduğundan, biri kaldırılınca öbürünün dosyaları da giderdi.
fn check_new_folder(path: &str, existing: &[Folder]) -> Result<(), String> {
    let new = Path::new(path);
    if !new.exists() {
        return Err("Klasör bulunamadı.".to_string());
    }
    if !new.is_dir() {
        return Err("Seçtiğiniz öğe bir klasör değil.".to_string());
    }
    let new_real = real_path(new);
    for folder in existing {
        let old = Path::new(&folder.path);
        let old_real = real_path(old);
        // Ekli klasör şu an erişilemiyorsa gerçek yolu bulunamaz; yazıldığı hâli de denenir.
        // `starts_with` ad ad karşılaştırır: "/a/bc", "/a/b" içinde sayılmaz.
        let inside = new_real.starts_with(&old_real) || new.starts_with(old);
        let covers = old_real.starts_with(&new_real) || old.starts_with(new);
        if inside && covers {
            return Err("Bu klasör zaten listede.".to_string());
        }
        if inside {
            return Err(format!(
                "Bu klasör zaten aranıyor: listedeki \"{}\" klasörünün içinde.",
                folder.path
            ));
        }
        if covers {
            return Err(format!(
                "Bu klasör, listedeki \"{}\" klasörünü kapsıyor. Önce onu kaldırın.",
                folder.path
            ));
        }
    }
    Ok(())
}

/// Sembolik bağları ve büyük/küçük harf farkını giderir. Yalnızca karşılaştırma içindir;
/// dizine kullanıcının seçtiği yol yazılır.
fn real_path(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

#[tauri::command(async)]
pub fn search(
    state: State<AppState>,
    query: String,
    kind: Option<DocKind>,
    limit: usize,
) -> Result<SearchResult, String> {
    state
        .ready()?
        .index()?
        .search(&query, kind, limit)
        .map_err(text)
}

#[tauri::command(async)]
pub fn preview(
    state: State<AppState>,
    file_id: i64,
    query: String,
) -> Result<Vec<PreviewSnippet>, String> {
    state
        .ready()?
        .index()?
        .preview(file_id, &query)
        .map_err(text)
}

#[tauri::command(async)]
pub fn open_file(app: AppHandle, state: State<AppState>, file_id: i64) -> Result<(), String> {
    // Önce yol alınır; program açılırken dizin kilitli kalmaz.
    let path = existing_path(&*state.ready()?.index()?, file_id)?;
    app.opener()
        .open_path(path, None::<&str>)
        .map_err(|error| format!("Dosya açılamadı: {error}"))?;
    // Belge açıldı; "son açılanlar"a yazılamaması kullanıcıya hata olarak gösterilmez.
    let recorded = state
        .ready()?
        .index()?
        .record_opened(file_id, now_ms())
        .map_err(text);
    if let Err(error) = recorded {
        eprintln!("{error}");
    }
    Ok(())
}

fn existing_path(index: &Index, file_id: i64) -> Result<String, String> {
    let path = index
        .file_path(file_id)
        .map_err(text)?
        .ok_or("Dosya artık dizinde yok. Aramayı yenileyin.")?;
    if Path::new(&path).is_file() {
        Ok(path)
    } else {
        Err("Dosya bulunamadı. Taşınmış, silinmiş veya bulunduğu disk çıkarılmış olabilir.".into())
    }
}

#[tauri::command(async)]
pub fn list_folders(state: State<AppState>) -> Result<Vec<FolderInfo>, String> {
    // Erişilebilirlik dizin kilidi bırakıldıktan sonra denenir; yavaş disk aramayı bekletmez.
    let folders = state.ready()?.folders()?;
    Ok(folders.into_iter().map(FolderInfo::from).collect())
}

#[tauri::command(async)]
pub fn add_folder(state: State<AppState>, path: String) -> Result<FolderInfo, String> {
    state.ready()?.add_folder(&path)
}

#[tauri::command(async)]
pub fn remove_folder(state: State<AppState>, id: i64) -> Result<(), String> {
    state.ready()?.remove_folder(id)
}

#[tauri::command(async)]
pub fn scan_start(state: State<AppState>) -> Result<(), String> {
    state.ready()?.scanner.start()
}

#[tauri::command(async)]
pub fn scan_status(state: State<AppState>) -> Result<ScanStatus, String> {
    Ok(state.ready()?.scanner.status())
}

#[tauri::command(async)]
pub fn list_unreadable(state: State<AppState>) -> Result<Vec<UnreadableFile>, String> {
    state.ready()?.index()?.list_unreadable().map_err(text)
}

#[tauri::command(async)]
pub fn recent_searches(state: State<AppState>) -> Result<Vec<RecentSearch>, String> {
    state.ready()?.index()?.recent_searches().map_err(text)
}

#[tauri::command(async)]
pub fn add_recent_search(state: State<AppState>, query: String, total: u64) -> Result<(), String> {
    state
        .ready()?
        .index()?
        .add_recent_search(&query, total)
        .map_err(text)
}

#[tauri::command(async)]
pub fn clear_recent_searches(state: State<AppState>) -> Result<(), String> {
    state
        .ready()?
        .index()?
        .clear_recent_searches()
        .map_err(text)
}

#[tauri::command(async)]
pub fn recent_files(state: State<AppState>) -> Result<Vec<RecentFile>, String> {
    state.ready()?.index()?.recent_files().map_err(text)
}

#[tauri::command(async)]
pub fn index_summary(state: State<AppState>) -> Result<IndexSummary, String> {
    state.ready()?.index()?.summary().map_err(text)
}

#[tauri::command(async)]
pub fn unsupported_summary(state: State<AppState>) -> Result<Vec<UnsupportedCount>, String> {
    state.ready()?.index()?.unsupported_summary().map_err(text)
}

#[tauri::command(async)]
pub fn ocr_status(state: State<AppState>) -> Result<OcrStatus, String> {
    state.ready()?.ocr_status()
}

#[tauri::command(async)]
pub fn ocr_pause(state: State<AppState>) -> Result<(), String> {
    state.ready()?.pause_ocr(true)
}

#[tauri::command(async)]
pub fn ocr_resume(state: State<AppState>) -> Result<(), String> {
    state.ready()?.pause_ocr(false)
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Receiver, channel};

    use super::*;
    use crate::extract::{Page, Place};
    use crate::index::FileInfo;
    use crate::scanner::ScanState;

    fn open(dir: &Path) -> Result<Ready, String> {
        Ready::open(dir, Timing::default(), |_| {}, || {}, None, |_| {})
    }

    fn add_file(index: &mut Index, path: &str) -> i64 {
        let info = FileInfo {
            folder_id: index.add_folder("/belgeler").unwrap(),
            path,
            kind: DocKind::Docx,
            size: 1,
            modified_ms: 5,
            extractor_version: 1,
        };
        let page = Page {
            place: Place::Paragraph { number: 1 },
            text: "Kira bedeli".to_string(),
        };
        index.save_pages(&info, &[page]).unwrap()
    }

    #[test]
    fn result_json_matches_the_contract() {
        let mut index = Index::open_in_memory().unwrap();
        let id = add_file(&mut index, "/belgeler/a.docx");
        let result = index.search("kira", None, 10).unwrap();
        assert_eq!(
            serde_json::to_value(result).unwrap(),
            serde_json::json!({
                "hits": [{
                    "fileId": id,
                    "path": "/belgeler/a.docx",
                    "name": "a.docx",
                    "kind": "docx",
                    "modifiedMs": 5,
                    "matchCount": 1,
                    "snippets": [{
                        "text": "Kira bedeli",
                        "highlights": [{ "start": 0, "end": 4 }],
                        "place": { "kind": "paragraph", "number": 1 },
                        "scanned": false
                    }],
                    "nameOnly": false,
                    "scanned": false
                }],
                "total": 1,
                "indexed": 1
            })
        );
    }

    #[test]
    fn home_json_matches_the_contract() {
        let mut index = Index::open_in_memory().unwrap();
        let id = add_file(&mut index, "/belgeler/a.docx");
        index.add_recent_search("kira", 1).unwrap();
        index.record_opened(id, 7).unwrap();

        assert_eq!(
            serde_json::to_value(index.recent_searches().unwrap()).unwrap(),
            serde_json::json!([{ "query": "kira", "total": 1 }])
        );
        assert_eq!(
            serde_json::to_value(index.recent_files().unwrap()).unwrap(),
            serde_json::json!([{
                "fileId": id,
                "path": "/belgeler/a.docx",
                "name": "a.docx",
                "kind": "docx",
                "openedMs": 7
            }])
        );
        assert_eq!(
            serde_json::to_value(index.summary().unwrap()).unwrap(),
            serde_json::json!({ "indexed": 1, "unreadable": 0, "lastScanMs": null })
        );
    }

    #[test]
    fn finished_scan_is_remembered() {
        let dir = tempfile::tempdir().unwrap();
        let documents = dir.path().join("belgeler");
        fs::create_dir(&documents).unwrap();
        let ready = open(&dir.path().join("veri")).unwrap();
        ready.add_folder(documents.to_str().unwrap()).unwrap();
        let before = now_ms();
        ready.scanner.start().unwrap();
        while ready.scanner.status().state != ScanState::Idle {
            thread::sleep(Duration::from_millis(10));
        }
        let finished = ready.index().unwrap().summary().unwrap().last_scan_ms;
        assert!(finished.unwrap() >= before);
    }

    #[test]
    fn index_is_created_in_a_new_folder() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("yeni/klasor");
        assert!(open(&data).is_ok());
        assert!(data.join("dizin.db").is_file());
    }

    #[cfg(unix)]
    #[test]
    fn index_folder_is_closed_to_other_users() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("veri");
        // Eski sürümün açık izinle oluşturduğu klasör de kapatılır.
        fs::create_dir(&data).unwrap();
        fs::set_permissions(&data, fs::Permissions::from_mode(0o755)).unwrap();
        open(&data).unwrap();
        let mode = fs::metadata(&data).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
    }

    #[test]
    fn unusable_index_gives_an_error_instead_of_a_crash() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("dizin.db"), "veritabanı değil".repeat(100)).unwrap();
        let state = AppState(open(dir.path()));
        let error = state.ready().err().unwrap();
        assert!(error.starts_with("Arama dizini kullanılamadı"), "{error}");
        state.scan_if_folders_exist();
        state.shut_down();
    }

    #[test]
    fn missing_files_are_reported() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.docx");
        std::fs::write(&path, "x").unwrap();
        let path = path.to_str().unwrap();
        let mut index = Index::open_in_memory().unwrap();
        let id = add_file(&mut index, path);

        assert_eq!(existing_path(&index, id).as_deref(), Ok(path));
        std::fs::remove_file(path).unwrap();
        assert!(
            existing_path(&index, id)
                .unwrap_err()
                .contains("bulunamadı")
        );
        assert!(
            existing_path(&index, 999)
                .unwrap_err()
                .contains("dizinde yok")
        );
    }

    fn folder(path: &Path) -> Folder {
        Folder {
            id: 1,
            path: path.to_str().unwrap().to_string(),
            file_count: 0,
        }
    }

    #[test]
    fn new_folder_must_exist_and_be_a_folder() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.docx");
        fs::write(&file, "x").unwrap();
        let check = |path: &Path| check_new_folder(path.to_str().unwrap(), &[]);

        assert_eq!(check(dir.path()), Ok(()));
        assert!(check(&file).unwrap_err().contains("klasör değil"));
        assert!(
            check(&dir.path().join("yok"))
                .unwrap_err()
                .contains("bulunamadı")
        );
    }

    #[test]
    fn same_and_nested_folders_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let inner = dir.path().join("ab/ic");
        let sibling = dir.path().join("abc");
        fs::create_dir_all(&inner).unwrap();
        fs::create_dir_all(&sibling).unwrap();
        let listed = [folder(&dir.path().join("ab"))];
        let check = |path: &Path| check_new_folder(path.to_str().unwrap(), &listed);

        assert!(
            check(&dir.path().join("ab"))
                .unwrap_err()
                .contains("zaten listede")
        );
        // Aynı klasörün başka yazılışı.
        assert!(
            check(&inner.join(".."))
                .unwrap_err()
                .contains("zaten listede")
        );
        assert!(check(&inner).unwrap_err().contains("içinde"));
        assert!(check(dir.path()).unwrap_err().contains("kapsıyor"));
        // Adı benzeyen komşu klasör iç içe değildir.
        assert_eq!(check(&sibling), Ok(()));
    }

    #[test]
    fn unavailable_listed_folder_is_still_compared() {
        let dir = tempfile::tempdir().unwrap();
        let listed = [folder(&dir.path().join("cikarilmis-disk"))];
        let error = check_new_folder(dir.path().to_str().unwrap(), &listed).unwrap_err();
        assert!(error.contains("kapsıyor"), "{error}");
    }

    fn wait_idle(statuses: &Receiver<ScanStatus>) -> ScanStatus {
        loop {
            let status = statuses
                .recv_timeout(Duration::from_secs(10))
                .expect("tarama bitmedi");
            if status.state == crate::scanner::ScanState::Idle {
                return status;
            }
        }
    }

    /// Uçtan uca: klasör ekle, tara, ara, kaldır.
    #[test]
    fn folders_are_scanned_searched_and_removed() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        crate::extract::init_pdfium(&root.join("pdfium"));
        let dir = tempfile::tempdir().unwrap();
        let documents = dir.path().join("belgeler");
        fs::create_dir(&documents).unwrap();
        for name in [
            "sozlesme.docx",
            "iki-sayfa.pdf",
            "dilekce.udf",
            "taranmis.pdf",
        ] {
            fs::copy(root.join("tests/fixtures").join(name), documents.join(name)).unwrap();
        }
        let (sender, statuses) = channel();
        let ready = Ready::open(
            &dir.path().join("veri"),
            Timing::default(),
            move |status| {
                let _ = sender.send(status);
            },
            || {},
            None,
            |_| {},
        )
        .unwrap();

        let path = documents.to_str().unwrap();
        let added = ready.add_folder(path).unwrap();
        assert!(ready.add_folder(path).is_err());
        ready.scanner.start().unwrap();
        let status = wait_idle(&statuses);
        assert_eq!((status.done, status.total, status.unreadable), (4, 4, 1));

        // Komutların bağlantısı, taramanın öbür bağlantıdan yazdıklarını görür.
        let found = |query: &str| {
            let index = ready.index().unwrap();
            index.search(query, None, 10).unwrap().total
        };
        assert_eq!(found("alacak"), 3);
        let unreadable = ready.index().unwrap().list_unreadable().unwrap();
        assert_eq!(
            serde_json::to_value(&unreadable).unwrap(),
            serde_json::json!([{
                "fileId": unreadable[0].file_id,
                "path": documents.join("taranmis.pdf"),
                "name": "taranmis.pdf",
                "reason": "no_text"
            }])
        );
        let info = FolderInfo::from(ready.folders().unwrap().remove(0));
        assert_eq!(
            serde_json::to_value(&info).unwrap(),
            serde_json::json!({ "id": added.id, "path": path, "available": true, "fileCount": 4 })
        );

        ready.remove_folder(added.id).unwrap();
        assert_eq!(wait_idle(&statuses).unreadable, 0);
        assert_eq!(found("alacak"), 0);
        assert!(ready.folders().unwrap().is_empty());
        assert!(documents.join("sozlesme.docx").is_file());
    }

    #[test]
    fn normal_exit_does_not_blame_the_file_being_read() {
        let dir = tempfile::tempdir().unwrap();
        let ready = open(dir.path()).unwrap();
        let index = ready.index().unwrap();
        let info = FileInfo {
            folder_id: index.add_folder("/belgeler").unwrap(),
            path: "/belgeler/buyuk.pdf",
            kind: DocKind::Pdf,
            size: 1,
            modified_ms: 5,
            extractor_version: 1,
        };
        index.mark_reading(&info).unwrap();
        drop(index);

        ready.shut_down(Duration::ZERO);

        let mut index = ready.index().unwrap();
        index.fail_unfinished().unwrap();
        assert!(index.list_unreadable().unwrap().is_empty());
    }

    /// Tarama sürerken kaldırılan klasör geri gelmez, kalan klasör taranır.
    #[test]
    fn folder_removed_during_a_scan_stays_removed() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let dir = tempfile::tempdir().unwrap();
        let (sender, statuses) = channel();
        let ready = Ready::open(
            &dir.path().join("veri"),
            Timing::default(),
            move |status| {
                let _ = sender.send(status);
            },
            || {},
            None,
            |_| {},
        )
        .unwrap();
        let mut ids = Vec::new();
        for name in ["bir", "iki"] {
            let documents = dir.path().join(name);
            fs::create_dir(&documents).unwrap();
            for i in 0..50 {
                let copy = documents.join(format!("{i}.docx"));
                fs::copy(root.join("tests/fixtures/sozlesme.docx"), copy).unwrap();
            }
            ids.push(ready.add_folder(documents.to_str().unwrap()).unwrap().id);
        }

        ready.scanner.start().unwrap();
        ready.remove_folder(ids[0]).unwrap();
        wait_idle(&statuses);

        let folders = ready.folders().unwrap();
        assert_eq!(folders.len(), 1);
        assert_eq!((folders[0].id, folders[0].file_count), (ids[1], 50));
    }

    #[test]
    fn calls_are_merged_but_the_last_one_is_not_lost() {
        let (sender, calls) = channel();
        let call = at_most_every(Duration::from_millis(100), move || {
            let _ = sender.send(());
        });
        for _ in 0..1000 {
            call();
        }
        // İlki hemen, kalanların hepsi yerine bir tane (en çok iki: biri araya denk gelebilir).
        drop(call);
        let count = calls.iter().count();
        assert!((1..=3).contains(&count), "{count}");

        let (sender, calls) = channel();
        let call = at_most_every(Duration::from_millis(100), move || {
            let _ = sender.send(());
        });
        call();
        calls.recv_timeout(Duration::from_secs(10)).unwrap();
        call(); // süre dolmadan gelen çağrı da sonunda iletilir
        calls.recv_timeout(Duration::from_secs(10)).unwrap();
    }

    /// Koşul sağlanana kadar bekler; bildirimlerin gecikmesi platforma göre değişir.
    fn wait_until(what: &str, condition: impl Fn() -> bool) {
        let start = std::time::Instant::now();
        while !condition() {
            assert!(start.elapsed() < Duration::from_secs(30), "olmadı: {what}");
            thread::sleep(Duration::from_millis(20));
        }
    }

    /// Gerçek klasör ve gerçek bildirimlerle: kimse tarama istemeden dizin güncellenir.
    #[test]
    fn folder_changes_reach_the_index_by_themselves() {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        let dir = tempfile::tempdir().unwrap();
        let documents = dir.path().join("belgeler");
        fs::create_dir(&documents).unwrap();
        let copy = |from: &str, to: &str| {
            let content = fs::read(fixtures.join(from)).unwrap();
            fs::write(documents.join(to), content).unwrap();
        };
        let (status_sender, statuses) = channel();
        let (change_sender, changes) = channel();
        let change_sender = std::sync::Arc::new(Mutex::new(change_sender));
        let timing = Timing {
            quiet: Duration::from_millis(200),
            check: Duration::from_millis(200),
            full: Duration::from_secs(3600), // yedek tarama işi üstlenmesin
        };
        let ready = Ready::open(
            &dir.path().join("veri"),
            timing,
            move |status| {
                let _ = status_sender.send(status);
            },
            move || {
                let _ = change_sender.lock().unwrap().send(());
            },
            None,
            |_| {},
        )
        .unwrap();
        // Dosya yolu (klasöre göre) → okunamama nedeni.
        let files = || {
            let index = ready.index().unwrap();
            let mut files = Vec::new();
            for folder in index.list_folders().unwrap() {
                for stamp in index.file_stamps(folder.id).unwrap() {
                    let path = Path::new(&stamp.path).strip_prefix(&folder.path).unwrap();
                    let name = path.to_str().unwrap().replace('\\', "/");
                    files.push((name, stamp.unreadable_reason));
                }
            }
            files.sort();
            files
        };
        let is = |expected: &[(&str, Option<&str>)]| {
            files()
                .iter()
                .map(|(name, reason)| (name.as_str(), reason.as_deref()))
                .eq(expected.iter().copied())
        };

        // Klasör eklenince içi bir kez taranır; buradan sonrası yalnızca bildirimlerledir.
        copy("sozlesme.docx", "ilk.docx");
        let id = ready.add_folder(documents.to_str().unwrap()).unwrap().id;
        wait_until("ekli klasör", || is(&[("ilk.docx", None)]));

        // Ekleme; adda Türkçe harfler.
        fs::write(documents.join("çığ şöü.docx"), "bozuk").unwrap();
        wait_until("ekleme", || {
            is(&[("ilk.docx", None), ("çığ şöü.docx", Some("corrupt"))])
        });
        // Değiştirme.
        copy("sozlesme.docx", "çığ şöü.docx");
        wait_until("değiştirme", || {
            is(&[("ilk.docx", None), ("çığ şöü.docx", None)])
        });
        // Silme.
        fs::remove_file(documents.join("çığ şöü.docx")).unwrap();
        wait_until("silme", || is(&[("ilk.docx", None)]));
        // Yeni klasöre taşıma, sonra klasörün adını değiştirme.
        fs::create_dir(documents.join("dava")).unwrap();
        fs::rename(documents.join("ilk.docx"), documents.join("dava/a.docx")).unwrap();
        wait_until("taşıma", || is(&[("dava/a.docx", None)]));
        fs::rename(documents.join("dava"), documents.join("biten")).unwrap();
        wait_until("klasör taşıma", || is(&[("biten/a.docx", None)]));

        assert!(changes.try_iter().count() >= 5);
        // Arayüz hiç "taranıyor" görmedi; okunamayan sayısı 0 → 1 → 0 değişti.
        let seen: Vec<_> = statuses.try_iter().collect();
        assert!(
            seen.iter()
                .all(|s| s.state == crate::scanner::ScanState::Idle)
        );
        assert_eq!(
            seen.iter().map(|s| s.unreadable).collect::<Vec<_>>(),
            [1, 0]
        );

        // Klasör gidip gelince (çıkarılan disk) kayıtlar kalır ve izleme sürer.
        let away = dir.path().join("baska-yer");
        fs::rename(&documents, &away).unwrap();
        copy_into(&fixtures, &away, "yokken.docx");
        wait_until("yokluğun fark edilmesi", || {
            ready.watcher.count_watched() == 0
        });
        assert!(is(&[("biten/a.docx", None)]));
        fs::rename(&away, &documents).unwrap();
        wait_until("geri gelen klasör", || {
            is(&[("biten/a.docx", None), ("yokken.docx", None)])
        });
        fs::remove_file(documents.join("yokken.docx")).unwrap();
        wait_until("yeniden izleme", || is(&[("biten/a.docx", None)]));

        // Klasör kaldırılınca izleme durur.
        ready.remove_folder(id).unwrap();
        assert_eq!(ready.watcher.count_watched(), 0);
        copy("sozlesme.docx", "sonradan.docx");
        let other = dir.path().join("obur");
        fs::create_dir(&other).unwrap();
        copy_into(&fixtures, &other, "b.docx");
        ready.add_folder(other.to_str().unwrap()).unwrap();
        wait_until("öbür klasör", || is(&[("b.docx", None)]));
    }

    fn copy_into(fixtures: &Path, dir: &Path, name: &str) {
        let content = fs::read(fixtures.join("sozlesme.docx")).unwrap();
        fs::write(dir.join(name), content).unwrap();
    }

    /// Gerçek programdaki akış: tarama biter, taranmış belge arka planda okunur.
    #[test]
    fn scanned_documents_are_read_after_the_scan() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        crate::extract::init_pdfium(&root.join("pdfium"));
        let dir = tempfile::tempdir().unwrap();
        let documents = dir.path().join("belgeler");
        fs::create_dir(&documents).unwrap();
        for name in ["temiz.pdf", "karma.pdf"] {
            fs::copy(
                root.join("tests/fixtures/ocr").join(name),
                documents.join(name),
            )
            .unwrap();
        }
        let (sender, statuses) = channel();
        let open = |ocr| {
            let sender = sender.clone();
            Ready::open(
                &dir.path().join("veri"),
                Timing::default(),
                |_| {},
                || {},
                ocr,
                move |status| {
                    let _ = sender.send(status);
                },
            )
            .unwrap()
        };

        // Tesseract yoksa program OCR'sız çalışır.
        let ready = open(None);
        ready.add_folder(documents.to_str().unwrap()).unwrap();
        ready.scanner.start().unwrap();
        wait_until("tarama", || {
            ready.index().unwrap().counts().unwrap().indexed == 1
        });
        let state = |ready: &Ready| ready.ocr_status().unwrap().state;
        assert_eq!(state(&ready), ocr_queue::OcrState::Unavailable);
        ready.shut_down(SHUT_DOWN_WAIT);
        drop(ready);

        // Duraklatma program kapanıp açılınca da sürer.
        let ready = open(Ocr::open(&root.join("tesseract")));
        ready.pause_ocr(true).unwrap();
        ready.scanner.start().unwrap();
        wait_until("tarama", || {
            ready.scanner.status().state == crate::scanner::ScanState::Idle
        });
        ready.shut_down(SHUT_DOWN_WAIT);
        drop(ready);
        let ready = open(Ocr::open(&root.join("tesseract")));
        assert_eq!(state(&ready), ocr_queue::OcrState::Paused);
        assert_eq!(ready.scanner.status().unreadable, 1);

        ready.pause_ocr(false).unwrap();
        wait_until("OCR", || {
            let status = ready.ocr_status().unwrap();
            status.pages_done == 3 && status.pages_waiting == 0
        });
        wait_until("okunamayan sayısı", || {
            ready.scanner.status().unreadable == 0
        });
        let found = ready.index().unwrap().search("sozlesme", None, 10).unwrap();
        assert!(found.hits[0].scanned);
        let seen: Vec<_> = statuses.try_iter().map(|status| status.state).collect();
        assert!(seen.contains(&ocr_queue::OcrState::Reading), "{seen:?}");
        assert!(seen.contains(&ocr_queue::OcrState::Paused), "{seen:?}");
    }
}
