//! Taranmış sayfalardaki yazıyı okur (OCR). Yazıyı programla birlikte gelen Tesseract
//! tanır. Hiçbir şey internete gönderilmez.
//!
//! Tesseract ayrı bir süreç olarak çalışır: çökerse veya takılırsa yalnızca o sayfa
//! okunamamış olur. Görüntü ve metin boru (pipe) ile aktarılır, diske yazılmaz.
//!
//! Hangi sayfaların ne zaman okunacağına `ocr_queue.rs` karar verir.

use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use crate::extract::PageImage;
use crate::straighten::{deskew, looks_sideways, turn_half, turn_quarter};

/// Okuma sonucunu etkileyen bir şey (Tesseract sürümü, dil verisi, çözünürlük, sayfa
/// düzeltme) değişince artırılır; taranmış belgeler yeniden okunur.
pub const OCR_VERSION: u32 = 1;

/// Sayfanın görüntüye çevrildiği çözünürlük (inç başına nokta).
const DPI: u32 = 300;

/// Görüntüdeki en çok nokta; 300 dpi A3 sayfa 17 milyondur. Daha büyük sayfa küçültülür.
/// Hem bizim hem Tesseract'ın belleği bununla sınırlanır.
pub const MAX_PIXELS: u32 = 20_000_000;

/// Bir sayfa için, bütün denemeler dahil en uzun süre. Dolunca Tesseract kapatılır.
const TIMEOUT: Duration = Duration::from_secs(60);

/// Bir sayfadan alınan en çok çıktı. Dolu bir A4 sayfası 100 KB'ı geçmez.
const MAX_OUTPUT_BYTES: u64 = 4 * 1024 * 1024;

/// Tesseract her kelimeye 0-100 arası bir güven verir. Sayfanın ortalaması bunun
/// altındaysa sayfa ters duruyor olabilir; öbür yönler denenir. Ölçümde doğru yönün güveni
/// en az 63 (kötü fotokopi), yanlış yönünki en çok 22 çıktı.
const GOOD_CONFIDENCE: f32 = 45.0;
/// En iyi yönde bile bunun altında kalan çıktı yazı değildir (fotoğraf, leke); dizine
/// anlamsız harf yığını girmesin.
const LOWEST_CONFIDENCE: f32 = 30.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum OcrError {
    /// Tesseract başlatılamadı: pakette yok veya çalıştırma izni yok.
    Unavailable,
    /// Süre doldu.
    TimedOut,
    /// Tesseract çöktü veya hata verdi.
    Failed,
    /// Çağıran vazgeçti.
    Cancelled,
}

/// Bir denemede okunan metin.
#[derive(Debug, Default)]
struct Reading {
    text: String,
    confidence: f32,
}

pub struct Ocr {
    /// Tesseract programı ile dil verisinin bulunduğu klasör.
    dir: PathBuf,
    timeout: Duration,
    /// Sayfaların çizileceği çözünürlük; yalnızca ölçümlerde değişir.
    pub dpi: u32,
}

impl Ocr {
    /// Tesseract klasörde yoksa `None`; program o zaman OCR'sız çalışır.
    pub fn open(dir: &Path) -> Option<Ocr> {
        let complete = [PROGRAM, "tur.traineddata"]
            .iter()
            .all(|name| dir.join(name).is_file());
        complete.then(|| Ocr {
            dir: dir.to_path_buf(),
            timeout: TIMEOUT,
            dpi: DPI,
        })
    }

    /// Sayfadaki yazıyı döner; yazı yoksa metin boştur. `cancel` `true` olunca yarıda bırakır.
    pub fn read(&self, image: PageImage, cancel: &AtomicBool) -> Result<String, OcrError> {
        let best = self.read_best(image, cancel)?;
        Ok(if best.confidence < LOWEST_CONFIDENCE {
            String::new()
        } else {
            best.text
        })
    }

    /// Yönü bilinmeyen sayfayı en güvenilir sonuç veren yönde okur.
    fn read_best(&self, image: PageImage, cancel: &AtomicBool) -> Result<Reading, OcrError> {
        let deadline = Instant::now() + self.timeout;
        let sideways = looks_sideways(&image);
        let other = turn_quarter(&image);
        let (likely, unlikely) = if sideways {
            (other, image)
        } else {
            (image, other)
        };
        // Sayfaların çoğu ilk denemede biter. Öbür yönler yalnızca sonuç kötüyse denenir.
        let mut best = Reading::default();
        for image in [likely, unlikely] {
            let image = deskew(image);
            for upside_down in [false, true] {
                let turned = upside_down.then(|| turn_half(&image));
                let reading = self.run(turned.as_ref().unwrap_or(&image), deadline, cancel)?;
                if reading.confidence > best.confidence {
                    best = reading;
                }
                if best.confidence >= GOOD_CONFIDENCE {
                    return Ok(best);
                }
            }
        }
        Ok(best)
    }

    fn run(
        &self,
        image: &PageImage,
        deadline: Instant,
        cancel: &AtomicBool,
    ) -> Result<Reading, OcrError> {
        let mut command = low_priority(&self.dir.join(PROGRAM));
        command
            // Dil verisi programın yanındadır; "." çalışma klasörü demektir.
            .current_dir(&self.dir)
            .args(["stdin", "stdout", "--tessdata-dir", ".", "-l", "tur"])
            // 3: sayfa düzenini Tesseract bulur; yazı tek sütun olmak zorunda değildir.
            .args(["--psm", "3", "--dpi", &image.dpi.to_string()])
            // Kelimeler güven puanlarıyla birlikte tablo olarak gelsin.
            .args(["-c", "tessedit_create_tsv=1"]);
        run(command, image, deadline, cancel).map(|output| parse_tsv(&output))
    }
}

#[cfg(windows)]
const PROGRAM: &str = "tesseract.exe";
#[cfg(not(windows))]
const PROGRAM: &str = "tesseract";

/// Programı düşük öncelikle başlatacak komut: kullanıcının öbür programları öne geçer.
/// `nice` kendini Tesseract ile değiştirir; süreç numarası aynı kalır, kapatmak işe yarar.
#[cfg(not(windows))]
fn low_priority(program: &Path) -> Command {
    let mut command = Command::new("nice");
    command.args(["-n", "15"]).arg(program);
    command
}

#[cfg(windows)]
fn low_priority(program: &Path) -> Command {
    use std::os::windows::process::CommandExt;
    const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
    // Konsol programı başlatınca siyah bir pencere açılıp kapanmasın.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut command = Command::new(program);
    command.creation_flags(BELOW_NORMAL_PRIORITY_CLASS | CREATE_NO_WINDOW);
    command
}

/// Programı çalıştırır, görüntüyü girdisine yazar, çıktısını döner.
fn run(
    mut command: Command,
    image: &PageImage,
    deadline: Instant,
    cancel: &AtomicBool,
) -> Result<String, OcrError> {
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        // Hata çıktısı belgeden parça içerebilir; günlüğe karışmasın.
        .stderr(Stdio::null());
    let mut child = command.spawn().map_err(|_| OcrError::Unavailable)?;
    let input = child.stdin.take();
    let output = child.stdout.take();

    // Yazma, okuma ve bekleme ayrı iş parçacıklarındadır: boru dolunca karşı taraf okuyana
    // kadar durulur, hepsi tek yerde olsa iki süreç birbirini sonsuza dek bekleyebilirdi.
    // `scope`: içinde başlatılanlar bitmeden çıkılmaz, bu yüzden `image` ödünç verilebilir.
    let (status, bytes) = thread::scope(|scope| {
        scope.spawn(move || {
            if let Some(mut input) = input {
                // Süreç erken kapanırsa yazma yarıda kalır; sonucu çıkış kodu belirler.
                let _ = write_pgm(&mut input, image);
            }
            // `input` burada bırakılınca boru kapanır, Tesseract görüntünün bittiğini anlar.
        });
        let reader = scope.spawn(move || {
            let mut bytes = Vec::new();
            if let Some(output) = output {
                let _ = output.take(MAX_OUTPUT_BYTES).read_to_end(&mut bytes);
            }
            bytes
        });
        let status = wait(&mut child, deadline, cancel);
        // Süreç bitti veya kapatıldı; borular kapandığı için okuma da biter.
        (status, reader.join().unwrap_or_default())
    });
    if status?.success() {
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    } else {
        Err(OcrError::Failed)
    }
}

/// Sürecin bitmesini bekler. Süre dolarsa veya vazgeçilirse süreci kapatır.
fn wait(child: &mut Child, deadline: Instant, cancel: &AtomicBool) -> Result<ExitStatus, OcrError> {
    // Standart kütüphanede süreli bekleme yok; aralıklarla sorulur.
    let error = loop {
        if cancel.load(Ordering::Relaxed) {
            break OcrError::Cancelled;
        }
        if Instant::now() >= deadline {
            break OcrError::TimedOut;
        }
        if let Ok(Some(status)) = child.try_wait() {
            return Ok(status);
        }
        thread::sleep(Duration::from_millis(10));
    };
    let _ = child.kill();
    let _ = child.wait(); // kapatılan sürecin kaydı işletim sisteminde kalmasın
    Err(error)
}

/// Tesseract'ın tablosundan metni ve harf sayısına göre ağırlıklı ortalama güveni çıkarır.
/// Sütunlar: düzey, sayfa, blok, paragraf, satır, kelime, dört konum, güven, metin.
fn parse_tsv(output: &str) -> Reading {
    let mut text = String::new();
    let mut previous_line = None;
    let (mut sum, mut letters) = (0.0, 0.0);
    for row in output.lines() {
        let columns: Vec<&str> = row.trim_end_matches('\r').splitn(12, '\t').collect();
        // Başlık satırında ve kelime olmayan satırlarda (blok, satır) güven yoktur.
        let &[
            "5",
            _,
            block,
            paragraph,
            line,
            _,
            _,
            _,
            _,
            _,
            confidence,
            word,
        ] = &columns[..]
        else {
            continue;
        };
        let (Ok(confidence), word) = (confidence.parse::<f32>(), word.trim()) else {
            continue;
        };
        if word.is_empty() {
            continue;
        }
        let this_line = Some((block, paragraph, line));
        if previous_line == this_line {
            text.push(' ');
        } else if previous_line.is_some() && !join_hyphenated(&mut text, word) {
            text.push('\n');
        }
        previous_line = this_line;
        text.push_str(word);
        let length = word.chars().count() as f32;
        sum += confidence * length;
        letters += length;
    }
    Reading {
        text,
        confidence: if letters > 0.0 { sum / letters } else { 0.0 },
    }
}

/// Satır sonunda tireyle bölünmüş kelimenin tiresini siler: "alaca-" ve "ğı" → "alacağı".
/// PDF okuyucusu da böyle yapar; yoksa kelime aramada bulunmazdı.
fn join_hyphenated(text: &mut String, next: &str) -> bool {
    let Some(start) = text.strip_suffix('-') else {
        return false;
    };
    let split = start.ends_with(char::is_alphabetic) && next.starts_with(char::is_lowercase);
    if split {
        text.pop();
    }
    split
}

/// PGM: kısa bir başlık ve sıkıştırılmamış gri noktalar. Tesseract ek kütüphane istemeden okur.
fn write_pgm(output: &mut impl Write, image: &PageImage) -> io::Result<()> {
    write!(output, "P5\n{} {}\n255\n", image.width, image.height)?;
    output.write_all(&image.pixels)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::extract::{ExtractError, init_pdfium, render_pdf_page};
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
        Ocr::open(&root().join("tesseract")).expect("Tesseract yok")
    }

    fn read_page(ocr: &Ocr, path: &Path) -> Result<String, OcrError> {
        let image = render_pdf_page(path, 1, DPI, MAX_PIXELS).unwrap();
        ocr.read(image, &AtomicBool::new(false))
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
    fn accuracy(expected: &str, text: &str) -> (f64, f64) {
        fn percent<T: PartialEq>(expected: &[T], found: &[T]) -> f64 {
            100.0 * (1.0 - distance(expected, found) as f64 / expected.len() as f64)
        }
        let (expected, found) = (words(expected), words(text));
        let chars = |words: &[String]| words.join(" ").chars().collect::<Vec<_>>();
        (
            percent(&chars(&expected), &chars(&found)),
            percent(&expected, &found),
        )
    }

    /// Aramada bulunacak kelimelerin yüzdesi. Satırların sırası önemli değildir.
    fn findable(expected: &str, text: &str) -> f64 {
        let text = normalize(text);
        let expected = words(&normalize(expected));
        let found = expected.iter().filter(|word| text.contains(*word)).count();
        100.0 * found as f64 / expected.len() as f64
    }

    fn check_page(name: &str, min_chars: f64, min_words: f64) {
        let text = read_page(&ocr(), &fixture(name)).unwrap();
        let (chars, word) = accuracy(&expected(), &text);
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
        ocr();
        let render = |name: &str, number| {
            let path = root().join("tests/fixtures").join(name);
            render_pdf_page(&path, number, DPI, MAX_PIXELS).err()
        };
        assert_eq!(render("parolali.pdf", 1), Some(ExtractError::Encrypted));
        assert_eq!(render("yok.pdf", 1), Some(ExtractError::Io));
        for number in [0, 2, u32::MAX] {
            assert_eq!(render("taranmis.pdf", number), Some(ExtractError::Corrupt));
        }
    }

    #[test]
    fn blank_page_has_no_text() {
        let text = ocr().read(image(2480, 3508), &AtomicBool::new(false));
        assert_eq!(text.as_deref(), Ok(""));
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
        assert!(Ocr::open(&root().join("yok")).is_none());
        // Başlıkta yazandan az nokta var.
        let mut broken = image(1000, 1000);
        broken.pixels.truncate(10);
        let deadline = Instant::now() + TIMEOUT;
        let result = ocr().run(&broken, deadline, &AtomicBool::new(false));
        assert_eq!(result.err(), Some(OcrError::Failed));
    }

    #[test]
    fn words_become_lines_with_an_average_confidence() {
        let row = |line: u32, confidence: &str, word: &str| {
            format!("5\t1\t1\t1\t{line}\t1\t0\t0\t9\t9\t{confidence}\t{word}\r\n")
        };
        let output = [
            "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n".to_string(),
            "4\t1\t1\t1\t1\t0\t0\t0\t9\t9\t-1\t\n".to_string(),
            row(1, "90", "Kiracının"),
            row(1, "96.5", "alaca-"),
            row(2, "90", "ğı"),
            row(2, "90", "ödendi-"),
            row(3, "30", "Ankara"),
            row(3, "95", " "),
        ]
        .concat();
        let reading = parse_tsv(&output);
        // Büyük harfle süren satır bölünmüş kelime değildir.
        assert_eq!(reading.text, "Kiracının alacağı ödendi-\nAnkara");
        assert!(
            (79.0..80.0).contains(&reading.confidence),
            "{}",
            reading.confidence
        );
        assert_eq!(parse_tsv("").confidence, 0.0);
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
        let text = read_page(&Ocr::open(&installed).unwrap(), &fixture("temiz.pdf"));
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
        let soon = start + Duration::from_millis(200);
        let keep = AtomicBool::new(false);
        // `exec`: kabuğun kendisi `sleep` olur, kapatılınca geride süreç kalmaz.
        let stuck = run(shell("exec sleep 60"), &image(3000, 3000), soon, &keep);
        assert_eq!(stuck, Err(OcrError::TimedOut));
        let later = start + TIMEOUT;
        let crashed = run(shell("kill -SEGV $$"), &image(3000, 3000), later, &keep);
        assert_eq!(crashed, Err(OcrError::Failed));
        let stop = AtomicBool::new(true);
        let cancelled = run(shell("exec sleep 60"), &image(3000, 3000), later, &stop);
        assert_eq!(cancelled, Err(OcrError::Cancelled));
        assert!(start.elapsed() < Duration::from_secs(30));
    }

    #[test]
    fn slow_page_is_stopped() {
        let mut ocr = ocr();
        ocr.timeout = Duration::ZERO;
        let result = read_page(&ocr, &fixture("egik.pdf"));
        assert_eq!(result, Err(OcrError::TimedOut));
    }

    /// Ölçüm: karakter, kelime, aramada bulunan kelime, Tesseract'ın güveni, süre.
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
        for file in &files {
            let image = render_pdf_page(file, 1, dpi, MAX_PIXELS).unwrap();
            let start = Instant::now();
            let reading = ocr.read_best(image, &AtomicBool::new(false)).unwrap();
            let seconds = start.elapsed().as_secs_f64();
            // Aynı adlı .txt varsa beklenen metin odur.
            let expected = fs::read_to_string(file.with_extension("txt")).unwrap_or(expected());
            let (chars, words) = accuracy(&expected, &reading.text);
            println!(
                "OLCUM {:22} {chars:6.2} {words:6.2} {:6.2} {:5.1} {seconds:5.2} sn",
                file.file_stem().unwrap().to_str().unwrap(),
                findable(&expected, &reading.text),
                reading.confidence,
            );
        }
    }
}
