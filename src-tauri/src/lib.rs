pub mod extract;
pub mod index;
pub mod normalize;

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
        .run(tauri::generate_context!())
        .expect("Tauri uygulaması başlatılamadı");
}
