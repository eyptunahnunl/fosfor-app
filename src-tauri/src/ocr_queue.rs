//! Taranmış belgelerin arka planda okunması. Kuyruk dizinde durur (`ocr_files` ve
//! `ocr_pages` tabloları), bu yüzden program kapanınca kaldığı yerden sürer.
//!
//! Bu iş `scanner.rs` kuyruğunun en sonundadır: pdfium'u kullanan her şey gibi tarama iş
//! parçacığında çalışır ve başka iş gelince yarıda bırakılır. Yalnızca Tesseract süreçleri
//! yan yana çalışır. Yarım kalan sayfa kaybolmaz, sonra yeniden okunur.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::extract::{ExtractError, PageImage, pages_without_text, render_pdf_page};
use crate::index::{Index, IndexError, OcrPage, ScannedFile};
use crate::ocr::{MAX_PIXELS, OCR_VERSION, Ocr, OcrError};
use crate::scan::is_as_indexed;

/// Yan yana çalışan en çok Tesseract süreci. Az çekirdekli bilgisayarda yarısı kullanılır.
const MAX_WORKERS: usize = 2;

/// Durum en çok bu sıklıkta bildirilir.
const REPORT_EVERY: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum OcrState {
    /// Okunacak sayfa yok veya sıra henüz gelmedi (tarama sürüyor, disk takılı değil).
    Idle,
    Reading,
    Paused,
    /// Tesseract bulunamadı.
    Unavailable,
}

/// docs/ARCHITECTURE.md içindeki `OcrStatus` ile aynıdır.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrStatus {
    pub state: OcrState,
    pub files_done: u64,
    pub files_waiting: u64,
    pub pages_done: u64,
    pub pages_waiting: u64,
}

/// `reading`: OCR işi şu an çalışıyor mu?
pub fn status(index: &Index, available: bool, reading: bool) -> Result<OcrStatus, IndexError> {
    let counts = index.ocr_counts()?;
    let state = if !available {
        OcrState::Unavailable
    } else if index.ocr_paused()? {
        OcrState::Paused
    } else if reading && counts.pages_waiting > 0 {
        OcrState::Reading
    } else {
        OcrState::Idle
    };
    Ok(OcrStatus {
        state,
        files_done: counts.files_done,
        files_waiting: counts.files_waiting,
        pages_done: counts.pages_done,
        pages_waiting: counts.pages_waiting,
    })
}

pub fn worker_count() -> usize {
    let cores = thread::available_parallelism().map_or(1, usize::from);
    (cores / 2).clamp(1, MAX_WORKERS)
}

/// Bekleyen sayfaları okur. Duraklatılmışsa hiç başlamaz; `cancel` `true` olunca sayfaları
/// yarıda bırakıp döner. `report` ilerledikçe, en çok saniyede bir ve sonda çağrılır.
pub fn read_scans(
    index: &mut Index,
    ocr: &Ocr,
    workers: usize,
    cancel: &AtomicBool,
    mut report: impl FnMut(&Index, OcrStatus),
) -> Result<(), IndexError> {
    if index.ocr_paused()? {
        return Ok(());
    }
    index.ocr_give_up_crashing(OCR_VERSION)?;
    find_scanned_pages(index, cancel)?;
    if index.ocr_counts()?.pages_waiting == 0 {
        return Ok(());
    }
    report(index, status(index, true, true)?);
    let result = read_waiting_pages(index, ocr, workers, cancel, &mut report);
    // Duraklatıldığı için bırakıldıysa durum `Paused` çıkar.
    report(index, status(index, true, false)?);
    result
}

/// Yeni PDF'lerde metni olmayan sayfaları bulup kuyruğa yazar.
fn find_scanned_pages(index: &mut Index, cancel: &AtomicBool) -> Result<(), IndexError> {
    for file in index.ocr_candidates(OCR_VERSION)? {
        if cancel.load(Ordering::Relaxed) {
            return Ok(());
        }
        if !is_ready(&file) {
            continue;
        }
        let with_text = index.text_pages(file.id)?;
        let found = with_pdfium(index, &file, |path| pages_without_text(path, &with_text))?;
        match found {
            Err(ExtractError::Io) => {} // sonraki taramadan sonra yeniden denenir
            found => index.set_ocr_pages(file.id, OCR_VERSION, &found.unwrap_or_default())?,
        }
    }
    Ok(())
}

/// Çıkarılmış diskteki, bu arada değişmiş veya buluta taşınmış dosya şimdi okunmaz.
fn is_ready(file: &ScannedFile) -> bool {
    is_as_indexed(Path::new(&file.path), file.size, file.modified_ms)
}

/// pdfium çağrısını çökmeye ve paniğe karşı işaretler.
fn with_pdfium<T>(
    index: &Index,
    file: &ScannedFile,
    action: impl FnOnce(&Path) -> Result<T, ExtractError>,
) -> Result<Result<T, ExtractError>, IndexError> {
    index.ocr_pdf_begin(file.id)?;
    let result = catch_unwind(AssertUnwindSafe(|| action(Path::new(&file.path))))
        .unwrap_or(Err(ExtractError::Corrupt));
    index.ocr_pdf_done(file.id)?;
    Ok(result)
}

/// Görüntüsü hazır, Tesseract bekleyen sayfa.
struct Job {
    file_id: i64,
    number: u32,
    image: PageImage,
}

struct Done {
    file_id: i64,
    number: u32,
    result: Result<String, OcrError>,
}

fn read_waiting_pages(
    index: &mut Index,
    ocr: &Ocr,
    workers: usize,
    cancel: &AtomicBool,
    report: &mut impl FnMut(&Index, OcrStatus),
) -> Result<(), IndexError> {
    let (jobs, waiting_jobs) = channel::<Job>();
    let (done, results) = channel::<Done>();
    // Kanalın alıcı ucu paylaşılamaz; `Mutex` ile sırayla kullanılır.
    let waiting_jobs = Mutex::new(waiting_jobs);

    // `scope` iş parçacıkları bitmeden çıkmaz. `jobs` içeriye taşınır (`move`) ve çıkarken
    // bırakılır; kanal kapanınca iş parçacıkları da biter.
    thread::scope(|scope| {
        for _ in 0..workers {
            let (waiting_jobs, done) = (&waiting_jobs, done.clone());
            scope.spawn(move || work(ocr, waiting_jobs, done, cancel));
        }
        feed(index, workers, ocr.dpi, jobs, &results, cancel, report)
    })
}

/// Tesseract'ı çalıştıran iş parçacığı.
fn work(ocr: &Ocr, jobs: &Mutex<Receiver<Job>>, done: Sender<Done>, cancel: &AtomicBool) {
    loop {
        // Kilit yalnızca iş alınırken tutulur, okuma sürerken değil.
        let job = jobs.lock().unwrap_or_else(PoisonError::into_inner).recv();
        let Ok(job) = job else {
            return; // kanal kapandı, iş bitti
        };
        let result = catch_unwind(AssertUnwindSafe(|| ocr.read(job.image, cancel)))
            .unwrap_or(Err(OcrError::Failed));
        let sent = done.send(Done {
            file_id: job.file_id,
            number: job.number,
            result,
        });
        if sent.is_err() {
            return;
        }
    }
}

/// Sayfaları çizip iş parçacıklarına verir, sonuçları dizine yazar.
fn feed(
    index: &mut Index,
    workers: usize,
    dpi: u32,
    jobs: Sender<Job>,
    results: &Receiver<Done>,
    cancel: &AtomicBool,
    report: &mut impl FnMut(&Index, OcrStatus),
) -> Result<(), IndexError> {
    let mut files = index.ocr_waiting_files(OCR_VERSION)?.into_iter();
    // Sıradaki belge ve son verilen sayfası.
    let mut current: Option<(ScannedFile, u32)> = None;
    let mut in_flight = 0;
    let mut available = true;
    let mut last_report = Instant::now();

    loop {
        // Her süreç için bir, bir de yedek sayfa hazır durur. Fazlası belleği doldururdu.
        while in_flight <= workers && available && !cancel.load(Ordering::Relaxed) {
            let Some((file, last)) = &mut current else {
                let Some(file) = files.next() else {
                    break;
                };
                if is_ready(&file) {
                    current = Some((file, 0));
                }
                continue;
            };
            // Her seferinde dizine sorulur: bu arada belgeden vazgeçilmiş olabilir.
            let Some(number) = index.ocr_next_page(file.id, *last)? else {
                current = None;
                continue;
            };
            *last = number;
            let rendered = with_pdfium(index, file, |path| {
                render_pdf_page(path, number, dpi, MAX_PIXELS)
            })?;
            match rendered {
                Ok(image) => {
                    let file_id = file.id;
                    // Gönderilemezse alıcı kalmamıştır; sayfa kuyrukta bekler.
                    if jobs
                        .send(Job {
                            file_id,
                            number,
                            image,
                        })
                        .is_err()
                    {
                        return Ok(());
                    }
                    in_flight += 1;
                }
                // Disk çıkarılmış olabilir; belge sonra yeniden denenir.
                Err(ExtractError::Io) => current = None,
                Err(_) => index.save_ocr_page(file.id, number, &OcrPage::Failed)?,
            }
        }
        if in_flight == 0 {
            return Ok(());
        }
        let Ok(done) = results.recv() else {
            return Ok(());
        };
        in_flight -= 1;
        let page = match done.result {
            Ok(text) => OcrPage::Read(text),
            Err(OcrError::TimedOut | OcrError::Failed) => OcrPage::Failed,
            Err(OcrError::Cancelled) => continue,
            Err(OcrError::Unavailable) => {
                available = false; // sayfanın suçu değil; kuyrukta kalır
                continue;
            }
        };
        index.save_ocr_page(done.file_id, done.number, &page)?;
        if last_report.elapsed() >= REPORT_EVERY {
            report(index, status(index, true, true)?);
            last_report = Instant::now();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::*;
    use crate::extract::{Place, init_pdfium};
    use crate::scan::scan;

    fn root() -> &'static Path {
        Path::new(env!("CARGO_MANIFEST_DIR"))
    }

    /// Verilen örnek belgeleri içeren, taranmış bir klasör ve dizini.
    struct Case {
        documents: PathBuf,
        index: Index,
        ocr: Ocr,
        /// Düşünce klasörü siler; bu yüzden saklanır.
        _dir: tempfile::TempDir,
    }

    fn case(names: &[&str]) -> Case {
        init_pdfium(&root().join("pdfium"));
        let dir = tempfile::tempdir().unwrap();
        let documents = dir.path().to_path_buf();
        for name in names {
            let from = root().join("tests/fixtures").join(name);
            fs::copy(&from, documents.join(from.file_name().unwrap())).unwrap();
        }
        let index = Index::open_in_memory().unwrap();
        index.add_folder(documents.to_str().unwrap()).unwrap();
        let mut case = Case {
            documents,
            index,
            ocr: Ocr::open(&root().join("tesseract")).expect("Tesseract yok"),
            _dir: dir,
        };
        case.scan();
        case
    }

    impl Case {
        fn scan(&mut self) {
            let folders = self.index.list_folders().unwrap();
            scan(&folders, &mut self.index, &AtomicBool::new(false), |_| {}).unwrap();
        }

        /// Bildirilen durumları döner.
        fn read(&mut self, cancel: &AtomicBool) -> Vec<OcrStatus> {
            let mut statuses = Vec::new();
            read_scans(&mut self.index, &self.ocr, 2, cancel, |_, s| {
                statuses.push(s)
            })
            .unwrap();
            statuses
        }

        fn total(&self, query: &str) -> usize {
            self.index.search(query, None, 10).unwrap().total
        }

        fn reasons(&self) -> Vec<(String, String)> {
            let files = self.index.list_unreadable().unwrap();
            files.into_iter().map(|f| (f.name, f.reason)).collect()
        }
    }

    #[test]
    fn scanned_documents_become_searchable() {
        let names = [
            "ocr/temiz.pdf",
            "ocr/karma.pdf",
            "ocr/resim.pdf",
            "iki-sayfa.pdf",
        ];
        let mut case = case(&names);
        assert_eq!(case.total("tazminat"), 0);
        let statuses = case.read(&AtomicBool::new(false));

        let (first, last) = (statuses[0], statuses[statuses.len() - 1]);
        assert_eq!(first.state, OcrState::Reading);
        assert_eq!((first.files_waiting, first.pages_waiting), (3, 4));
        assert_eq!(
            serde_json::to_value(last).unwrap(),
            serde_json::json!({
                "state": "idle",
                "filesDone": 3,
                "filesWaiting": 0,
                "pagesDone": 4,
                "pagesWaiting": 0
            })
        );
        assert_eq!(
            case.reasons(),
            [("resim.pdf".to_string(), "ocr_failed".to_string())]
        );

        // Karma belge: eğik 1. ve yan yatmış 4. sayfa okunur, 2. sayfa PDF'in kendi metnidir.
        let hits = case
            .index
            .search("kidem bilirkisi metin", None, 10)
            .unwrap()
            .hits;
        assert_eq!(hits.len(), 1);
        assert!(hits[0].scanned);
        let pages: Vec<_> = hits[0]
            .snippets
            .iter()
            .map(|snippet| (snippet.place.clone(), snippet.scanned))
            .collect();
        assert_eq!(pages.first(), Some(&(Place::Page { number: 1 }, true)));
        let preview = |query| case.index.preview(hits[0].file_id, query).unwrap();
        assert!(
            preview("bilirkisi")
                .iter()
                .all(|s| s.snippet.place == Place::Page { number: 4 } && s.snippet.scanned)
        );
        assert!(
            preview("metin")
                .iter()
                .all(|s| s.snippet.place == Place::Page { number: 2 } && !s.snippet.scanned)
        );

        // Okunan belge ne taramada ne OCR'da yeniden okunur.
        case.scan();
        assert!(case.read(&AtomicBool::new(false)).is_empty());
        assert_eq!(case.total("kidem"), 1);
    }

    #[test]
    fn interrupted_reading_continues_where_it_stopped() {
        let mut case = case(&["ocr/temiz.pdf", "ocr/egik.pdf", "ocr/dusuk.pdf"]);
        let cancel = AtomicBool::new(false);
        thread::scope(|scope| {
            let (index, ocr) = (&mut case.index, &case.ocr);
            let (started, start) = channel();
            let cancel = &cancel;
            let reading = scope.spawn(move || {
                read_scans(index, ocr, 1, cancel, |_, _| {
                    let _ = started.send(());
                })
                .unwrap();
            });
            // Sayfalar listelendi; ilki Tesseract'ta okunurken vazgeçilir.
            start.recv().unwrap();
            thread::sleep(Duration::from_millis(300));
            cancel.store(true, Ordering::Relaxed);
            reading.join().unwrap();
        });
        // Yarım kalan sayfa hatalı sayılmaz, kuyrukta bekler.
        let counts = case.index.ocr_counts().unwrap();
        assert!(counts.pages_waiting > 0);
        assert!(case.reasons().iter().all(|(_, reason)| reason == "no_text"));
        case.read(&AtomicBool::new(false));
        assert_eq!(case.index.ocr_counts().unwrap().pages_waiting, 0);
        assert_eq!(case.total("sozlesme"), 3);
    }

    #[test]
    fn paused_queue_does_not_start() {
        let mut case = case(&["ocr/temiz.pdf"]);
        case.index.set_ocr_paused(true).unwrap();
        assert!(case.read(&AtomicBool::new(false)).is_empty());
        let paused = status(&case.index, true, false).unwrap();
        assert_eq!(paused.state, OcrState::Paused);
        case.index.set_ocr_paused(false).unwrap();
        case.read(&AtomicBool::new(false));
        assert_eq!(case.total("sozlesme"), 1);
    }

    #[test]
    fn missing_and_changed_files_wait_for_the_next_scan() {
        let mut case = case(&["ocr/temiz.pdf", "ocr/egik.pdf"]);
        let away = case.documents.with_extension("baska");
        fs::rename(case.documents.join("temiz.pdf"), &away).unwrap();
        fs::write(case.documents.join("egik.pdf"), "yarım kopya").unwrap();
        assert!(case.read(&AtomicBool::new(false)).is_empty());
        assert!(case.reasons().iter().all(|(_, reason)| reason == "no_text"));

        fs::rename(&away, case.documents.join("temiz.pdf")).unwrap();
        case.scan();
        case.read(&AtomicBool::new(false));
        assert_eq!(case.total("sozlesme"), 1);
        assert_eq!(case.reasons()[0].1, "corrupt");
    }

    /// Tesseract'ın yerinde çöken bir program: sayfalar atlanır, program sürer.
    #[cfg(unix)]
    #[test]
    fn crashing_tesseract_only_fails_its_pages() {
        use std::os::unix::fs::PermissionsExt;
        let mut case = case(&["ocr/karma.pdf", "ocr/temiz.pdf"]);
        let broken = tempfile::tempdir().unwrap();
        let program = broken.path().join("tesseract");
        fs::write(&program, "#!/bin/sh\nkill -SEGV $$\n").unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        fs::write(broken.path().join("tur.traineddata"), "").unwrap();
        case.ocr = Ocr::open(broken.path()).unwrap();

        case.read(&AtomicBool::new(false));
        assert_eq!(case.index.ocr_counts().unwrap().pages_waiting, 0);
        // Metinli sayfası olan belge aranmaya devam eder.
        assert_eq!(case.total("metin"), 1);
        assert_eq!(
            case.reasons(),
            [("temiz.pdf".to_string(), "ocr_failed".to_string())]
        );
        assert!(case.read(&AtomicBool::new(false)).is_empty());
    }

    /// Ölçüm: büyük bir klasör okunurken geçen süre ve arama gecikmesi.
    /// `FOSFOR_OLCUM=<klasör> cargo test --release ocr_queue::tests::olcum -- --ignored --nocapture`
    /// Klasörü `tests/fixtures/ocr/tara.py --kuyruk` üretir. `FOSFOR_DPI` ve `FOSFOR_SUREC`
    /// çözünürlüğü ve süreç sayısını seçer.
    #[test]
    #[ignore = "ölçüm; elle çalıştırılır"]
    fn olcum() {
        use crate::extract::Page;
        use crate::index::{DocKind, FileInfo};

        let env = |name: &str| std::env::var(name).ok();
        let mut case = case(&[]);
        if let Some(dpi) = env("FOSFOR_DPI") {
            case.ocr.dpi = dpi.parse().unwrap();
        }
        let workers = env("FOSFOR_SUREC").map_or(worker_count(), |n| n.parse().unwrap());
        // Arama dolu bir dizinde denenir: 5000 belge, 25.000 sayfa.
        let path = case.documents.join("dizin.db");
        let mut index = Index::open(&path).unwrap();
        let text = fs::read_to_string(root().join("tests/fixtures/ocr/metin.txt")).unwrap();
        let other = index.add_folder("/uydurma").unwrap();
        for i in 0..5000 {
            let file = FileInfo {
                folder_id: other,
                path: &format!("/uydurma/{i}.docx"),
                kind: DocKind::Docx,
                size: 1,
                modified_ms: 1,
                extractor_version: 1,
            };
            let page = |number| Page {
                place: Place::Paragraph { number },
                text: format!("{text} {i}"),
            };
            index
                .save_pages(&file, &(1..=5).map(page).collect::<Vec<_>>())
                .unwrap();
        }
        let reader = Index::open(&path).unwrap();
        let search = || {
            let start = Instant::now();
            reader.search("kira sozlesme", None, 50).unwrap();
            start.elapsed().as_secs_f64() * 1000.0
        };
        let summary = |mut times: Vec<f64>| {
            times.sort_by(f64::total_cmp);
            let at = |part: f64| times[(times.len() as f64 * part) as usize];
            format!("ortanca {:.0} ms, %95 {:.0} ms", at(0.5), at(0.95))
        };
        println!(
            "OLCUM arama, boştayken: {}",
            summary((0..40).map(|_| search()).collect())
        );

        index.add_folder(&env("FOSFOR_OLCUM").unwrap()).unwrap();
        let folders = index.list_folders().unwrap();
        let never = AtomicBool::new(false);
        let start = Instant::now();
        scan(&folders[1..], &mut index, &never, |_| {}).unwrap();
        println!("OLCUM tarama {:.1} sn", start.elapsed().as_secs_f64());

        let finished = AtomicBool::new(false);
        let start = Instant::now();
        let times = thread::scope(|scope| {
            let ocr = &case.ocr;
            let (index, never, finished) = (&mut index, &never, &finished);
            scope.spawn(move || {
                let mut first = true;
                read_scans(index, ocr, workers, never, |_, _| {
                    if std::mem::take(&mut first) {
                        println!("OLCUM listeleme {:.1} sn", start.elapsed().as_secs_f64());
                    }
                })
                .unwrap();
                finished.store(true, Ordering::Relaxed);
            });
            let mut times = Vec::new();
            while !finished.load(Ordering::Relaxed) {
                times.push(search());
                thread::sleep(Duration::from_millis(500));
            }
            times
        });
        println!(
            "OLCUM {workers} süreç, {} dpi: {:.0} sn, {:?}",
            case.ocr.dpi,
            start.elapsed().as_secs_f64(),
            index.ocr_counts().unwrap()
        );
        println!("OLCUM arama, OCR sürerken: {}", summary(times));
    }
}
