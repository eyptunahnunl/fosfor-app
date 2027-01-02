//! Belgelerin metnini çıkaran okuyucular. Her dosya türü ayrı bir modüldür.

mod csv;
mod docx;
mod office;
mod pdf;
mod plain;
mod pptx;
mod txt;
mod udf;
mod xlsx;

use std::io;
use std::path::Path;

use serde::Serialize;

pub use pdf::{PageImage, init_pdfium, pages_without_text, render_pdf_page};

/// Belgenin aranabilir bir parçası.
#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    pub place: Place,
    pub text: String,
}

/// Parçanın belgedeki yeri. Numaralar 1'den başlar. Aynı yer birden çok parçada
/// geçebilir (slaytın metni ve notu); belge sırası, parçaların listedeki sırasıdır.
///
/// Her tür yalnızca kendi alanlarını taşır. `tag = "kind"` JSON'da türü de alan yapar:
/// `{"kind": "slide", "number": 4}`. Etiketin Türkçesini arayüz yazar.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Place {
    /// PDF sayfası
    Page { number: u32 },
    /// docx veya UDF paragrafı
    Paragraph { number: u32 },
    /// Sunum slaytı
    Slide { number: u32 },
    /// Slaydın konuşmacı notu; slaytta görünmediği için ayrı gösterilir
    SlideNotes { number: u32 },
    /// Tablo veya düz metin satırı. `sheet` çalışma sayfasının adıdır; CSV ve .txt'de yoktur.
    Row { sheet: Option<String>, number: u32 },
    /// Numarasıyla değil adıyla gösterilen bölüm (e-postanın eki gibi)
    Section { name: String },
    /// Gösterilecek bir yer yok.
    None,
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
    /// Taranmış sayfalarından OCR ile de metin çıkmadı. Bunu okuyucular değil OCR kuyruğu
    /// belirler; `NoText` ise "metni yok, OCR sırası gelmedi" demektir.
    OcrFailed,
}

/// Bu `From` sayesinde `?`, `io::Error` değerini kendiliğinden `ExtractError`a çevirir.
impl From<io::Error> for ExtractError {
    fn from(error: io::Error) -> Self {
        error.kind().into()
    }
}

impl From<io::ErrorKind> for ExtractError {
    fn from(kind: io::ErrorKind) -> Self {
        match kind {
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

    /// Parçalar belge sırasıyla döner; önizleme bu sırayı korur.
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
        "pptx" => Some(&pptx::PptxExtractor),
        "xlsx" | "xlsm" => Some(&xlsx::XlsxExtractor),
        "txt" => Some(&txt::TxtExtractor),
        "csv" => Some(&csv::CsvExtractor),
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
        assert!(extractor_for(Path::new("a.pptx")).is_some());
        assert!(extractor_for(Path::new("a.xlsx")).is_some());
        assert!(extractor_for(Path::new("a.xlsm")).is_some());
        assert!(extractor_for(Path::new("a.txt")).is_some());
        assert!(extractor_for(Path::new("a.csv")).is_some());
        assert!(extractor_for(Path::new("a.log")).is_none());
        assert!(extractor_for(Path::new("docx")).is_none());
    }

    #[test]
    fn konum_jsonu_sozlesmeyle_ayni() {
        let sheet = Some("Sayfa1".to_string());
        let name = "Ek".to_string();
        let all = [
            Place::Page { number: 3 },
            Place::Paragraph { number: 9 },
            Place::Slide { number: 4 },
            Place::SlideNotes { number: 4 },
            Place::Row { sheet, number: 42 },
            Place::Row {
                sheet: None,
                number: 42,
            },
            Place::Section { name },
            Place::None,
        ];
        assert_eq!(
            serde_json::to_value(all).unwrap(),
            serde_json::json!([
                { "kind": "page", "number": 3 },
                { "kind": "paragraph", "number": 9 },
                { "kind": "slide", "number": 4 },
                { "kind": "slideNotes", "number": 4 },
                { "kind": "row", "sheet": "Sayfa1", "number": 42 },
                { "kind": "row", "sheet": null, "number": 42 },
                { "kind": "section", "name": "Ek" },
                { "kind": "none" }
            ])
        );
    }

    #[test]
    fn hata_adlari_sozlesmeyle_ayni() {
        let all = [
            ExtractError::Encrypted,
            ExtractError::Corrupt,
            ExtractError::NoText,
            ExtractError::Io,
            ExtractError::OnlineOnly,
            ExtractError::OcrFailed,
        ];
        assert_eq!(
            serde_json::to_string(&all).unwrap(),
            r#"["encrypted","corrupt","no_text","io","online_only","ocr_failed"]"#
        );
    }
}
