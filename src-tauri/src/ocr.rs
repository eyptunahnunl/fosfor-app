//! Taranmış sayfalardaki yazıyı okur (OCR). Sayfayı pdfium görüntüye çevirir, yazıyı
//! programla birlikte gelen Tesseract tanır. Hiçbir şey internete gönderilmez.
//!
//! Tesseract ayrı bir süreç olarak çalışır: çökerse veya takılırsa yalnızca o sayfa
//! okunamamış olur. Görüntü ve metin boru (pipe) ile aktarılır, diske yazılmaz.
//!
//! Henüz taramaya bağlı değildir (#48).

use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::extract::{ExtractError, PageImage, render_pdf_page};

/// Sayfanın görüntüye çevrildiği çözünürlük (inç başına nokta).
const DPI: u32 = 300;

/// Görüntüdeki en çok nokta; 300 dpi A3 sayfa 17 milyondur. Daha büyük sayfa küçültülür.
/// Hem bizim hem Tesseract'ın belleği bununla sınırlanır.
const MAX_PIXELS: u32 = 20_000_000;

/// Bir sayfa için en uzun süre. Dolunca Tesseract kapatılır.
const TIMEOUT: Duration = Duration::from_secs(60);

/// Bir sayfadan alınan en çok metin. Dolu bir A4 sayfası 10 KB'ı geçmez.
const MAX_TEXT_BYTES: u64 = 1024 * 1024;

#[derive(Debug, PartialEq)]
pub enum OcrError {
    /// Sayfa görüntüye çevrilemedi (bozuk, parolalı, öyle bir sayfa yok).
    Page(ExtractError),
    /// Tesseract başlatılamadı: pakette yok veya çalıştırma izni yok.
    Unavailable,
    /// Süre doldu.
    TimedOut,
    /// Tesseract çöktü veya hata verdi.
    Failed,
}

pub struct Ocr {
    /// Tesseract programı ile dil verisinin bulunduğu klasör.
    dir: PathBuf,
    timeout: Duration,
}

impl Ocr {
    pub fn new(dir: &Path) -> Ocr {
        Ocr {
            dir: dir.to_path_buf(),
            timeout: TIMEOUT,
        }
    }

    /// PDF sayfasındaki yazıyı döner; `number` 1'den başlar. Yazı yoksa metin boştur.
    pub fn read_pdf_page(&self, path: &Path, number: u32) -> Result<String, OcrError> {
        // pdfium'un kilidi yalnızca bu çağrı boyunca tutulur; Tesseract çalışırken
        // başka PDF'ler okunabilir.
        let image = render_pdf_page(path, number, DPI, MAX_PIXELS).map_err(OcrError::Page)?;
        self.read_image(image)
    }

    fn read_image(&self, image: PageImage) -> Result<String, OcrError> {
        let mut command = Command::new(self.dir.join(PROGRAM));
        command
            // Tesseract, Windows'ta Türkçe harf içeren yolları açamaz ("C:\Users\Şule").
            // Klasörün içinde çalıştırılıp "." verilince yol hiç geçmez.
            .current_dir(&self.dir)
            .args(["stdin", "stdout", "--tessdata-dir", ".", "-l", "tur"])
            // 3: sayfa düzenini Tesseract bulur; yazı tek sütun olmak zorunda değildir.
            .args(["--psm", "3", "--dpi", &image.dpi.to_string()]);
        run(command, image, self.timeout)
    }
}

#[cfg(windows)]
const PROGRAM: &str = "tesseract.exe";
#[cfg(not(windows))]
const PROGRAM: &str = "tesseract";

/// Programı çalıştırır, görüntüyü girdisine yazar, çıktısını döner.
fn run(mut command: Command, image: PageImage, timeout: Duration) -> Result<String, OcrError> {
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        // Hata çıktısı belgeden parça içerebilir; günlüğe karışmasın.
        .stderr(Stdio::null());
    hide_console(&mut command);
    let mut child = command.spawn().map_err(|_| OcrError::Unavailable)?;

    // Yazma, okuma ve bekleme ayrı iş parçacıklarındadır: boru dolunca karşı taraf okuyana
    // kadar durulur, hepsi tek yerde olsa iki süreç birbirini sonsuza dek bekleyebilirdi.
    let input = child.stdin.take();
    let writer = thread::spawn(move || {
        if let Some(mut input) = input {
            // Süreç erken kapanırsa yazma yarıda kalır; sonucu çıkış kodu belirler.
            let _ = write_pgm(&mut input, &image);
        }
        // `input` burada bırakılınca boru kapanır, Tesseract görüntünün bittiğini anlar.
    });
    let output = child.stdout.take();
    let reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(output) = output {
            let _ = output.take(MAX_TEXT_BYTES).read_to_end(&mut bytes);
        }
        bytes
    });

    let status = wait(&mut child, timeout);
    // Süreç bitti veya kapatıldı; borular kapandığı için ikisi de döner.
    let _ = writer.join();
    let bytes = reader.join().unwrap_or_default();
    match status {
        Some(status) if status.success() => Ok(clean(&String::from_utf8_lossy(&bytes))),
        Some(_) => Err(OcrError::Failed),
        None => Err(OcrError::TimedOut),
    }
}

/// Sürecin bitmesini bekler. Süre dolarsa süreci kapatır ve `None` döner.
fn wait(child: &mut Child, timeout: Duration) -> Option<ExitStatus> {
    let start = Instant::now();
    // Standart kütüphanede süreli bekleme yok; aralıklarla sorulur.
    while start.elapsed() < timeout {
        if let Ok(Some(status)) = child.try_wait() {
            return Some(status);
        }
        thread::sleep(Duration::from_millis(10));
    }
    let _ = child.kill();
    let _ = child.wait(); // kapatılan sürecin kaydı işletim sisteminde kalmasın
    None
}

/// PGM: kısa bir başlık ve sıkıştırılmamış gri noktalar. Tesseract ek kütüphane istemeden okur.
fn write_pgm(output: &mut impl Write, image: &PageImage) -> io::Result<()> {
    write!(output, "P5\n{} {}\n255\n", image.width, image.height)?;
    output.write_all(&image.pixels)
}

/// Tesseract sayfa sonuna U+000C koyar.
fn clean(text: &str) -> String {
    text.replace(['\r', '\u{c}'], "").trim().to_string()
}

/// Windows'ta konsol programı başlatınca siyah bir pencere açılıp kapanırdı.
#[cfg(windows)]
fn hide_console(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn hide_console(_command: &mut Command) {}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::extract::init_pdfium;
    use crate::normalize::normalize;

    fn root() -> &'static Path {
        Path::new(env!("CARGO_MANIFEST_DIR"))
    }

    fn fixture(name: &str) -> PathBuf {
        root().join("tests/fixtures/ocr").join(name)
    }

    /// Tesseract yoksa testler atlanmaz, başarısız olur.
    fn ocr() -> Ocr {
        init_pdfium(&root().join("pdfium"));
        Ocr::new(&root().join("tesseract"))
    }

    fn expected() -> String {
        fs::read_to_string(fixture("metin.txt")).unwrap()
    }

    fn words(text: &str) -> Vec<String> {
        text.split_whitespace().map(str::to_string).collect()
    }

    /// Birini öbürüne çevirmek için gereken en az ekleme, silme ve değiştirme sayısı.
    fn distance<T: PartialEq>(a: &[T], b: &[T]) -> usize {
        let mut row: Vec<usize> = (0..=b.len()).collect();
        for (i, x) in a.iter().enumerate() {
            let mut diagonal = row[0];
            row[0] = i + 1;
            for (j, y) in b.iter().enumerate() {
                let replaced = diagonal + usize::from(x != y);
                diagonal = row[j + 1];
                row[j + 1] = replaced.min(diagonal + 1).min(row[j] + 1);
            }
        }
        row[b.len()]
    }

    /// Yüzde olarak karakter ve kelime doğruluğu. Satır sonları boşluk sayılır.
    fn accuracy(text: &str) -> (f64, f64) {
        fn percent<T: PartialEq>(expected: &[T], found: &[T]) -> f64 {
            100.0 * (1.0 - distance(expected, found) as f64 / expected.len() as f64)
        }
        let (expected, found) = (words(&expected()), words(text));
        let chars = |words: &[String]| words.join(" ").chars().collect::<Vec<_>>();
        (
            percent(&chars(&expected), &chars(&found)),
            percent(&expected, &found),
        )
    }

    /// Aramada bulunacak kelimelerin yüzdesi. Satırların sırası önemli değildir.
    fn findable(text: &str) -> f64 {
        let text = normalize(text);
        let expected = words(&normalize(&expected()));
        let found = expected.iter().filter(|word| text.contains(*word)).count();
        100.0 * found as f64 / expected.len() as f64
    }

    fn check_page(name: &str, min_chars: f64, min_words: f64) {
        let text = ocr().read_pdf_page(&fixture(name), 1).unwrap();
        let (chars, word) = accuracy(&text);
        println!("{name}: karakter %{chars:.2}, kelime %{word:.2}");
        assert!(chars >= min_chars, "karakter %{chars:.2}\n{text}");
        assert!(word >= min_words, "kelime %{word:.2}\n{text}");

        // Türkçe harflerin hepsi, büyük ve küçük: ş ğ ı İ ö ü ç.
        for word in [
            "SÖZLEŞMESİ",
            "GÜVENCE",
            "Iğdır",
            "ılık",
            "ışıklı",
            "ağaçları",
            "gürültü",
            "Öğleden",
            "Çıkışta",
            "ŞAHİTLER",
            "İçindeki",
        ] {
            assert!(text.contains(word), "{word} yok:\n{text}");
        }
        // Kullanıcının yazacağı gibi, Türkçe harfsiz.
        let searchable = normalize(&text);
        for query in ["sozlesme", "kiraci", "bilirkisi", "uyusmazlik", "yukumlu"] {
            assert!(searchable.contains(query), "{query} bulunamadı");
        }
    }

    #[test]
    fn clean_scan() {
        check_page("temiz.pdf", 99.0, 97.0);
    }

    #[test]
    fn skewed_scan() {
        check_page("egik.pdf", 98.0, 95.0);
    }

    #[test]
    fn low_resolution_scan() {
        check_page("dusuk.pdf", 97.0, 92.0);
    }

    #[test]
    fn page_errors() {
        let read = |name: &str, number| {
            ocr().read_pdf_page(&root().join("tests/fixtures").join(name), number)
        };
        assert_eq!(
            read("parolali.pdf", 1),
            Err(OcrError::Page(ExtractError::Encrypted))
        );
        assert_eq!(read("yok.pdf", 1), Err(OcrError::Page(ExtractError::Io)));
        for number in [0, 2, u32::MAX] {
            assert_eq!(
                read("taranmis.pdf", number),
                Err(OcrError::Page(ExtractError::Corrupt))
            );
        }
        // Boş sayfa hata değildir.
        assert_eq!(read("zor-duzen.pdf", 2).as_deref(), Ok(""));
    }

    fn image(width: u32, height: u32) -> PageImage {
        PageImage {
            width,
            height,
            dpi: 300,
            pixels: vec![255; (width * height) as usize],
        }
    }

    #[test]
    fn missing_program_and_broken_image_are_errors() {
        let missing = Ocr::new(&root().join("yok"));
        assert_eq!(
            missing.read_image(image(10, 10)),
            Err(OcrError::Unavailable)
        );
        // Başlıkta yazandan az nokta var.
        let mut broken = image(1000, 1000);
        broken.pixels.truncate(10);
        assert_eq!(ocr().read_image(broken), Err(OcrError::Failed));
    }

    /// Kurulum klasöründe Türkçe harf olabilir; Windows'ta kullanıcı adından gelir.
    #[test]
    fn works_from_a_folder_with_turkish_letters() {
        let dir = tempfile::tempdir().unwrap();
        let installed = dir.path().join("Şule Iğdır ç");
        fs::create_dir(&installed).unwrap();
        for name in [PROGRAM, "tur.traineddata"] {
            fs::copy(ocr().dir.join(name), installed.join(name)).unwrap();
        }
        let text = Ocr::new(&installed).read_pdf_page(&fixture("temiz.pdf"), 1);
        assert!(text.unwrap().contains("SÖZLEŞMESİ"));
    }

    /// Girdisini okumadan bekleyen ve çöken süreçler.
    #[cfg(unix)]
    #[test]
    fn stuck_or_crashed_process_does_not_block() {
        let shell = |script: &str| {
            let mut command = Command::new("/bin/sh");
            command.args(["-c", script]);
            command
        };
        let start = Instant::now();
        let limit = Duration::from_millis(200);
        // `exec`: kabuğun kendisi `sleep` olur, kapatılınca geride süreç kalmaz.
        let stuck = run(shell("exec sleep 60"), image(3000, 3000), limit);
        assert_eq!(stuck, Err(OcrError::TimedOut));
        let crashed = run(shell("kill -SEGV $$"), image(3000, 3000), TIMEOUT);
        assert_eq!(crashed, Err(OcrError::Failed));
        assert!(start.elapsed() < Duration::from_secs(30));
    }

    #[test]
    fn slow_page_is_stopped() {
        let mut ocr = ocr();
        ocr.timeout = Duration::ZERO;
        let result = ocr.read_pdf_page(&fixture("egik.pdf"), 1);
        assert_eq!(result, Err(OcrError::TimedOut));
    }

    /// Ölçüm: karakter, kelime, aramada bulunan kelime, süre. Elle çalıştırılır:
    /// `FOSFOR_OLCUM=<pdf klasörü> cargo test --release ocr::tests::olcum -- --ignored --nocapture`
    /// Klasörü `tests/fixtures/ocr/tara.py --olcum` üretir. `FOSFOR_TESSERACT` başka bir
    /// Tesseract klasörünü (paketlenmiş uygulama, başka model), `FOSFOR_DPI` çözünürlüğü seçer.
    #[test]
    #[ignore = "ölçüm; elle çalıştırılır"]
    fn olcum() {
        let mut ocr = ocr();
        if let Ok(dir) = std::env::var("FOSFOR_TESSERACT") {
            ocr.dir = PathBuf::from(dir);
        }
        let dpi = std::env::var("FOSFOR_DPI").map_or(DPI, |dpi| dpi.parse().unwrap());
        let mut files: Vec<PathBuf> = fs::read_dir(std::env::var("FOSFOR_OLCUM").unwrap())
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "pdf"))
            .collect();
        files.sort();
        let mut total = [0.0; 4];
        for file in &files {
            let image = render_pdf_page(file, 1, dpi, MAX_PIXELS).unwrap();
            let start = Instant::now();
            let text = ocr.read_image(image).unwrap();
            let seconds = start.elapsed().as_secs_f64();
            let (chars, words) = accuracy(&text);
            let row = [chars, words, findable(&text), seconds];
            for (sum, value) in total.iter_mut().zip(row) {
                *sum += value / files.len() as f64;
            }
            print_row(file.file_stem().unwrap().to_str().unwrap(), row);
        }
        print_row("ortalama", total);
    }

    fn print_row(name: &str, [chars, words, findable, seconds]: [f64; 4]) {
        println!("OLCUM {name:18} {chars:6.2} {words:6.2} {findable:6.2} {seconds:5.2} sn");
    }
}
