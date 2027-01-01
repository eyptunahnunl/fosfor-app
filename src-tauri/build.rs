fn main() {
    // pdfium repoda durmaz ama pakete girer; yoksa Tauri'nin hatası neyin eksik olduğunu söylemez.
    if !std::path::Path::new("pdfium/SHA256").exists() {
        panic!("pdfium yok. Önce çalıştırın: node src-tauri/scripts/pdfium-indir.mjs");
    }
    tauri_build::build()
}
