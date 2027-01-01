//! PDF okuyucusu. PDF'i C++ ile yazılmış pdfium kütüphanesi çözer; kütüphane
//! derlemeye katılmaz, program açılınca yanındaki dosyadan yüklenir.

use std::path::Path;
use std::sync::{Mutex, OnceLock, PoisonError};

use pdfium_render::prelude::*;

use super::{ExtractError, Extractor, Page, PageKind};

const VERSION: u32 = 1;

/// Bir PDF'ten alınacak en çok karakter. Küçük bir PDF aynı içeriği binlerce sayfada
/// yineleyip belleği doldurabilir. On bin sayfalık gerçek bir belge bile bunun altındadır.
const MAX_TEXT_CHARS: usize = 50_000_000;

/// Program boyunca tek pdfium vardır. `OnceLock` bir kez doldurulan kutudur;
/// içindeki `None`, kütüphanenin yüklenemediğini gösterir.
///
/// DİKKAT: pdfium iş parçacığı güvenli değildir. `Mutex`, aynı anda tek bir PDF
/// okunmasını sağlar. Bu yüzden PDF'leri birden çok iş parçacığına dağıtmak
/// taramayı hızlandırmaz; docx ve UDF okuyucularında böyle bir sınır yoktur.
static PDFIUM: OnceLock<Option<Mutex<Pdfium>>> = OnceLock::new();

/// Kütüphaneyi `dir` klasöründen yükler. Program açılırken bir kez çağrılır.
/// Yüklenemezse program çalışmayı sürdürür, PDF'ler `Io` hatası verir.
pub fn init_pdfium(dir: &Path) {
    PDFIUM.get_or_init(|| load_pdfium(dir));
}

fn load_pdfium(dir: &Path) -> Option<Mutex<Pdfium>> {
    // Dosya adı platforma göre değişir: pdfium.dll, libpdfium.dylib, libpdfium.so
    let library = Pdfium::pdfium_platform_library_name_at_path(dir);
    match Pdfium::bind_to_library(library) {
        Ok(bindings) => Some(Mutex::new(Pdfium::new(bindings))),
        Err(error) => {
            eprintln!("pdfium yüklenemedi: {error}");
            None
        }
    }
}

pub struct PdfExtractor;

impl Extractor for PdfExtractor {
    fn version(&self) -> u32 {
        VERSION
    }

    fn extract(&self, path: &Path) -> Result<Vec<Page>, ExtractError> {
        // `and_then`: "hiç yüklenmedi" ile "yüklenemedi" durumlarını tek `None` yapar.
        let pdfium = PDFIUM.get().and_then(Option::as_ref);
        extract_with(pdfium, path, MAX_TEXT_CHARS)
    }
}

fn extract_with(
    pdfium: Option<&Mutex<Pdfium>>,
    path: &Path,
    max_chars: usize,
) -> Result<Vec<Page>, ExtractError> {
    let pdfium = pdfium.ok_or(ExtractError::Io)?;
    // Kilit işlev bitene kadar tutulur; belge de kilit açılmadan önce kapanır.
    // Önceki bir PDF panikle yarıda kaldıysa kilit "zehirli" sayılır. Her PDF kendi
    // belgesini açtığı için devam edilir; yoksa bütün PDF'ler okunamaz olurdu.
    let pdfium = pdfium.lock().unwrap_or_else(PoisonError::into_inner);
    let document = pdfium.load_pdf_from_file(path, None).map_err(pdf_error)?;

    let mut pages = Vec::new();
    let mut broken_page = false;
    let mut chars_left = max_chars;
    for (index, number) in (0..document.pages().len()).zip(1..) {
        match page_text(&document, index, &mut chars_left) {
            // Sınırı aşan belge, öbür okuyucularda olduğu gibi bozuk sayılır.
            Ok(None) => return Err(ExtractError::Corrupt),
            // Boş sayfa atlanır ama numarası korunur: kullanıcı PDF'te o sayfayı açar.
            Ok(Some(text)) if text.trim().is_empty() => {}
            Ok(Some(text)) => pages.push(Page {
                number,
                kind: PageKind::Page,
                text,
            }),
            // Tek bozuk sayfa yüzünden öbür sayfalar aranamaz olmasın.
            Err(_) => broken_page = true,
        }
    }

    if !pages.is_empty() {
        Ok(pages)
    } else if broken_page {
        Err(ExtractError::Corrupt)
    } else {
        Err(ExtractError::NoText)
    }
}

/// Sayfanın metni. `chars_left` sayfanın karakter sayısı kadar azalır; sayfa buna
/// sığmıyorsa metin hiç okunmaz, `None` döner.
///
/// Hazır `text().all()` kullanılmaz: o, sayfanın sol alt köşesini (0, 0) sayar ve
/// köşesi başka yerde olan sayfalarda metnin bir kısmını atar.
fn page_text(
    document: &PdfDocument,
    index: PdfPageIndex,
    chars_left: &mut usize,
) -> Result<Option<String>, PdfiumError> {
    let page = document.pages().get(index)?;
    let text = page.text()?;
    // pdfium hata olursa eksi sayı döndürür; o zaman okunacak karakter yoktur.
    let count = usize::try_from(text.len()).unwrap_or(0);
    let Some(left) = chars_left.checked_sub(count) else {
        return Ok(None);
    };
    *chars_left = left;
    let text = text
        .chars()
        .iter()
        .filter_map(|character| character.unicode_char())
        // pdfium satır sonunu "\r\n" verir, "\r" atılınca "\n" kalır. Satır sonunda
        // tireyle bölünen kelimeye U+0002 koyar: "alaca\u{2}ğı" → "alacağı".
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect();
    Ok(Some(text))
}

fn pdf_error(error: PdfiumError) -> ExtractError {
    match error {
        PdfiumError::IoError(error) => error.into(),
        PdfiumError::PdfiumLibraryInternalError(
            PdfiumInternalError::PasswordError | PdfiumInternalError::SecurityError,
        ) => ExtractError::Encrypted,
        _ => ExtractError::Corrupt,
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name)
    }

    /// Kütüphane yoksa test atlanmaz, başarısız olur.
    fn extract_fixture(name: &str) -> Result<Vec<Page>, ExtractError> {
        init_pdfium(&Path::new(env!("CARGO_MANIFEST_DIR")).join("pdfium"));
        assert!(
            matches!(PDFIUM.get(), Some(Some(_))),
            "pdfium yok; önce çalıştırın: node src-tauri/scripts/pdfium-indir.mjs"
        );
        PdfExtractor.extract(&fixture(name))
    }

    fn page(number: u32, text: &str) -> Page {
        Page {
            number,
            kind: PageKind::Page,
            text: text.to_string(),
        }
    }

    #[test]
    fn iki_sayfanin_metni() {
        assert_eq!(
            extract_fixture("iki-sayfa.pdf").unwrap(),
            [
                page(
                    1,
                    "ÖRNEK BİLİRKİŞİ RAPORU\nBirinci sayfada kiracının borcu incelenmiştir."
                ),
                page(
                    2,
                    "SONUÇ\nİkinci sayfada işçilik alacağı hesaplanmıştır.\nAğaç, çığ, ölçü ve IŞIK."
                ),
            ]
        );
    }

    #[test]
    fn bolunen_kelime_birlesir_bos_sayfa_numarayi_kaydirmaz() {
        assert_eq!(
            extract_fixture("zor-duzen.pdf").unwrap(),
            [
                page(1, "Kiracının alacağı ödenir."),
                page(3, "Üçüncü sayfa."),
            ]
        );
    }

    #[test]
    fn taranmis_pdf() {
        assert_eq!(extract_fixture("taranmis.pdf"), Err(ExtractError::NoText));
    }

    #[test]
    fn parolali_pdf() {
        assert_eq!(
            extract_fixture("parolali.pdf"),
            Err(ExtractError::Encrypted)
        );
    }

    #[test]
    fn pdf_olmayan_icerik() {
        assert_eq!(extract_fixture("bozuk.docx"), Err(ExtractError::Corrupt));
    }

    #[test]
    fn bir_pdfteki_panik_otekileri_etkilemez() {
        extract_fixture("iki-sayfa.pdf").unwrap();
        let panicked = std::thread::spawn(|| {
            let _guard = PDFIUM.get().unwrap().as_ref().unwrap().lock();
            panic!("sahte panik");
        })
        .join();
        assert!(panicked.is_err());
        assert!(extract_fixture("iki-sayfa.pdf").is_ok());
    }

    #[test]
    fn metni_siniri_asan_pdf() {
        // Sınır sayfa başına değil belgenin toplamınadır; iki sayfa 69 + 78 karakter.
        extract_fixture("iki-sayfa.pdf").unwrap();
        let pdfium = PDFIUM.get().unwrap().as_ref();
        let path = fixture("iki-sayfa.pdf");
        assert_eq!(extract_with(pdfium, &path, 100), Err(ExtractError::Corrupt));
        assert_eq!(extract_with(pdfium, &path, 200).unwrap().len(), 2);
    }

    #[test]
    fn olmayan_dosya() {
        assert_eq!(extract_fixture("yok.pdf"), Err(ExtractError::Io));
    }

    #[test]
    fn kutuphane_yuklenemezse_io_hatasi() {
        let pdfium = load_pdfium(Path::new("olmayan-klasor"));
        assert!(pdfium.is_none());
        assert_eq!(
            extract_with(pdfium.as_ref(), &fixture("iki-sayfa.pdf"), MAX_TEXT_CHARS),
            Err(ExtractError::Io)
        );
    }
}
