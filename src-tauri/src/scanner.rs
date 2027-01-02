//! Taramanın arka planda yönetimi: başlatma, yeniden isteme, duraklatma ve kapatma.
//!
//! Dosyaları gezen kod `scan.rs` içindedir. Burası Tauri'yi bilmez: taramayı yapan iş ve
//! durumu bildiren işlev dışarıdan verilir, böylece testlerde sahteleri kullanılır.
//!
//! Bütün okumalar tek kuyruktan ve tek iş parçacığından geçer. Kullanıcının beklediği
//! tarama görünürdür; klasör izlemeden gelen işler ve yedek tarama sessizdir, durum
//! `Idle` kalır. En sonda, başka iş yokken taranmış belgeler okunur (OCR).

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use serde::Serialize;

use crate::scan::{Changes, Progress};

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ScanState {
    Idle,
    Scanning,
}

/// docs/ARCHITECTURE.md içindeki `ScanStatus` ile aynıdır.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct ScanStatus {
    pub state: ScanState,
    pub done: u64,
    pub total: u64,
    /// Dizindeki okunamayan dosyalar.
    pub unreadable: u64,
}

/// Kuyruktan alınan iş.
#[derive(Debug, Clone, PartialEq)]
pub enum Work {
    /// Bütün klasörler.
    Full,
    /// Yalnızca bu yollar.
    Changes(Changes),
    /// Taranmış sayfaları okuma (OCR). Saatler sürebilir; başka iş gelince hemen bırakılır,
    /// o iş bitince kaldığı yerden sürer.
    Scans,
}

/// Bir işi baştan sona yapar ve dizindeki okunamayan dosya sayısını döner.
/// Bayrak `true` olunca yarıda bırakmalıdır.
type Job =
    dyn Fn(&Work, &AtomicBool, &mut dyn FnMut(Progress)) -> Result<u64, String> + Send + Sync;
type Notify = dyn Fn(ScanStatus) + Send + Sync;

/// Kopyası aynı taramayı yönetir; klasör izleme de bir kopyasını kullanır.
#[derive(Clone)]
pub struct Scanner {
    /// `Arc`: aynı veriyi tarama iş parçacığı da kullanır.
    shared: Arc<Shared>,
}

struct Shared {
    control: Mutex<Control>,
    /// `control` değişince bekleyenleri uyandırır.
    changed: Condvar,
    /// Süren taramaya "bırak" demek için. Yalnızca `control` kilitliyken değiştirilir.
    cancel: AtomicBool,
    job: Box<Job>,
    notify: Box<Notify>,
}

struct Control {
    status: ScanStatus,
    /// Tarama iş parçacığı çalışıyor mu?
    running: bool,
    /// Şu an yapılan iş görünür tarama mı?
    visible: bool,
    /// Şu an yapılan iş OCR mı?
    reading_scans: bool,
    /// OCR var mı? Varsa her taramadan sonra kuyruğa girer.
    ocr: bool,
    queue: Queue,
    /// `while_paused` içindeyiz; yeni iş başlatılmaz, kuyrukta bekler.
    paused: bool,
    /// Program kapanıyor; artık tarama başlatılmaz.
    closing: bool,
}

/// Bekleyen işler. Aynı türden istekler birleşir, kuyruk uzamaz.
#[derive(Default)]
struct Queue {
    full: bool,
    /// Tam taramayı kullanıcı mı bekliyor?
    visible: bool,
    changes: Changes,
    scans: bool,
}

impl Queue {
    fn is_empty(&self) -> bool {
        !self.full && self.changes.is_empty() && !self.scans
    }

    /// Sıradaki iş ve görünür olup olmadığı. Tam tarama, bekleyen tek tek yolları da kapsar.
    fn take(&mut self) -> Option<(Work, bool)> {
        // `take`: değeri alır, yerine boşunu bırakır.
        let queue = std::mem::take(self);
        if queue.full {
            Some((Work::Full, queue.visible))
        } else if !queue.changes.is_empty() {
            Some((Work::Changes(queue.changes), false))
        } else if queue.scans {
            Some((Work::Scans, false))
        } else {
            None
        }
    }

    fn add(&mut self, work: Work, visible: bool) {
        match work {
            Work::Full => {
                self.full = true;
                self.visible |= visible;
            }
            Work::Changes(changes) => {
                for (path, deep) in changes {
                    *self.changes.entry(path).or_default() |= deep;
                }
            }
            Work::Scans => self.scans = true,
        }
    }
}

impl Scanner {
    /// `notify` her durum değişikliğinde, sırası bozulmasın diye kilit altında çağrılır.
    /// Bu yüzden içinden `Scanner` işlevleri çağrılmamalıdır.
    pub fn new(
        unreadable: u64,
        job: impl Fn(&Work, &AtomicBool, &mut dyn FnMut(Progress)) -> Result<u64, String>
        + Send
        + Sync
        + 'static,
        notify: impl Fn(ScanStatus) + Send + Sync + 'static,
    ) -> Scanner {
        Scanner {
            shared: Arc::new(Shared {
                control: Mutex::new(Control {
                    status: ScanStatus {
                        state: ScanState::Idle,
                        done: 0,
                        total: 0,
                        unreadable,
                    },
                    running: false,
                    visible: false,
                    reading_scans: false,
                    ocr: false,
                    queue: Queue::default(),
                    paused: false,
                    closing: false,
                }),
                changed: Condvar::new(),
                cancel: AtomicBool::new(false),
                job: Box::new(job),
                notify: Box::new(notify),
            }),
        }
    }

    pub fn status(&self) -> ScanStatus {
        self.shared.lock().status
    }

    /// Taramayı başlatır ve beklemeden döner; döndüğünde durum `Scanning`dir.
    /// Tarama sürüyorsa bitince bir tane daha yapılır: o sırada eklenen klasör de taranır.
    pub fn start(&self) -> Result<(), String> {
        let mut control = self.shared.lock();
        if control.closing {
            return Ok(());
        }
        control.queue.add(Work::Full, true);
        if control.status.state == ScanState::Idle {
            self.shared.begin(&mut control);
        }
        if control.running && !control.visible {
            // Kullanıcı sessiz işin bitmesini beklemesin; tam tarama onu da kapsar.
            self.shared.cancel.store(true, Ordering::Relaxed);
        }
        self.launch(&mut control)
    }

    /// Değişen yolları sessizce işletir. İş sürüyorsa sırasını bekler.
    pub fn submit(&self, changes: Changes) {
        self.enqueue_quietly(Work::Changes(changes));
    }

    /// Bütün klasörleri sessizce tarar: izlemenin kaçırdıkları için yedek.
    pub fn rescan(&self) {
        self.enqueue_quietly(Work::Full);
    }

    /// Bundan sonra her taramanın ardından taranmış belgeler de okunur.
    pub fn enable_ocr(&self) {
        self.shared.lock().ocr = true;
    }

    /// Taranmış belgeleri okumayı başlatır; başka iş varsa sırasını bekler.
    pub fn read_scans(&self) {
        if self.shared.lock().ocr {
            self.enqueue_quietly(Work::Scans);
        }
    }

    pub fn is_reading_scans(&self) -> bool {
        self.shared.lock().reading_scans
    }

    /// Süren OCR'ı yarıda bıraktırır. İş kuyruğa geri döner; yeniden başlayınca durup
    /// durmayacağına kendisi bakar (duraklatma dizinde yazılıdır).
    pub fn interrupt_scans(&self) {
        let control = self.shared.lock();
        if control.reading_scans {
            self.shared.cancel.store(true, Ordering::Relaxed);
        }
    }

    fn enqueue_quietly(&self, work: Work) {
        let mut control = self.shared.lock();
        if control.closing {
            return;
        }
        if control.reading_scans && work != Work::Scans {
            self.shared.cancel.store(true, Ordering::Relaxed);
        }
        control.queue.add(work, false);
        if let Err(error) = self.launch(&mut control) {
            eprintln!("{error}");
        }
    }

    /// Süren taramayı iptal eder, durmasını bekler ve `action`ı tarama yokken çalıştırır.
    /// İptal edilen iş ve bu sırada istenenler sonra yapılır.
    pub fn while_paused<T>(&self, action: impl FnOnce() -> T) -> T {
        let shared = &self.shared;
        let mut control = shared.lock();
        // Aynı anda iki duraklatma olursa ikincisi sırasını bekler.
        while control.paused {
            control = shared.wait(control);
        }
        control.paused = true;
        if control.running {
            shared.cancel.store(true, Ordering::Relaxed);
        }
        while control.running {
            control = shared.wait(control);
        }
        drop(control); // `action` sürerken durum sorulabilsin

        let result = action();

        let mut control = shared.lock();
        control.paused = false;
        // Başlatılamazsa `launch` durumu `Idle` yapar; `action`ın sonucu yine geçerlidir.
        if let Err(error) = self.launch(&mut control) {
            eprintln!("{error}");
        }
        shared.changed.notify_all();
        result
    }

    /// Tarama dışında değişen sayıyı (örneğin klasör kaldırılınca) bildirir.
    /// Tarama sürüyorsa bir şey yapmaz; o bitince kesin sayıyı zaten bildirir.
    pub fn set_unreadable(&self, unreadable: u64) {
        let mut control = self.shared.lock();
        if control.status.state == ScanState::Idle {
            control.status.unreadable = unreadable;
            (self.shared.notify)(control.status);
        }
    }

    /// Program kapanırken çağrılır: taramayı iptal eder ve en çok `timeout` kadar bekler.
    /// Süre dolsa da dizin bozulmaz, yarım kalan yazma SQLite tarafından geri alınır.
    pub fn shut_down(&self, timeout: Duration) {
        let mut control = self.shared.lock();
        control.closing = true;
        self.shared.cancel.store(true, Ordering::Relaxed);
        let _ = self
            .shared
            .changed
            .wait_timeout_while(control, timeout, |control| control.running);
    }

    /// Bekleyen iş varsa ve engel yoksa tarama iş parçacığını başlatır.
    fn launch(&self, control: &mut Control) -> Result<(), String> {
        if control.running || control.paused || control.closing || control.queue.is_empty() {
            return Ok(());
        }
        let shared = Arc::clone(&self.shared);
        control.running = true;

        // `move`: iş parçacığı kendi `Arc` kopyasının sahibi olur.
        let spawned = thread::Builder::new()
            .name("tarama".to_string())
            .spawn(move || shared.run());
        if let Err(error) = spawned {
            control.running = false;
            control.queue = Queue::default();
            self.shared.finish(control);
            return Err(format!("Tarama başlatılamadı: {error}"));
        }
        Ok(())
    }
}

impl Shared {
    /// Başka bir iş parçacığı kilit elindeyken panik yaptıysa da devam edilir:
    /// buradaki alanlar tek tek yazılır, yarım kalmış bir hâlleri yoktur.
    fn lock(&self) -> MutexGuard<'_, Control> {
        self.control.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Kilidi bırakıp bir değişiklik bekler, uyanınca kilidi geri alır.
    fn wait<'a>(&self, control: MutexGuard<'a, Control>) -> MutexGuard<'a, Control> {
        self.changed
            .wait(control)
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn begin(&self, control: &mut Control) {
        control.status.state = ScanState::Scanning;
        control.status.done = 0;
        control.status.total = 0;
        (self.notify)(control.status);
    }

    /// Durum zaten `Idle` ise bir şey bildirmez.
    fn finish(&self, control: &mut Control) {
        if control.status.state != ScanState::Idle {
            control.status.state = ScanState::Idle;
            (self.notify)(control.status);
        }
    }

    /// Tarama iş parçacığının gövdesi. Kuyrukta iş kaldıkça sürer.
    fn run(&self) {
        let mut control = self.lock();
        while !control.paused && !control.closing {
            let Some((work, visible)) = control.queue.take() else {
                break;
            };
            control.visible = visible;
            control.reading_scans = work == Work::Scans;
            self.cancel.store(false, Ordering::Relaxed);
            if visible {
                self.begin(&mut control);
            }
            drop(control); // iş sürerken durum sorulabilsin, yeni iş eklenebilsin

            // Beklenmedik bir panik durumu sonsuza dek `Scanning` bırakmasın.
            let result = catch_unwind(AssertUnwindSafe(|| {
                (self.job)(&work, &self.cancel, &mut |progress| {
                    if visible {
                        self.report(progress);
                    } else if work == Work::Scans {
                        self.report_unreadable(progress.unreadable);
                    }
                })
            }))
            .unwrap_or_else(|_| Err("beklenmeyen hata".to_string()));

            control = self.lock();
            control.visible = false;
            control.reading_scans = false;
            if self.cancel.load(Ordering::Relaxed) {
                control.queue.add(work, visible); // yarım kaldı
            } else if control.ocr && work != Work::Scans {
                control.queue.add(Work::Scans, false);
            }
            let before = control.status.unreadable;
            match result {
                Ok(unreadable) => control.status.unreadable = unreadable,
                Err(error) => eprintln!("Tarama tamamlanamadı: {error}"),
            }
            if control.status.state == ScanState::Idle {
                // Sessiz iş: arayüz yalnızca sayı değiştiyse haber alır.
                if control.status.unreadable != before {
                    (self.notify)(control.status);
                }
            } else if !control.queue.visible {
                self.finish(&mut control);
            }
        }
        if control.closing {
            self.finish(&mut control);
        }
        control.running = false;
        self.changed.notify_all();
    }

    /// OCR uzun sürer; okunan belgeler bitmesi beklenmeden sayıdan düşer.
    fn report_unreadable(&self, unreadable: u64) {
        let mut control = self.lock();
        if control.status.state == ScanState::Idle && control.status.unreadable != unreadable {
            control.status.unreadable = unreadable;
            (self.notify)(control.status);
        }
    }

    fn report(&self, progress: Progress) {
        let mut control = self.lock();
        let status = &mut control.status;
        status.done = progress.done;
        status.total = progress.total;
        // Taramanın sayacı 0'dan başlar; önceki sayı tarama bitene kadar korunur.
        status.unreadable = status.unreadable.max(progress.unreadable);
        (self.notify)(*status);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicUsize;
    use std::sync::mpsc::{Receiver, Sender, channel};

    use super::*;

    const WAIT: Duration = Duration::from_secs(5);

    /// Elle yönetilen sahte tarama. Her tarama başlayınca `started`a yazar, sonra
    /// `finish`ten sonuç gelene veya iptal edilene kadar sürer.
    struct Fake {
        scanner: Arc<Scanner>,
        started: Receiver<Work>,
        finish: Sender<Result<u64, String>>,
        statuses: Receiver<ScanStatus>,
        cancelled: Arc<AtomicUsize>,
    }

    fn fake() -> Fake {
        let (started_tx, started) = channel();
        let (finish, finish_rx) = channel::<Result<u64, String>>();
        let (status_tx, statuses) = channel();
        let cancelled = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&cancelled);
        // `Receiver` iş parçacıkları arasında paylaşılamaz; `Mutex` bunu sağlar.
        let finish_rx = Mutex::new(finish_rx);

        let scanner = Scanner::new(
            0,
            move |work, cancel, on_progress| {
                on_progress(Progress::default());
                started_tx.send(work.clone()).unwrap();
                loop {
                    if cancel.load(Ordering::Relaxed) {
                        count.fetch_add(1, Ordering::Relaxed);
                        return Ok(0);
                    }
                    let message = finish_rx
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .recv_timeout(Duration::from_millis(5));
                    match message {
                        Ok(Err(text)) if text == "panik" => panic!("sahte panik"),
                        Ok(result) => return result,
                        Err(_) => {}
                    }
                }
            },
            move |status| {
                let _ = status_tx.send(status);
            },
        );
        Fake {
            scanner: Arc::new(scanner),
            started,
            finish,
            statuses,
            cancelled,
        }
    }

    impl Fake {
        fn wait_start(&self) -> Work {
            self.started.recv_timeout(WAIT).expect("tarama başlamadı")
        }

        /// Kuyruk boşalıp iş parçacığı durana kadar bekler.
        fn wait_stopped(&self) {
            let shared = &self.scanner.shared;
            let mut control = shared.lock();
            while control.running {
                control = shared.wait(control);
            }
        }

        /// `Idle` bildirimini bekler ve döner.
        fn wait_idle(&self) -> ScanStatus {
            loop {
                let status = self.statuses.recv_timeout(WAIT).expect("tarama bitmedi");
                if status.state == ScanState::Idle {
                    return status;
                }
            }
        }

        fn assert_not_started(&self) {
            assert!(
                self.started
                    .recv_timeout(Duration::from_millis(50))
                    .is_err()
            );
        }
    }

    #[test]
    fn start_returns_at_once_and_idle_is_reported_at_the_end() {
        let fake = fake();
        assert_eq!(fake.scanner.status().state, ScanState::Idle);

        fake.scanner.start().unwrap();
        assert_eq!(fake.scanner.status().state, ScanState::Scanning);
        fake.wait_start();
        fake.finish.send(Ok(3)).unwrap();

        assert_eq!(fake.wait_idle().unreadable, 3);
        assert_eq!(fake.scanner.status().state, ScanState::Idle);
    }

    #[test]
    fn second_start_scans_once_more_without_idle_in_between() {
        let fake = fake();
        fake.scanner.start().unwrap();
        fake.wait_start();
        // Kaç kez istenirse istensin tek bir ek tarama yapılır.
        fake.scanner.start().unwrap();
        fake.scanner.start().unwrap();
        fake.assert_not_started();

        fake.finish.send(Ok(1)).unwrap();
        fake.wait_start();
        assert!(
            fake.statuses
                .try_iter()
                .all(|status| status.state == ScanState::Scanning)
        );
        fake.finish.send(Ok(2)).unwrap();
        assert_eq!(fake.wait_idle().unreadable, 2);
        fake.assert_not_started();
        assert_eq!(fake.cancelled.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn pausing_cancels_the_scan_and_restarts_it() {
        let fake = fake();
        fake.scanner.start().unwrap();
        fake.wait_start();

        let result = fake.scanner.while_paused(|| {
            assert!(!fake.scanner.shared.lock().running);
            assert_eq!(fake.cancelled.load(Ordering::Relaxed), 1);
            "silindi"
        });

        assert_eq!(result, "silindi");
        fake.wait_start();
        assert!(
            fake.statuses
                .try_iter()
                .all(|status| status.state == ScanState::Scanning)
        );
        fake.finish.send(Ok(0)).unwrap();
        fake.wait_idle();
    }

    #[test]
    fn pausing_an_idle_scanner_does_not_start_a_scan() {
        let fake = fake();
        fake.scanner.while_paused(|| {});
        fake.assert_not_started();

        fake.scanner.set_unreadable(7);
        assert_eq!(fake.wait_idle().unreadable, 7);
    }

    #[test]
    fn start_during_a_pause_waits_for_its_end() {
        let fake = fake();
        fake.scanner.while_paused(|| {
            fake.scanner.start().unwrap();
            assert_eq!(fake.scanner.status().state, ScanState::Scanning);
            fake.assert_not_started();
        });
        fake.wait_start();
        fake.finish.send(Ok(0)).unwrap();
        fake.wait_idle();
    }

    #[test]
    fn simultaneous_pauses_do_not_overlap() {
        let fake = fake();
        fake.scanner.start().unwrap();
        fake.wait_start();
        let inside = AtomicUsize::new(0);
        // `scope`: iş parçacıkları bitmeden çıkılmaz, yerel değişkenler ödünç verilebilir.
        thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    fake.scanner.while_paused(|| {
                        assert_eq!(inside.fetch_add(1, Ordering::SeqCst), 0);
                        thread::sleep(Duration::from_millis(5));
                        inside.fetch_sub(1, Ordering::SeqCst);
                    })
                });
            }
        });
        assert_eq!(fake.scanner.status().state, ScanState::Scanning);
        fake.finish.send(Ok(0)).unwrap();
        fake.wait_idle();
    }

    #[test]
    fn error_and_panic_return_to_idle_and_scanning_still_works() {
        let fake = fake();
        for failure in ["dizin hatası", "panik"] {
            fake.scanner.start().unwrap();
            fake.wait_start();
            fake.finish.send(Err(failure.to_string())).unwrap();
            fake.wait_idle();
        }
        fake.scanner.start().unwrap();
        fake.wait_start();
        fake.finish.send(Ok(1)).unwrap();
        assert_eq!(fake.wait_idle().unreadable, 1);
    }

    #[test]
    fn shut_down_cancels_and_prevents_new_scans() {
        let fake = fake();
        fake.scanner.start().unwrap();
        fake.wait_start();
        fake.scanner.start().unwrap(); // bekleyen istek de düşer

        fake.scanner.shut_down(WAIT);

        assert_eq!(fake.cancelled.load(Ordering::Relaxed), 1);
        assert_eq!(fake.scanner.status().state, ScanState::Idle);
        fake.scanner.start().unwrap();
        fake.assert_not_started();
    }

    fn changes(names: &[&str]) -> Changes {
        names.iter().map(|name| (name.into(), false)).collect()
    }

    #[test]
    fn quiet_work_keeps_the_state_idle() {
        let fake = fake();
        fake.scanner.submit(changes(&["a"]));
        assert_eq!(fake.wait_start(), Work::Changes(changes(&["a"])));
        assert_eq!(fake.scanner.status().state, ScanState::Idle);

        // İş sürerken gelenler birleşip tek iş olur.
        fake.scanner.submit(changes(&["b"]));
        fake.scanner.submit(changes(&["b", "c"]));
        fake.finish.send(Ok(0)).unwrap();
        assert_eq!(fake.wait_start(), Work::Changes(changes(&["b", "c"])));

        // Okunamayan sayısı değişmedikçe bildirim yok, değişince `Idle` ile bir tane.
        fake.finish.send(Ok(4)).unwrap();
        fake.wait_stopped();
        let statuses: Vec<_> = fake.statuses.try_iter().collect();
        assert_eq!(statuses.len(), 1);
        assert_eq!(statuses[0], fake.scanner.status());
        assert_eq!(
            (statuses[0].state, statuses[0].unreadable),
            (ScanState::Idle, 4)
        );
    }

    #[test]
    fn changes_during_a_scan_wait_for_their_turn() {
        let fake = fake();
        fake.scanner.start().unwrap();
        assert_eq!(fake.wait_start(), Work::Full);
        fake.scanner.submit(changes(&["a"]));
        fake.assert_not_started();

        fake.finish.send(Ok(0)).unwrap();
        // Arayüz sessiz işi beklemeden taramanın bittiğini öğrenir.
        fake.wait_idle();
        assert_eq!(fake.wait_start(), Work::Changes(changes(&["a"])));
        fake.finish.send(Ok(0)).unwrap();
        fake.wait_stopped();
        assert_eq!(fake.cancelled.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn user_scan_replaces_quiet_work() {
        let fake = fake();
        fake.scanner.submit(changes(&["a"]));
        fake.wait_start();

        fake.scanner.start().unwrap();
        assert_eq!(fake.scanner.status().state, ScanState::Scanning);
        // Sessiz iş bırakılır; yarım kalan yolu tam tarama kapsar.
        assert_eq!(fake.wait_start(), Work::Full);
        assert_eq!(fake.cancelled.load(Ordering::Relaxed), 1);
        fake.finish.send(Ok(0)).unwrap();
        fake.wait_idle();
        fake.wait_stopped();
        fake.assert_not_started();
    }

    #[test]
    fn paused_quiet_work_is_done_afterwards() {
        let fake = fake();
        fake.scanner.submit(changes(&["a"]));
        fake.wait_start();
        fake.scanner
            .while_paused(|| fake.scanner.submit(changes(&["b"])));
        assert_eq!(fake.wait_start(), Work::Changes(changes(&["a", "b"])));

        fake.scanner.rescan();
        fake.finish.send(Ok(0)).unwrap();
        assert_eq!(fake.wait_start(), Work::Full);
        assert_eq!(fake.scanner.status().state, ScanState::Idle);
        fake.finish.send(Ok(0)).unwrap();
        fake.wait_stopped();
        assert!(fake.statuses.try_iter().next().is_none());
    }

    #[test]
    fn status_json_matches_the_contract() {
        let status = ScanStatus {
            state: ScanState::Scanning,
            done: 1,
            total: 2,
            unreadable: 3,
        };
        assert_eq!(
            serde_json::to_value(status).unwrap(),
            serde_json::json!({ "state": "scanning", "done": 1, "total": 2, "unreadable": 3 })
        );
    }

    #[test]
    fn scans_are_read_after_everything_else_and_give_way() {
        let fake = fake();
        fake.scanner.read_scans(); // OCR yokken bir şey yapmaz
        fake.assert_not_started();

        fake.scanner.enable_ocr();
        fake.scanner.start().unwrap();
        assert_eq!(fake.wait_start(), Work::Full);
        fake.finish.send(Ok(2)).unwrap();
        assert_eq!(fake.wait_idle().unreadable, 2);
        assert_eq!(fake.wait_start(), Work::Scans);
        assert!(fake.scanner.is_reading_scans());
        assert_eq!(fake.scanner.status().state, ScanState::Idle);

        // İzlemeden gelen iş OCR'ı beklemez; OCR sonra sürer.
        let changes = Changes::from([("/a".into(), false)]);
        fake.scanner.submit(changes.clone());
        assert_eq!(fake.wait_start(), Work::Changes(changes));
        assert_eq!(fake.cancelled.load(Ordering::Relaxed), 1);
        fake.finish.send(Ok(2)).unwrap();
        assert_eq!(fake.wait_start(), Work::Scans);

        // Görünür tarama da.
        fake.scanner.start().unwrap();
        assert_eq!(fake.scanner.status().state, ScanState::Scanning);
        assert_eq!(fake.wait_start(), Work::Full);
        fake.finish.send(Ok(2)).unwrap();
        assert_eq!(fake.wait_start(), Work::Scans);

        // Duraklatma işi bıraktırır; sıradaki çağrıda iş durumu kendisi görür.
        fake.scanner.interrupt_scans();
        assert_eq!(fake.wait_start(), Work::Scans);
        fake.finish.send(Ok(1)).unwrap();
        fake.wait_stopped();
        assert_eq!(fake.cancelled.load(Ordering::Relaxed), 3);
        assert!(!fake.scanner.is_reading_scans());
        assert_eq!(fake.scanner.status().unreadable, 1);
        fake.assert_not_started(); // kendi kendini yeniden kuyruğa koymaz
    }

    #[test]
    fn shut_down_does_not_wait_for_scans() {
        let fake = fake();
        fake.scanner.enable_ocr();
        fake.scanner.read_scans();
        assert_eq!(fake.wait_start(), Work::Scans);
        fake.scanner.shut_down(WAIT);
        assert!(!fake.scanner.shared.lock().running);
        fake.assert_not_started();
    }
}
