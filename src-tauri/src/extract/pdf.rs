//! PDF okuyucusu. PDF'i C++ ile yazılmış pdfium kütüphanesi çözer; kütüphane
//! derlemeye katılmaz, program açılınca yanındaki dosyadan yüklenir.

use std::collections::HashSet;
use std::path::Path;
use std::sync::{Mutex, OnceLock, PoisonError};

use pdfium_render::prelude::*;

use super::{ExtractError, Extractor, Page, Place};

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
                place: Place::Page { number },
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

/// Metni çıkmayan ama boş da olmayan sayfaların numaraları: OCR adayları. `with_text`
/// metni zaten bilinen sayfalardır, onlara bakılmaz. Tamamen boş sayfa aday değildir.
pub fn pages_without_text(path: &Path, with_text: &HashSet<u32>) -> Result<Vec<u32>, ExtractError> {
    let pdfium = PDFIUM.get().and_then(Option::as_ref);
    let pdfium = pdfium.ok_or(ExtractError::Io)?;
    let pdfium = pdfium.lock().unwrap_or_else(PoisonError::into_inner);
    let document = pdfium.load_pdf_from_file(path, None).map_err(pdf_error)?;

    let mut numbers = Vec::new();
    for (index, number) in (0..document.pages().len()).zip(1..) {
        if with_text.contains(&number) {
            continue;
        }
        // Bozuk sayfa atlanır; öbürleri okunabilir. Metin nesnesi burada yalnızca boşluktur.
        let drawn = document.pages().get(index).is_ok_and(|page| {
            let mut objects = page.objects().iter();
            objects.any(|object| object.object_type() != PdfPageObjectType::Text)
        });
        if drawn {
            numbers.push(number);
        }
    }
    Ok(numbers)
}

/// Gri tonlu sayfa görüntüsü: nokta başına bir bayt, 0 siyah, 255 beyaz.
pub struct PageImage {
    pub width: u32,
    pub height: u32,
    /// Gerçek çözünürlük; büyük sayfada istenenden düşüktür.
    pub dpi: u32,
    /// Satır satır, arada boşluk olmadan; `width * height` bayt.
    pub pixels: Vec<u8>,
}

/// Sayfayı görüntüye çevirir (OCR için). `number` 1'den başlar. Görüntü `max_pixels`
/// noktayı aşacaksa çözünürlük düşürülür: PDF'teki sayfa boyutu dosyayı yazana bağlıdır.
pub fn render_pdf_page(
    path: &Path,
    number: u32,
    dpi: u32,
    max_pixels: u32,
) -> Result<PageImage, ExtractError> {
    let pdfium = PDFIUM.get().and_then(Option::as_ref);
    let pdfium = pdfium.ok_or(ExtractError::Io)?;
    let pdfium = pdfium.lock().unwrap_or_else(PoisonError::into_inner);
    let document = pdfium.load_pdf_from_file(path, None).map_err(pdf_error)?;
    let index = number
        .checked_sub(1)
        .and_then(|index| PdfPageIndex::try_from(index).ok())
        .ok_or(ExtractError::Corrupt)?;
    let page = document.pages().get(index).map_err(pdf_error)?;

    // PDF ölçü birimi 1/72 inçtir.
    let (page_width, page_height) = (page.width().value, page.height().value);
    let wanted = dpi as f32 / 72.0;
    let largest = (max_pixels as f32 / (page_width * page_height)).sqrt();
    let scale = wanted.min(largest);
    let size = |points: f32| ((points * scale) as i32).max(1);
    let (width, height) = (size(page_width), size(page_height));
    // Bir kenarı aşırı uzun sayfada `max(1)` sınırı aşabilir; sayfa boyutu sayı da olmayabilir.
    if i64::from(width) * i64::from(height) > i64::from(max_pixels) {
        return Err(ExtractError::Corrupt);
    }

    // `Gray` biçiminde pdfium görüntüleri çizmiyor, sayfa bembeyaz çıkıyor. Renkli çizilir,
    // griye burada çevrilir.
    let config = PdfRenderConfig::new()
        .set_fixed_size(width, height)
        .set_format(PdfBitmapFormat::BGRx);
    let bitmap = page.render_with_config(&config).map_err(pdf_error)?;
    let (width, height) = (bitmap.width() as usize, bitmap.height() as usize);
    let bytes = bitmap.as_raw_bytes();
    // Nokta başına dört bayt: mavi, yeşil, kırmızı, boş.
    if bytes.len() != width * height * 4 {
        return Err(ExtractError::Corrupt);
    }
    let (points, _) = bytes.as_chunks::<4>();
    let pixels = points.iter().map(|p| gray(p[0], p[1], p[2])).collect();
    Ok(PageImage {
        width: width as u32,
        height: height as u32,
        dpi: (scale * 72.0) as u32,
        pixels,
    })
}

/// Gözün renklere duyarlılığına göre ağırlıklı ortalama (ITU-R BT.601); toplam 256.
fn gray(blue: u8, green: u8, red: u8) -> u8 {
    ((u32::from(blue) * 29 + u32::from(green) * 150 + u32::from(red) * 77) / 256) as u8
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
            place: Place::Page { number },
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
