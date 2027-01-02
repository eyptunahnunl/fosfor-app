mod commands;
pub mod extract;
pub mod index;
pub mod normalize;
pub mod ocr;
pub mod ocr_queue;
pub mod scan;
pub mod scanner;
pub mod snippet;
pub mod straighten;
pub mod watcher;

use std::panic::{PanicHookInfo, set_hook};

use tauri::{Manager, RunEvent};

/// Panik mesajı belgeden bir parça içerebilir (örneğin metin bölme hatası) ve Linux'ta
/// sistem günlüğüne yazılır. Bu yüzden yalnızca kodun neresinde olduğu yazılır.
fn panic_report(info: &PanicHookInfo) -> String {
    match info.location() {
        Some(place) => format!("Beklenmeyen hata: {}:{}", place.file(), place.line()),
        None => "Beklenmeyen hata".to_string(),
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    set_hook(Box::new(|info| eprintln!("{}", panic_report(info))));
    tauri::Builder::default()
        // Dosyayı varsayılan programda açma ve klasöründe gösterme.
        .plugin(tauri_plugin_opener::init())
        // Klasör seçme penceresi.
        .plugin(tauri_plugin_dialog::init())
        // Güncelleme: GitHub Releases'teki imzalı paketi indirir ve kurar.
        .plugin(tauri_plugin_updater::Builder::new().build())
        // Güncellemeden sonra programı yeniden başlatma.
        .plugin(tauri_plugin_process::init())
        .setup(|app| {
            // Paketle gelen pdfium; `tauri dev` sırasında da aynı yere kopyalanır.
            // Klasör bulunamazsa program yine açılır; yalnızca PDF'ler okunamaz.
            if let Ok(dir) = app.path().resource_dir() {
                extract::init_pdfium(&dir.join("pdfium"));
            }
            let state = commands::AppState::open(app.handle());
            // Ekli klasörler açılışta taranır; değişmeyen dosyalar yeniden okunmaz.
            state.scan_if_folders_exist();
            app.manage(state);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::search,
            commands::preview,
            commands::open_file,
            commands::list_folders,
            commands::add_folder,
            commands::remove_folder,
            commands::scan_start,
            commands::scan_status,
            commands::list_unreadable,
            commands::recent_searches,
            commands::add_recent_search,
            commands::clear_recent_searches,
            commands::recent_files,
            commands::index_summary,
            commands::unsupported_summary,
            commands::ocr_status,
            commands::ocr_pause,
            commands::ocr_resume
        ])
        .build(tauri::generate_context!())
        .expect("Tauri uygulaması başlatılamadı")
        .run(|app, event| {
            // Pencere kapanınca veya güncelleme programı yeniden başlatınca gelir.
            if let RunEvent::Exit = event {
                app.state::<commands::AppState>().shut_down();
            }
        });
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use super::*;

    #[test]
    fn panic_report_has_no_message() {
        let (sender, reports) = channel();
        let previous = std::panic::take_hook();
        set_hook(Box::new(move |info| {
            // Aynı anda çalışan başka testlerin panikleri karışmasın.
            if std::thread::current().name() == Some("gizli-panik") {
                let _ = sender.send(panic_report(info));
            }
        }));
        let thread = std::thread::Builder::new()
            .name("gizli-panik".to_string())
            .spawn(|| panic!("belgeden bir cümle"))
            .unwrap();
        assert!(thread.join().is_err());
        set_hook(previous);

        let report = reports.recv().unwrap();
        assert!(report.contains("lib.rs"), "{report}");
        assert!(!report.contains("cümle"), "{report}");
    }
}
