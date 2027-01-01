//! Arayüzün çağırdığı komutlar. Sözleşme: docs/ARCHITECTURE.md, "Komut sözleşmesi".
//!
//! Hata metinleri kullanıcıya gösterilir.
//! `command(async)`: komut arka planda çalışır; yoksa uzun arama pencereyi dondurur.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_opener::OpenerExt;

use crate::index::{DocKind, Folder, Index, SearchResult, UnreadableFile};
use crate::scan::scan;
use crate::scanner::{ScanStatus, Scanner};
use crate::snippet::Snippet;

/// Kapanışta süren taramanın durması için beklenen en uzun süre.
const SHUT_DOWN_WAIT: Duration = Duration::from_secs(3);

/// Tauri'nin komutlara verdiği ortak durum. Dizin açılamadıysa nedeni saklanır:
/// program yine açılır, komutlar bu hatayı döner.
pub struct AppState(Result<Ready, String>);

struct Ready {
    /// Komutların kullandığı bağlantı. Tarama kendi bağlantısını açar, aramayı bekletmez.
    index: Mutex<Index>,
    scanner: Scanner,
}

impl AppState {
    pub fn open(app: &AppHandle) -> AppState {
        AppState(
            app.path()
                .app_local_data_dir()
                .map_err(|error| format!("Uygulamanın veri klasörü bulunamadı: {error}"))
                .and_then(|dir| {
                    let app = app.clone();
                    Ready::open(&dir, move |status| {
                        // Pencere yoksa (kapanış sırasında) bildirim düşer, önemi yok.
                        let _ = app.emit("scan-progress", status);
                    })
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
        notify: impl Fn(ScanStatus) + Send + Sync + 'static,
    ) -> Result<Ready, String> {
        fs::create_dir_all(dir)
            .map_err(|error| format!("Uygulamanın veri klasörü oluşturulamadı: {error}"))?;
        make_private(dir);
        let path = dir.join("dizin.db");
        let index = Index::open(&path).map_err(text)?;
        let unreadable = index.counts().map_err(text)?.unreadable;

        let scanner = Scanner::new(
            unreadable,
            move |cancel, on_progress| {
                let mut index = Index::open(&path).map_err(text)?;
                let folders = index.list_folders().map_err(text)?;
                scan(&folders, &mut index, cancel, on_progress).map_err(text)?;
                Ok(index.counts().map_err(text)?.unreadable)
            },
            notify,
        );
        Ok(Ready {
            index: Mutex::new(index),
            scanner,
        })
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

    fn folders(&self) -> Result<Vec<Folder>, String> {
        self.index()?.list_folders().map_err(text)
    }

    fn add_folder(&self, path: &str) -> Result<FolderInfo, String> {
        // Kilit denetimden eklemeye kadar tutulur: aynı anda gelen iki istek birbirini görür.
        let index = self.index()?;
        check_new_folder(path, &index.list_folders().map_err(text)?)?;
        let id = index.add_folder(path).map_err(text)?;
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
            // Duraklatma bitmeden bildirilir; yeniden başlayan taramanın sonucunu ezmesin.
            let unreadable = index.counts().map_err(text)?.unreadable;
            self.scanner.set_unreadable(unreadable);
            Ok(())
        })
    }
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
) -> Result<Vec<Snippet>, String> {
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
        .map_err(|error| format!("Dosya açılamadı: {error}"))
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

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Receiver, channel};

    use super::*;
    use crate::extract::{Page, PageKind};
    use crate::index::FileInfo;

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
            number: 1,
            kind: PageKind::Paragraph,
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
                        "page": null,
                        "paragraph": 1
                    }],
                    "nameOnly": false
                }],
                "total": 1,
                "indexed": 1
            })
        );
    }

    #[test]
    fn index_is_created_in_a_new_folder() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("yeni/klasor");
        assert!(Ready::open(&data, |_| {}).is_ok());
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
        Ready::open(&data, |_| {}).unwrap();
        let mode = fs::metadata(&data).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
    }

    #[test]
    fn unusable_index_gives_an_error_instead_of_a_crash() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("dizin.db"), "veritabanı değil".repeat(100)).unwrap();
        let state = AppState(Ready::open(dir.path(), |_| {}));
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
        let ready = Ready::open(&dir.path().join("veri"), move |status| {
            let _ = sender.send(status);
        })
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
        let ready = Ready::open(dir.path(), |_| {}).unwrap();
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
        let ready = Ready::open(&dir.path().join("veri"), move |status| {
            let _ = sender.send(status);
        })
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
}
