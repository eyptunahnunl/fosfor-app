//! Ekli klasörleri izler ve değişen yolları tarama kuyruğuna verir.
//!
//! İşletim sisteminin bildirimleri (`notify`) kesin değildir: biri kaçabilir, sırası
//! karışabilir, türü platforma göre değişir. Bu yüzden bir bildirimden yalnızca "bu yola
//! bak" sonucu çıkarılır; ne olduğuna tarama, diske bakarak karar verir. Kaçanları
//! aralıklı tam tarama yakalar.
//!
//! İzleme hiçbir dosyayı açmaz ve değiştirmez.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use notify::event::{CreateKind, ModifyKind, RemoveKind};
use notify::{Config, Event, EventKind, EventKindMask, RecommendedWatcher, RecursiveMode, Watcher};

use crate::scan::{Changes, doc_kind, has_skipped_name};
use crate::scanner::Scanner;

/// Bekleyen yol sayısı bunu aşarsa yollar bırakılır, bir tam tarama istenir. Bellek
/// sınırlı kalır; bu kadar çok yolda tam tarama daha yavaş değildir.
const MAX_PENDING: usize = 10_000;

#[derive(Debug, Clone, Copy)]
pub struct Timing {
    /// Bir yol, son bildiriminden bu kadar sonra işlenir. Art arda gelen kayıtlar tek
    /// okumaya iner, kopyalanması süren dosya yarımken okunmaz.
    pub quiet: Duration,
    /// Klasörlerin erişilebilirliği bu aralıkla denetlenir (çıkarılan ve takılan disk).
    pub check: Duration,
    /// Yedek tam taramanın aralığı.
    pub full: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Timing {
            quiet: Duration::from_secs(2),
            check: Duration::from_secs(30),
            full: Duration::from_secs(15 * 60),
        }
    }
}

enum Message {
    Event(notify::Result<Event>),
    Folders(Vec<PathBuf>),
    Stop,
    /// Testler için: şu an kaç klasör izleniyor?
    #[cfg(test)]
    CountWatched(Sender<usize>),
}

/// Arka plandaki izlemenin tutamacı. Bırakılınca (drop) izleme durur.
pub struct FolderWatcher {
    sender: Sender<Message>,
}

impl FolderWatcher {
    pub fn start(scanner: Scanner, timing: Timing) -> FolderWatcher {
        let (sender, messages) = channel();
        let events = sender.clone();
        let spawned = thread::Builder::new()
            .name("izleme".to_string())
            .spawn(move || Worker::new(scanner, timing, events).run(&messages));
        if let Err(error) = spawned {
            // Program izlemesiz de çalışır; açılış taraması ve "Yeniden tara" kalır.
            eprintln!("Klasör izleme başlatılamadı: {error}");
        }
        FolderWatcher { sender }
    }

    /// İzlenecek klasörlerin güncel listesini bildirir.
    pub fn set_folders(&self, folders: Vec<PathBuf>) {
        // İş parçacığı yoksa gönderilemez; izleme zaten çalışmıyordur.
        let _ = self.sender.send(Message::Folders(folders));
    }
}

#[cfg(test)]
impl FolderWatcher {
    pub fn count_watched(&self) -> usize {
        let (sender, answer) = channel();
        self.sender.send(Message::CountWatched(sender)).unwrap();
        answer.recv().unwrap()
    }
}

impl Drop for FolderWatcher {
    fn drop(&mut self) {
        let _ = self.sender.send(Message::Stop);
    }
}

struct Worker {
    scanner: Scanner,
    timing: Timing,
    folders: Folders,
    pending: Pending,
}

impl Worker {
    fn new(scanner: Scanner, timing: Timing, events: Sender<Message>) -> Worker {
        Worker {
            scanner,
            timing,
            folders: Folders::new(events),
            pending: Pending::default(),
        }
    }

    fn run(mut self, messages: &Receiver<Message>) {
        let start = Instant::now();
        let mut next_flush = None;
        let mut next_check = start + self.timing.check;
        let mut next_full = start + self.timing.full;
        loop {
            let wake = next_flush
                .unwrap_or(next_check)
                .min(next_check)
                .min(next_full);
            match messages.recv_timeout(wake.saturating_duration_since(Instant::now())) {
                Ok(Message::Event(event)) => self.handle(event),
                Ok(Message::Folders(paths)) => {
                    self.folders.set(paths);
                    self.check_folders(false);
                }
                #[cfg(test)]
                Ok(Message::CountWatched(answer)) => {
                    let states = self.folders.list.iter().map(|(_, state)| state);
                    let _ = answer.send(states.filter(|s| **s == FolderState::Watched).count());
                }
                Ok(Message::Stop) | Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => {}
            }

            let now = Instant::now();
            if next_flush.is_some_and(|at| now >= at) {
                let changes = self.pending.take_settled(now, self.timing.quiet);
                if !changes.is_empty() {
                    self.scanner.submit(changes);
                }
                next_flush = None;
            }
            if now >= next_check {
                self.check_folders(false);
                next_check = now + self.timing.check;
            }
            if now >= next_full {
                self.check_folders(true);
                if !self.folders.list.is_empty() {
                    self.scanner.rescan();
                }
                next_full = now + self.timing.full;
            }
            // Her bildirimde bütün liste gezilmesin diye belirli aralıkla bakılır.
            if next_flush.is_none() && !self.pending.paths.is_empty() {
                next_flush = Some(now + self.timing.quiet / 4);
            }
        }
    }

    /// Geri gelen veya yeni eklenen klasörün, izleme kurulmadan önceki değişiklikleri
    /// kaçmasın diye kendisi de işe eklenir.
    fn check_folders(&mut self, retry_failed: bool) {
        for path in self.folders.check(retry_failed) {
            self.pending.add(path, true, Instant::now());
        }
    }

    fn handle(&mut self, event: notify::Result<Event>) {
        let event = match event {
            Ok(event) => event,
            Err(error) => {
                // Örneğin ağ sürücüsü koptu. Sonraki denetimde yeniden kurulur.
                for path in &error.paths {
                    self.folders.lost(path);
                }
                return;
            }
        };
        if event.need_rescan() {
            // İşletim sisteminin kuyruğu taştı; neyin kaçtığı bilinmiyor.
            self.scanner.rescan();
            return;
        }
        let (moved, maybe_folder) = match event.kind {
            EventKind::Access(_) => return,
            EventKind::Create(CreateKind::File) => (false, false),
            EventKind::Remove(RemoveKind::File) => (true, false),
            EventKind::Create(_) => (false, true),
            EventKind::Remove(_) | EventKind::Modify(ModifyKind::Name(_)) => (true, true),
            EventKind::Modify(_) => (false, false),
            EventKind::Any | EventKind::Other => (false, true),
        };
        for path in event.paths {
            let Some(folder) = self.folders.containing(&path) else {
                continue;
            };
            if path == folder {
                if moved {
                    // Klasörün kendisi silindi veya taşındı; izleme artık ona bakmıyor.
                    self.folders.lost(&path);
                }
                continue;
            }
            let skipped = path.strip_prefix(folder).is_ok_and(has_skipped_name);
            if skipped || (!maybe_folder && doc_kind(&path).is_none()) {
                continue;
            }
            self.pending.add(path, maybe_folder, Instant::now());
        }
        if self.pending.paths.len() > MAX_PENDING {
            self.pending.paths.clear();
            self.scanner.rescan();
        }
    }
}

/// Sakinleşmesi beklenen yollar.
#[derive(Default)]
struct Pending {
    /// Yol → (son bildirim, klasörse içine de bakılsın mı)
    paths: HashMap<PathBuf, (Instant, bool)>,
}

impl Pending {
    fn add(&mut self, path: PathBuf, deep: bool, now: Instant) {
        let entry = self.paths.entry(path).or_insert((now, deep));
        entry.0 = now;
        entry.1 |= deep;
    }

    /// Son bildirimi en az `quiet` eski olan yolları alır. İçinde hâlâ değişen bir yol
    /// olan klasör bekletilir; yoksa kopyalanması süren dosya klasörle birlikte okunurdu.
    fn take_settled(&mut self, now: Instant, quiet: Duration) -> Changes {
        let is_settled = |last: Instant| now.saturating_duration_since(last) >= quiet;
        let busy: HashSet<PathBuf> = self
            .paths
            .iter()
            .filter(|(_, (last, _))| !is_settled(*last))
            .flat_map(|(path, _)| path.ancestors().map(Path::to_path_buf))
            .collect();
        self.paths
            .extract_if(|path, (last, _)| is_settled(*last) && !busy.contains(path))
            .map(|(path, (_, deep))| (path, deep))
            .collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum FolderState {
    Watched,
    /// Şu an erişilemiyor (çıkarılmış disk, silinmiş klasör).
    Unavailable,
    /// Erişiliyor ama izleme kurulamadı; yalnızca yedek taramayla güncellenir.
    Unwatchable,
}

struct Folders {
    list: Vec<(PathBuf, FolderState)>,
    /// Kurulamadıysa `None`: o zaman yalnızca yedek tarama çalışır.
    watcher: Option<RecommendedWatcher>,
    events: Sender<Message>,
}

impl Folders {
    fn new(events: Sender<Message>) -> Folders {
        Folders {
            list: Vec::new(),
            watcher: None,
            events,
        }
    }

    fn set(&mut self, paths: Vec<PathBuf>) {
        let old = std::mem::take(&mut self.list);
        for (path, state) in &old {
            if *state == FolderState::Watched && !paths.contains(path) {
                self.unwatch(path);
            }
        }
        self.list = paths
            .into_iter()
            .map(|path| {
                let known = old.iter().find(|(p, _)| *p == path);
                let state = known.map_or(FolderState::Unavailable, |(_, state)| *state);
                (path, state)
            })
            .collect();
    }

    fn containing(&self, path: &Path) -> Option<&Path> {
        self.list
            .iter()
            .map(|(folder, _)| folder.as_path())
            .find(|folder| path.starts_with(folder))
    }

    /// Yol ekli bir klasörün kendisiyse izlemesini bırakır; `check` yeniden kurar.
    fn lost(&mut self, path: &Path) {
        let Some(i) = self.list.iter().position(|(folder, _)| folder == path) else {
            return;
        };
        if self.list[i].1 == FolderState::Watched {
            self.unwatch(path);
        }
        self.list[i].1 = FolderState::Unavailable;
    }

    /// Klasörlerin durumunu denetler, gereken izlemeleri kurar veya kaldırır. Yeni
    /// erişilen klasörleri döner. `retry_failed`: daha önce kurulamayanlar da denensin.
    fn check(&mut self, retry_failed: bool) -> Vec<PathBuf> {
        let mut appeared = Vec::new();
        for i in 0..self.list.len() {
            let (path, state) = self.list[i].clone();
            let available = fs::read_dir(&path).is_ok();
            let try_watch = match state {
                FolderState::Watched => {
                    if !available {
                        self.unwatch(&path);
                    }
                    false
                }
                FolderState::Unavailable => available,
                FolderState::Unwatchable => available && retry_failed,
            };
            if !available {
                self.list[i].1 = FolderState::Unavailable;
            } else if try_watch {
                self.list[i].1 = if self.watch(&path) {
                    FolderState::Watched
                } else {
                    FolderState::Unwatchable
                };
                if state == FolderState::Unavailable {
                    appeared.push(path);
                }
            }
        }
        appeared
    }

    fn watch(&mut self, path: &Path) -> bool {
        if self.watcher.is_none() {
            let events = self.events.clone();
            let config = Config::default()
                // Tarama da sembolik bağları izlemez.
                .with_follow_symlinks(false)
                // Yalnızca değişiklikler: açma bildirimleri, kendi okumalarımızdan da gelirdi.
                .with_event_kinds(EventKindMask::CORE);
            let handler = move |event| {
                let _ = events.send(Message::Event(event));
            };
            self.watcher = RecommendedWatcher::new(handler, config).ok();
        }
        let Some(watcher) = &mut self.watcher else {
            return false;
        };
        let watched = watcher.watch(path, RecursiveMode::Recursive).is_ok();
        if !watched {
            // Alt klasörlerin bir kısmı izlemeye alınmış olabilir.
            self.unwatch(path);
        }
        watched
    }

    fn unwatch(&mut self, path: &Path) {
        if let Some(watcher) = &mut self.watcher {
            // Klasör silindiyse izlemesi kendiliğinden kalkmış olabilir; hata önemsiz.
            let _ = watcher.unwatch(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use notify::event::{DataChange, Flag, MetadataKind, RenameMode};

    use super::*;
    use crate::scanner::Work;

    const WAIT: Duration = Duration::from_secs(20);
    const HOUR: Duration = Duration::from_secs(3600);

    /// Uydurma bildirimlerle çalışan izleme; kuyruğa verilen işler kaydedilir.
    fn fake(timing: Timing, folder: &Path) -> (FolderWatcher, Receiver<Work>) {
        let (sender, works) = channel();
        let scanner = Scanner::new(
            0,
            move |work, _, _| {
                let _ = sender.send(work.clone());
                Ok(0)
            },
            |_| {},
        );
        let watcher = FolderWatcher::start(scanner, timing);
        watcher.set_folders(vec![folder.to_path_buf()]);
        (watcher, works)
    }

    fn quick() -> Timing {
        Timing {
            quiet: Duration::from_millis(200),
            check: HOUR,
            full: HOUR,
        }
    }

    fn send(watcher: &FolderWatcher, kind: EventKind, path: &Path) {
        let event = Event::new(kind).add_path(path.to_path_buf());
        watcher.sender.send(Message::Event(Ok(event))).unwrap();
    }

    const WRITTEN: EventKind = EventKind::Modify(ModifyKind::Data(DataChange::Any));
    const RENAMED: EventKind = EventKind::Modify(ModifyKind::Name(RenameMode::Any));

    // Klasör diskte yok: gerçek bildirim gelmez, yalnızca uydurulanlar işlenir.
    fn missing_folder() -> PathBuf {
        std::env::temp_dir().join("fosfor-olmayan-klasor")
    }

    #[test]
    fn repeated_writes_become_one_work() {
        let folder = missing_folder();
        let (watcher, works) = fake(quick(), &folder);
        for _ in 0..50 {
            send(&watcher, WRITTEN, &folder.join("a.docx"));
        }
        for name in ["not.txt", ".gizli/b.docx", "~$a.docx", "../dis.docx"] {
            send(&watcher, WRITTEN, &folder.join(name));
        }
        let access = EventKind::Access(notify::event::AccessKind::Any);
        send(&watcher, access, &folder.join("acildi.docx"));

        let expected = Changes::from([(folder.join("a.docx"), false)]);
        assert_eq!(works.recv_timeout(WAIT), Ok(Work::Changes(expected)));
        assert!(works.recv_timeout(Duration::from_millis(500)).is_err());
    }

    #[test]
    fn overflow_asks_for_a_full_scan_at_once() {
        let folder = missing_folder();
        let timing = Timing {
            quiet: HOUR,
            ..quick()
        };
        let (watcher, works) = fake(timing, &folder);
        let event = Event::new(EventKind::Other).set_flag(Flag::Rescan);
        watcher.sender.send(Message::Event(Ok(event))).unwrap();
        assert_eq!(works.recv_timeout(WAIT), Ok(Work::Full));

        // Bekleyen yollar çok birikince de tam taramaya dönülür.
        for i in 0..=MAX_PENDING {
            send(&watcher, WRITTEN, &folder.join(format!("{i}.docx")));
        }
        assert_eq!(works.recv_timeout(WAIT), Ok(Work::Full));
    }

    #[test]
    fn backup_scan_runs_periodically() {
        let timing = Timing {
            full: Duration::from_millis(50),
            ..quick()
        };
        let (_watcher, works) = fake(timing, &missing_folder());
        for _ in 0..3 {
            assert_eq!(works.recv_timeout(WAIT), Ok(Work::Full));
        }
    }

    #[test]
    fn possible_folders_are_looked_into() {
        let folder = missing_folder();
        let (watcher, works) = fake(quick(), &folder);
        send(&watcher, RENAMED, &folder.join("dava"));
        let metadata = EventKind::Modify(ModifyKind::Metadata(MetadataKind::Any));
        send(&watcher, metadata, &folder.join("baska"));

        let expected = Changes::from([(folder.join("dava"), true)]);
        assert_eq!(works.recv_timeout(WAIT), Ok(Work::Changes(expected)));
    }

    #[test]
    fn folder_waits_for_the_files_still_being_copied_into_it() {
        let quiet = Duration::from_secs(2);
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let paths = |changes: Changes| changes.into_keys().collect::<Vec<_>>();
        let mut pending = Pending::default();
        pending.add("/b/dava".into(), true, at(0));
        pending.add("/b/bitti.docx".into(), false, at(0));
        pending.add("/b/dava/buyuk.pdf".into(), false, at(1));

        assert!(pending.take_settled(at(1), quiet).is_empty());
        assert_eq!(
            paths(pending.take_settled(at(2), quiet)),
            [PathBuf::from("/b/bitti.docx")]
        );
        pending.add("/b/dava/buyuk.pdf".into(), false, at(3)); // kopyalama sürüyor
        assert!(pending.take_settled(at(4), quiet).is_empty());
        assert_eq!(pending.take_settled(at(5), quiet).len(), 2);
        assert!(pending.paths.is_empty());
    }

    fn watched(folders: &Folders) -> Vec<PathBuf> {
        let Some(watcher) = &folders.watcher else {
            return Vec::new();
        };
        let mut paths: Vec<_> = watcher
            .watched_paths()
            .unwrap()
            .into_iter()
            .map(|watched| watched.path)
            .collect();
        paths.sort();
        paths
    }

    #[test]
    fn watches_follow_the_folder_list_and_availability() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a"), dir.path().join("b"));
        fs::create_dir(&a).unwrap();
        let mut folders = Folders::new(channel().0);

        folders.set(vec![a.clone(), b.clone()]);
        assert_eq!(folders.check(false), [a.as_path()]);
        assert_eq!(watched(&folders), [a.as_path()]);
        assert!(folders.check(false).is_empty());

        // Disk takıldı.
        fs::create_dir(&b).unwrap();
        assert_eq!(folders.check(false), [b.as_path()]);
        assert_eq!(watched(&folders), [a.clone(), b.clone()]);

        // Klasör listeden kaldırıldı.
        folders.set(vec![b.clone()]);
        assert_eq!(watched(&folders), [b.as_path()]);

        // Disk çıkarıldı, sonra geri geldi.
        fs::remove_dir(&b).unwrap();
        assert!(folders.check(false).is_empty());
        assert!(watched(&folders).is_empty());
        fs::create_dir(&b).unwrap();
        assert_eq!(folders.check(false), [b.as_path()]);
        assert_eq!(watched(&folders), [b]);
    }

    #[test]
    fn unwatchable_folder_is_retried_only_when_asked() {
        let dir = tempfile::tempdir().unwrap();
        let mut folders = Folders::new(channel().0);
        folders.list = vec![(dir.path().to_path_buf(), FolderState::Unwatchable)];

        assert!(folders.check(false).is_empty());
        assert!(watched(&folders).is_empty());
        folders.check(true);
        assert_eq!(watched(&folders), [dir.path()]);
    }
}
