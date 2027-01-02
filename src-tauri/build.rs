fn main() {
    // pdfium repoda durmaz ama pakete girer; yoksa Tauri'nin hatası neyin eksik olduğunu söylemez.
    if !std::path::Path::new("pdfium/SHA256").exists() {
        panic!("pdfium yok. Önce çalıştırın: node src-tauri/scripts/pdfium-indir.mjs");
    }
    // Tesseract bir kez, yaklaşık bir dakikada kaynaktan derlenir; hazırsa betik hemen döner.
    println!("cargo::rerun-if-changed=scripts/tesseract-hazirla.mjs");
    let status = std::process::Command::new("node")
        .arg("scripts/tesseract-hazirla.mjs")
        .status();
    if !status.is_ok_and(|status| status.success()) {
        panic!("Tesseract hazırlanamadı: node src-tauri/scripts/tesseract-hazirla.mjs");
    }
    tauri_build::build()
}
