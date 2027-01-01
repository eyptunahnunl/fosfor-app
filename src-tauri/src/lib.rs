mod commands;
pub mod extract;
pub mod index;
pub mod normalize;
pub mod scan;
pub mod scanner;
pub mod snippet;

use tauri::{Manager, RunEvent};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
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
            commands::list_unreadable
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
