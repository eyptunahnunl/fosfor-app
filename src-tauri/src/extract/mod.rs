//! Belgelerin metnini çıkaran okuyucular. Her dosya türü ayrı bir modüldür.

mod docx;
mod pdf;
mod udf;

use std::io;
use std::path::Path;

use serde::Serialize;

pub use pdf::{PageImage, init_pdfium, render_pdf_page};

/// Belgenin aranabilir bir parçası.
#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    /// 1'den başlar.
    pub number: u32,
    pub kind: PageKind,
    pub text: String,
}

/// `Page::number` neyi sayıyor?
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PageKind {
    /// PDF sayfası
    Page,
    /// docx veya UDF paragrafı
    Paragraph,
}

/// Dosyanın okunamama nedeni. JSON karşılıkları (`no_text` gibi),
/// docs/ARCHITECTURE.md içindeki `UnreadableFile.reason` değerleridir.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtractError {
    Encrypted,
    Corrupt,
    NoText,
    Io,
    /// Yalnızca bulutta duran dosya (OneDrive, iCloud). Tarama bunu okuyuculara vermeden
    /// belirler; dosyayı açmak indirme başlatırdı.
    OnlineOnly,
}

/// Bu `From` sayesinde `?`, `io::Error` değerini kendiliğinden `ExtractError`a çevirir.
impl From<io::Error> for ExtractError {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            // Dosyaya erişildi ama içeriği beklenen biçimde değil.
            io::ErrorKind::InvalidData
            | io::ErrorKind::InvalidInput
            | io::ErrorKind::UnexpectedEof => ExtractError::Corrupt,
            _ => ExtractError::Io,
        }
    }
}

/// Bir dosya türünün okuyucusu. Dosyayı yalnızca okur, değiştirmez.
pub trait Extractor {
    /// Okuyucunun çıktısı değişince artar; o türdeki dosyalar yeniden dizinlenir.
    fn version(&self) -> u32;

    fn extract(&self, path: &Path) -> Result<Vec<Page>, ExtractError>;
}

/// Uzantıya göre okuyucu seçer. Desteklenmeyen dosyada `None` döner.
///
/// `dyn Extractor`: hangi okuyucunun döneceği çalışırken belli olur.
/// `'static`: okuyucular veri taşımaz, program boyunca yaşayan sabitlerdir.
pub fn extractor_for(path: &Path) -> Option<&'static dyn Extractor> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    match extension.as_str() {
        "docx" => Some(&docx::DocxExtractor),
        "udf" => Some(&udf::UdfExtractor),
        "pdf" => Some(&pdf::PdfExtractor),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uzantiya_gore_okuyucu_secer() {
        assert!(extractor_for(Path::new("a.docx")).is_some());
        assert!(extractor_for(Path::new("A.DOCX")).is_some());
        assert!(extractor_for(Path::new("a.udf")).is_some());
        assert!(extractor_for(Path::new("a.pdf")).is_some());
        assert!(extractor_for(Path::new("a.txt")).is_none());
        assert!(extractor_for(Path::new("docx")).is_none());
    }

    #[test]
    fn hata_adlari_sozlesmeyle_ayni() {
        let all = [
            ExtractError::Encrypted,
            ExtractError::Corrupt,
            ExtractError::NoText,
            ExtractError::Io,
            ExtractError::OnlineOnly,
        ];
        assert_eq!(
            serde_json::to_string(&all).unwrap(),
            r#"["encrypted","corrupt","no_text","io","online_only"]"#
        );
    }
}
