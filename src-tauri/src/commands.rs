//! Arayüzün çağırdığı komutlar. Sözleşme: docs/ARCHITECTURE.md, "Komut sözleşmesi".
//!
//! Hata metinleri kullanıcıya gösterilir.
//! `command(async)`: komut arka planda çalışır; yoksa uzun arama pencereyi dondurur.

use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use tauri::{AppHandle, Manager, State};
use tauri_plugin_opener::OpenerExt;

use crate::index::{DocKind, Index, SearchResult};
use crate::snippet::Snippet;

/// Tauri'nin komutlara verdiği ortak durum. Dizin açılamadıysa nedeni saklanır:
/// program yine açılır, komutlar bu hatayı döner.
pub struct AppIndex(Result<Mutex<Index>, String>);

impl AppIndex {
    pub fn open(app: &AppHandle) -> AppIndex {
        let index = app
            .path()
            .app_local_data_dir()
            .map_err(|error| format!("Uygulamanın veri klasörü bulunamadı: {error}"))
            .and_then(|dir| open_index(&dir));
        AppIndex(index.map(Mutex::new))
    }

    fn lock(&self) -> Result<MutexGuard<'_, Index>, String> {
        let index = self.0.as_ref().map_err(String::clone)?;
        index
            .lock()
            .map_err(|_| "Arama dizini kullanılamıyor. Programı yeniden başlatın.".to_string())
    }
}

fn open_index(dir: &Path) -> Result<Index, String> {
    std::fs::create_dir_all(dir)
        .map_err(|error| format!("Uygulamanın veri klasörü oluşturulamadı: {error}"))?;
    Index::open(&dir.join("dizin.db")).map_err(|error| error.to_string())
}

#[tauri::command(async)]
pub fn search(
    index: State<AppIndex>,
    query: String,
    kind: Option<DocKind>,
    limit: usize,
) -> Result<SearchResult, String> {
    index
        .lock()?
        .search(&query, kind, limit)
        .map_err(|error| error.to_string())
}

#[tauri::command(async)]
pub fn preview(
    index: State<AppIndex>,
    file_id: i64,
    query: String,
) -> Result<Vec<Snippet>, String> {
    index
        .lock()?
        .preview(file_id, &query)
        .map_err(|error| error.to_string())
}

#[tauri::command(async)]
pub fn open_file(app: AppHandle, index: State<AppIndex>, file_id: i64) -> Result<(), String> {
    // Önce yol alınır; program açılırken dizin kilitli kalmaz.
    let path = existing_path(&*index.lock()?, file_id)?;
    app.opener()
        .open_path(path, None::<&str>)
        .map_err(|error| format!("Dosya açılamadı: {error}"))
}

fn existing_path(index: &Index, file_id: i64) -> Result<String, String> {
    let path = index
        .file_path(file_id)
        .map_err(|error| error.to_string())?
        .ok_or("Dosya artık dizinde yok. Aramayı yenileyin.")?;
    if Path::new(&path).is_file() {
        Ok(path)
    } else {
        Err("Dosya bulunamadı. Taşınmış, silinmiş veya bulunduğu disk çıkarılmış olabilir.".into())
    }
}

#[cfg(test)]
mod tests {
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
        assert!(open_index(&data).is_ok());
        assert!(data.join("dizin.db").is_file());
    }

    #[test]
    fn unusable_index_gives_an_error_instead_of_a_crash() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("dizin.db"), "veritabanı değil".repeat(100)).unwrap();
        let state = AppIndex(open_index(dir.path()).map(Mutex::new));
        let error = state.lock().err().unwrap();
        assert!(error.starts_with("Arama dizini kullanılamadı"), "{error}");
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
}
