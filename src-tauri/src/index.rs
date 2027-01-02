//! Arama dizini: klasörler, dosyalar ve metinleri tek bir SQLite dosyasında durur.
//!
//! Dizin dosyası belgelerin metnini içerir, bu yüzden uygulamanın yerel veri
//! klasöründe tutulmalıdır. Yolu bu modül seçmez, çağıran verir.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::path::Path;

use rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ValueRef};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};
use serde::{Deserialize, Serialize};

use crate::extract::{ExtractError, Page, Place};
use crate::normalize::{Term, is_combining_mark, normalize, parse_query};
use crate::snippet::{Snippet, find_matches, snippets};

/// Arama sonucunda dosya başına gösterilen parça sayısı.
const SEARCH_SNIPPETS: usize = 3;
/// Önizlemede gösterilen en çok parça. Binlerce eşleşme arayüzü yavaşlatır.
const PREVIEW_SNIPPETS: usize = 500;
/// Saklanan en çok son arama ve son açılan belge.
const RECENT_SEARCHES: usize = 8;
const RECENT_FILES: usize = 8;
/// Bundan uzun sorgu (yanlışlıkla yapıştırılmış bir metin) son aramalara yazılmaz.
const LONGEST_RECENT_QUERY: usize = 200;

/// Şemayı bir sürüm ileri taşıyan SQL'ler, sırayla. İlki 0'dan 1'e geçirir.
/// Yayımlanmış bir adım değiştirilmez; yeni değişiklik sona yeni adım olarak eklenir.
const MIGRATIONS: &[&str] = &[
    SCHEMA_V1, SCHEMA_V2, SCHEMA_V3, SCHEMA_V4, SCHEMA_V5, SCHEMA_V6,
];

/// - `files.unreadable_reason` boşsa (NULL) dosya dizinlenmiştir, doluysa okunamamıştır.
/// - `*_fts` tabloları aramayı yapar. `content=''` metnin kopyasını saklamaz, yalnızca
///   kelime dizinini tutar; özgün metin `pages.text` içindedir. Satır numaraları
///   (rowid) `pages.id` ve `files.id` ile aynıdır.
/// - `remove_diacritics 0`: sadeleştirmeyi biz yaparız, SQLite ayrıca karışmasın.
/// - FTS tabloları yabancı anahtar desteklemez. Silinen satırların FTS karşılığını
///   tetikleyiciler temizler; klasörle birlikte silinenlerde de çalışırlar.
const SCHEMA_V1: &str = "
CREATE TABLE folders (
    id   INTEGER PRIMARY KEY,
    path TEXT NOT NULL UNIQUE
);

CREATE TABLE files (
    id                INTEGER PRIMARY KEY,
    folder_id         INTEGER NOT NULL REFERENCES folders(id) ON DELETE CASCADE,
    path              TEXT NOT NULL UNIQUE,
    name              TEXT NOT NULL,
    kind              TEXT NOT NULL,
    size              INTEGER NOT NULL,
    modified_ms       INTEGER NOT NULL,
    extractor_version INTEGER NOT NULL,
    unreadable_reason TEXT
);
CREATE INDEX files_folder ON files(folder_id);

CREATE TABLE pages (
    id      INTEGER PRIMARY KEY,
    file_id INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
    number  INTEGER NOT NULL,
    kind    TEXT NOT NULL,
    text    TEXT NOT NULL,
    UNIQUE (file_id, number)
);

CREATE VIRTUAL TABLE pages_fts USING fts5(
    text, content='', contentless_delete=1, tokenize='unicode61 remove_diacritics 0'
);
CREATE VIRTUAL TABLE names_fts USING fts5(
    name, content='', contentless_delete=1, tokenize='unicode61 remove_diacritics 0'
);

CREATE TRIGGER pages_deleted AFTER DELETE ON pages BEGIN
    DELETE FROM pages_fts WHERE rowid = old.id;
END;
CREATE TRIGGER files_deleted AFTER DELETE ON files BEGIN
    DELETE FROM names_fts WHERE rowid = old.id;
END;
";

/// Şu an okunan dosya. Okuma bitince satır silinir; program okurken çökerse kalır ve
/// sonraki tarama o dosyayı atlar. `files`tan ayrı durur ki dosyanın eski metni, yeniden
/// okunurken aranabilir kalsın.
const SCHEMA_V2: &str = "
CREATE TABLE reading (
    path              TEXT PRIMARY KEY,
    folder_id         INTEGER NOT NULL REFERENCES folders(id) ON DELETE CASCADE,
    kind              TEXT NOT NULL,
    size              INTEGER NOT NULL,
    modified_ms       INTEGER NOT NULL,
    extractor_version INTEGER NOT NULL
);
CREATE INDEX reading_folder ON reading(folder_id);
";

/// Başlangıç ekranı.
/// - `recent_searches`: `key` sadeleştirilmiş sorgudur, aynı arama iki kez durmaz.
///   Yeni satır en büyük `id`yi alır; sıra ondan gelir.
/// - `recent_files`: dosya dizinden düşünce satırı da silinir (`ON DELETE CASCADE`).
/// - `last_scan`: tek satırlık tablo.
const SCHEMA_V3: &str = "
CREATE TABLE recent_searches (
    id    INTEGER PRIMARY KEY,
    key   TEXT NOT NULL UNIQUE,
    query TEXT NOT NULL,
    total INTEGER NOT NULL
);
CREATE TABLE recent_files (
    file_id   INTEGER PRIMARY KEY REFERENCES files(id) ON DELETE CASCADE,
    opened_ms INTEGER NOT NULL
);
CREATE TABLE last_scan (
    id          INTEGER PRIMARY KEY CHECK (id = 1),
    finished_ms INTEGER NOT NULL
);
";

/// `Place`: parçanın sırası ile gösterilen numarası ayrılır. Excel'de her çalışma sayfası
/// 1. satırdan başladığı için numara dosyada yinelenebilir, sıra yinelenemez.
/// - Eski `number` sütunu `position` (sıra) olur, UNIQUE kuralı onunla gider.
/// - `kind`, `number`, `name` birlikte `Place`i tutar; türün kullanmadığı sütun NULL'dır.
/// - Eski kayıtlarda sıra ile numara aynıydı; kopyalamak yeter, belgeler yeniden okunmaz.
const SCHEMA_V4: &str = "
ALTER TABLE pages RENAME COLUMN number TO position;
ALTER TABLE pages ADD COLUMN number INTEGER;
ALTER TABLE pages ADD COLUMN name TEXT;
UPDATE pages SET number = position;
";

/// Okunmayan belgelerin sayısı. Bilerek yalnızca uzantı ve adet: dosya adı ve yolu yok.
const SCHEMA_V5: &str = "
CREATE TABLE unsupported (
    folder_id INTEGER NOT NULL REFERENCES folders(id) ON DELETE CASCADE,
    extension TEXT NOT NULL,
    count     INTEGER NOT NULL,
    PRIMARY KEY (folder_id, extension)
);
";

/// OCR kuyruğu. Dizinde durduğu için program kapanıp açılınca kaldığı yerden sürer.
/// - `ocr_files`: taranmış sayfası olup olmadığına bakılmış PDF'ler. Satırı olmayan veya
///   `version`ı eski olan PDF'e yeniden bakılır. Dosya değişince satır silinir.
/// - `ocr_files.attempts`: pdfium'a verilmeden önce artar, dönünce sıfırlanır. Program
///   pdfium içinde çökerse artmış kalır.
/// - `ocr_pages.state`: `waiting`, `done` (metni çıkmamış olabilir) veya `failed`.
/// - `pages.scanned`: metin OCR'dan geldi.
/// - PDF'te `position` sayfa numarasına eşitlenir: taranmış sayfa sonradan araya girer.
///   Önce eksi sayılara taşınır, çünkü iki sayfa bir an bile aynı sırada olamaz.
const SCHEMA_V6: &str = "
CREATE TABLE ocr_files (
    file_id  INTEGER PRIMARY KEY REFERENCES files(id) ON DELETE CASCADE,
    version  INTEGER NOT NULL DEFAULT 0,
    attempts INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE ocr_pages (
    file_id INTEGER NOT NULL REFERENCES ocr_files(file_id) ON DELETE CASCADE,
    number  INTEGER NOT NULL,
    state   TEXT NOT NULL DEFAULT 'waiting',
    PRIMARY KEY (file_id, number)
) WITHOUT ROWID;
CREATE TABLE ocr_settings (
    id     INTEGER PRIMARY KEY CHECK (id = 1),
    paused INTEGER NOT NULL
);
INSERT INTO ocr_settings VALUES (1, 0);
ALTER TABLE pages ADD COLUMN scanned INTEGER NOT NULL DEFAULT 0;
UPDATE pages SET position = -number WHERE kind = 'page' AND position <> number;
UPDATE pages SET position = number WHERE position < 0;
";

#[derive(Debug)]
pub enum IndexError {
    Database(rusqlite::Error),
    /// Dizini programın daha yeni bir sürümü yazmış.
    NewerSchema {
        found: usize,
        supported: usize,
    },
}

/// Kullanıcıya gösterilebilecek metin; `to_string()` bunu kullanır.
impl fmt::Display for IndexError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            IndexError::Database(error) => write!(f, "Arama dizini kullanılamadı: {error}"),
            IndexError::NewerSchema { found, supported } => write!(
                f,
                "Arama dizini programın daha yeni bir sürümüyle oluşturulmuş \
                 (dizin {found}, desteklenen {supported}). Lütfen programı güncelleyin."
            ),
        }
    }
}

impl std::error::Error for IndexError {}

/// Bu `From` sayesinde `?`, rusqlite hatasını kendiliğinden `IndexError`a çevirir.
impl From<rusqlite::Error> for IndexError {
    fn from(error: rusqlite::Error) -> Self {
        IndexError::Database(error)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DocKind {
    Docx,
    Pdf,
    Udf,
    Pptx,
    Xlsx,
    Txt,
    Csv,
}

/// Dizine yazılacak dosyanın bilgileri. `&'a str`: metinler kopyalanmaz, çağırandan
/// ödünç alınır.
#[derive(Debug, Clone, Copy)]
pub struct FileInfo<'a> {
    pub folder_id: i64,
    /// Tam yol. Dosya adı bundan çıkarılır.
    pub path: &'a str,
    pub kind: DocKind,
    pub size: u64,
    /// Unix zamanı, milisaniye.
    pub modified_ms: i64,
    /// Dosyayı okuyan `Extractor::version`.
    pub extractor_version: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Folder {
    pub id: i64,
    pub path: String,
    /// Okunamayanlar dahil.
    pub file_count: u64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Counts {
    /// Metni dizine girmiş dosyalar.
    pub indexed: u64,
    pub unreadable: u64,
}

/// Alanlar docs/ARCHITECTURE.md içindeki `SearchHit` ile aynıdır.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    pub file_id: i64,
    pub path: String,
    pub name: String,
    pub kind: DocKind,
    pub modified_ms: i64,
    /// Metindeki eşleşme sayısı; adı eşleşen dosyada 0.
    pub match_count: usize,
    pub snippets: Vec<Snippet>,
    pub name_only: bool,
    /// Belgenin en az bir sayfası OCR ile okundu.
    pub scanned: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    pub hits: Vec<SearchHit>,
    /// `limit` uygulanmadan önceki eşleşen dosya sayısı.
    pub total: usize,
    /// Dizindeki bütün dosyalar. Okunamayanlar da sayılır, çünkü adlarıyla aranırlar.
    pub indexed: u64,
}

/// Metninde en az bir terim geçen dosya.
#[derive(Default)]
struct TextMatch {
    /// bm25 toplamı; SQLite'ta daha küçük (daha eksi) olan daha iyi eşleşmedir.
    score: f64,
    page_ids: Vec<i64>,
}

pub struct Index {
    conn: Connection,
    /// Arama sonuçlarını etkileyen her yazmadan sonra çağrılır.
    on_change: Option<Box<dyn Fn() + Send>>,
}

impl Index {
    /// Dizini açar, dosya yoksa oluşturur. Üst klasör var olmalıdır.
    pub fn open(path: &Path) -> Result<Index, IndexError> {
        Index::prepare(Connection::open(path)?)
    }

    /// Diske yazmayan, kapanınca yok olan dizin. Testler içindir.
    pub fn open_in_memory() -> Result<Index, IndexError> {
        Index::prepare(Connection::open_in_memory()?)
    }

    fn prepare(mut conn: Connection) -> Result<Index, IndexError> {
        // Sürüm, dosyada herhangi bir şey değişmeden önce denetlenir.
        let version: usize = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if version > MIGRATIONS.len() {
            return Err(IndexError::NewerSchema {
                found: version,
                supported: MIGRATIONS.len(),
            });
        }

        // WAL: tarama yazarken başka bir bağlantı arama yapabilir.
        conn.pragma_update(None, "journal_mode", "WAL")?;
        // SQLite yabancı anahtarları her bağlantıda ayrıca açmayı ister.
        conn.pragma_update(None, "foreign_keys", true)?;
        // Silinen metnin üstüne sıfır yazılır. Yoksa kaldırılan klasördeki belgelerin
        // metni, yeri yeniden kullanılana kadar dizin dosyasında okunabilir kalırdı.
        conn.pragma_update(None, "secure_delete", true)?;

        for (done, sql) in MIGRATIONS.iter().enumerate().skip(version) {
            // Adım ve yeni sürüm numarası birlikte yazılır; yarıda kalırsa ikisi de geri alınır.
            let tx = conn.transaction()?;
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", done + 1)?;
            tx.commit()?;
        }
        Ok(Index {
            conn,
            on_change: None,
        })
    }

    /// Dosya eklenince, değişince veya silinince `action` çağrılır. Sık çağrılabilir ve
    /// dizin meşgulken çalışır; bu yüzden hemen dönmelidir.
    pub fn set_on_change(&mut self, action: impl Fn() + Send + 'static) {
        self.on_change = Some(Box::new(action));
    }

    fn changed(&self) {
        if let Some(action) = &self.on_change {
            action();
        }
    }

    /// Klasörü ekler ve kimliğini döner. Zaten ekliyse var olan kimlik döner.
    pub fn add_folder(&self, path: &str) -> Result<i64, IndexError> {
        // DO NOTHING satır döndürmez; etkisiz bir güncelleme var olan kimliği verir.
        let id = self.conn.query_row(
            "INSERT INTO folders (path) VALUES (?1)
             ON CONFLICT (path) DO UPDATE SET path = excluded.path
             RETURNING id",
            [path],
            |row| row.get(0),
        )?;
        Ok(id)
    }

    /// Klasörü bütün dosyalarıyla birlikte dizinden siler. Diskteki dosyalara dokunmaz.
    pub fn remove_folder(&self, id: i64) -> Result<(), IndexError> {
        self.conn
            .execute("DELETE FROM folders WHERE id = ?1", [id])?;
        self.changed();
        Ok(())
    }

    pub fn list_folders(&self) -> Result<Vec<Folder>, IndexError> {
        let mut statement = self.conn.prepare(
            "SELECT id, path, (SELECT count(*) FROM files WHERE folder_id = folders.id)
             FROM folders ORDER BY id",
        )?;
        let folders = statement
            .query_map([], |row| {
                Ok(Folder {
                    id: row.get(0)?,
                    path: row.get(1)?,
                    file_count: row.get(2)?,
                })
            })?
            // Satırlardan biri hatalıysa liste yerine o hata döner.
            .collect::<Result<_, _>>()?;
        Ok(folders)
    }

    /// Okunan dosyayı sayfalarıyla yazar ve kimliğini döner. Aynı yol daha önce
    /// yazıldıysa eskisinin yerine geçer, kimlik değişmez.
    pub fn save_pages(&mut self, file: &FileInfo, pages: &[Page]) -> Result<i64, IndexError> {
        // İşlem (transaction): `commit`e ulaşılamazsa hiçbir değişiklik kalmaz.
        let tx = self.conn.transaction()?;
        let file_id = replace_file(&tx, file, None)?;
        {
            // Hazırlanan SQL her sayfada yeniden kullanılır. Bu parantezler, `tx`i ödünç
            // alan sorguların `commit`ten önce kapanması içindir.
            let mut add_page = tx.prepare_cached(
                "INSERT INTO pages (file_id, position, kind, number, name, text)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?;
            let mut add_text =
                tx.prepare_cached("INSERT INTO pages_fts (rowid, text) VALUES (?1, ?2)")?;
            for (order, page) in (1..).zip(pages) {
                // PDF'te metinsiz sayfa atlanır ama sırası boş kalır: OCR metni oraya yazılır.
                let position = match page.place {
                    Place::Page { number } => number,
                    _ => order,
                };
                let (kind, number, name) = place_columns(&page.place);
                let page_id =
                    add_page.insert(params![file_id, position, kind, number, name, page.text])?;
                add_text.execute(params![page_id, searchable(&page.text)])?;
            }
        }
        tx.commit()?;
        self.changed();
        Ok(file_id)
    }

    /// Dosyayı okunamadı diye yazar ve kimliğini döner. Eski metni silinir ama
    /// dosya adıyla bulunabilir.
    pub fn save_unreadable(
        &mut self,
        file: &FileInfo,
        reason: ExtractError,
    ) -> Result<i64, IndexError> {
        let tx = self.conn.transaction()?;
        let file_id = replace_file(&tx, file, Some(reason))?;
        tx.commit()?;
        self.changed();
        Ok(file_id)
    }

    /// Dosyayı dizinden siler. Diskteki dosyaya dokunmaz.
    pub fn remove_file(&self, id: i64) -> Result<(), IndexError> {
        self.conn.execute("DELETE FROM files WHERE id = ?1", [id])?;
        self.changed();
        Ok(())
    }

    pub fn counts(&self) -> Result<Counts, IndexError> {
        // count(sütun) yalnızca dolu (NULL olmayan) satırları sayar.
        let counts = self.conn.query_row(
            "SELECT count(*) - count(unreadable_reason), count(unreadable_reason) FROM files",
            [],
            |row| {
                Ok(Counts {
                    indexed: row.get(0)?,
                    unreadable: row.get(1)?,
                })
            },
        )?;
        Ok(counts)
    }

    /// Terimlerin hepsi metninde veya adında geçen dosyaları bulur, en iyisi başta.
    /// Terimler aynı sayfada olmak zorunda değildir: kullanıcı sayfa değil belge arar.
    pub fn search(
        &self,
        query: &str,
        kind: Option<DocKind>,
        limit: usize,
    ) -> Result<SearchResult, IndexError> {
        let counts = self.counts()?;
        let mut result = SearchResult {
            hits: Vec::new(),
            total: 0,
            indexed: counts.indexed + counts.unreadable,
        };
        let terms = parse_query(query);
        let Some(files) = self.files_with_all_terms(&terms)? else {
            return Ok(result); // sorguda aranacak kelime yok
        };
        let mut text_matches = self.text_matches(&terms)?;

        let mut statement = self.conn.prepare_cached(
            "SELECT id, path, name, kind, modified_ms,
                    EXISTS (SELECT 1 FROM pages WHERE file_id = files.id AND scanned)
             FROM files WHERE ?1 IS NULL OR kind = ?1",
        )?;
        let mut rows = statement.query([kind.map(doc_kind_name)])?;
        while let Some(row) = rows.next()? {
            let file_id = row.get(0)?;
            if files.contains(&file_id) {
                result.hits.push(SearchHit {
                    file_id,
                    path: row.get(1)?,
                    name: row.get(2)?,
                    kind: row.get(3)?,
                    modified_ms: row.get(4)?,
                    match_count: 0,
                    snippets: Vec::new(),
                    name_only: !text_matches.contains_key(&file_id),
                    scanned: row.get(5)?,
                });
            }
        }

        // Önce metni eşleşenler (false < true), sonra iyi puan, sonra yeni dosya.
        // Kimlik en sonda: her şey eşitse de sıra aramadan aramaya değişmesin.
        result.hits.sort_by(|a, b| {
            let score = |hit: &SearchHit| text_matches.get(&hit.file_id).map_or(0.0, |m| m.score);
            a.name_only
                .cmp(&b.name_only)
                .then(score(a).total_cmp(&score(b)))
                .then(Reverse(a.modified_ms).cmp(&Reverse(b.modified_ms)))
                .then(a.file_id.cmp(&b.file_id))
        });
        result.total = result.hits.len();
        result.hits.truncate(limit);

        // Metinler yalnızca gösterilecek dosyalar için okunur.
        for hit in &mut result.hits {
            let Some(found) = text_matches.remove(&hit.file_id) else {
                continue;
            };
            for (page, scanned) in self.load_pages(found.page_ids)? {
                let matches = find_matches(&page.text, &terms);
                hit.match_count += matches.len();
                let room = SEARCH_SNIPPETS - hit.snippets.len();
                hit.snippets
                    .extend(snippets(&page, &matches, scanned, room));
            }
        }
        Ok(result)
    }

    /// Belgedeki eşleşen bütün cümleler, belge sırasıyla; en çok `PREVIEW_SNIPPETS` tane.
    pub fn preview(&self, file_id: i64, query: &str) -> Result<Vec<Snippet>, IndexError> {
        let terms = parse_query(query);
        let mut statement = self.conn.prepare_cached(
            "SELECT kind, number, name, text, scanned FROM pages WHERE file_id = ?1 ORDER BY position",
        )?;
        let mut rows = statement.query([file_id])?;

        let mut result = Vec::new();
        while let Some(row) = rows.next()? {
            let page = read_page(row)?;
            let room = PREVIEW_SNIPPETS - result.len();
            if room == 0 {
                break;
            }
            let matches = find_matches(&page.text, &terms);
            result.extend(snippets(&page, &matches, row.get(4)?, room));
        }
        Ok(result)
    }

    /// Dosyanın tam yolu; dizinde yoksa `None`.
    pub fn file_path(&self, id: i64) -> Result<Option<String>, IndexError> {
        let path = self
            .conn
            .query_row("SELECT path FROM files WHERE id = ?1", [id], |row| {
                row.get(0)
            })
            .optional()?;
        Ok(path)
    }

    /// Her terimin dosyalarını ayrı bulup kesiştirir. Terim yoksa `None` döner.
    fn files_with_all_terms(&self, terms: &[Term]) -> Result<Option<HashSet<i64>>, IndexError> {
        let mut statement = self.conn.prepare_cached(
            "SELECT pages.file_id FROM pages_fts JOIN pages ON pages.id = pages_fts.rowid
             WHERE pages_fts MATCH ?1
             UNION
             SELECT rowid FROM names_fts WHERE names_fts MATCH ?1",
        )?;
        let mut common: Option<HashSet<i64>> = None;
        for term in terms {
            let files: HashSet<i64> = statement
                .query_map([match_expression(term)], |row| row.get(0))?
                .collect::<Result<_, _>>()?;
            common = Some(match common {
                None => files,
                Some(previous) => previous.intersection(&files).copied().collect(),
            });
        }
        Ok(common)
    }

    /// Terimlerden en az biri geçen sayfalar, dosyalarına göre toplanmış.
    fn text_matches(&self, terms: &[Term]) -> Result<HashMap<i64, TextMatch>, IndexError> {
        let any_term: Vec<String> = terms.iter().map(match_expression).collect();
        // `rank`, FTS5'in hazır bm25 puanıdır.
        let mut statement = self.conn.prepare_cached(
            "SELECT pages.file_id, pages.id, pages_fts.rank
             FROM pages_fts JOIN pages ON pages.id = pages_fts.rowid
             WHERE pages_fts MATCH ?1",
        )?;
        let mut rows = statement.query([any_term.join(" OR ")])?;
        let mut files: HashMap<i64, TextMatch> = HashMap::new();
        while let Some(row) = rows.next()? {
            let found = files.entry(row.get(0)?).or_default();
            found.page_ids.push(row.get(1)?);
            found.score += row.get::<_, f64>(2)?;
        }
        Ok(files)
    }

    /// Sayfalar ve OCR ile okunup okunmadıkları.
    fn load_pages(&self, ids: Vec<i64>) -> Result<Vec<(Page, bool)>, IndexError> {
        let mut statement = self.conn.prepare_cached(
            "SELECT kind, number, name, text, position, scanned FROM pages WHERE id = ?1",
        )?;
        let mut pages: Vec<(u32, Page, bool)> = Vec::new();
        for id in ids {
            pages.push(
                statement.query_row([id], |row| Ok((row.get(4)?, read_page(row)?, row.get(5)?)))?,
            );
        }
        pages.sort_by_key(|(position, _, _)| *position);
        Ok(pages
            .into_iter()
            .map(|(_, page, scanned)| (page, scanned))
            .collect())
    }
}

/// Terimin FTS5 sorgu dilindeki karşılığı:
/// `("alacak"* OR "alacag"*)` veya `"kira sozlesmesi"`.
fn match_expression(term: &Term) -> String {
    match term {
        Term::Prefix(variants) => {
            let parts: Vec<String> = variants.iter().map(|v| quoted(v) + "*").collect();
            format!("({})", parts.join(" OR "))
        }
        Term::Phrase(words) => quoted(&words.join(" ")),
    }
}

/// Çift tırnak içindeki metni FTS5 komut saymaz. İçerideki tırnak iki kez yazılarak
/// kaçırılır; `parse_query` tırnak bırakmaz ama güvenlik ona bağlı olmasın.
fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('"', "\"\""))
}

/// Dosya satırını ve aranabilir adını yazar, eski sayfalarını siler. Kimlik korunur;
/// böylece arayüzdeki bir sonuç, dosya yeniden okunduktan sonra da açılabilir.
fn replace_file(
    tx: &Transaction,
    file: &FileInfo,
    reason: Option<ExtractError>,
) -> Result<i64, IndexError> {
    // Yolun sonunda ad yoksa (beklenmez) yolun kendisi ad sayılır.
    let name = Path::new(file.path)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(file.path);

    let id: i64 = tx.query_row(
        "INSERT INTO files (folder_id, path, name, kind, size, modified_ms,
                            extractor_version, unreadable_reason)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT (path) DO UPDATE SET
            folder_id = excluded.folder_id,
            name = excluded.name,
            kind = excluded.kind,
            size = excluded.size,
            modified_ms = excluded.modified_ms,
            extractor_version = excluded.extractor_version,
            unreadable_reason = excluded.unreadable_reason
         RETURNING id",
        params![
            file.folder_id,
            file.path,
            name,
            doc_kind_name(file.kind),
            file.size,
            file.modified_ms,
            file.extractor_version,
            reason.map(reason_name),
        ],
        |row| row.get(0),
    )?;

    tx.execute("DELETE FROM pages WHERE file_id = ?1", [id])?;
    // Değişen dosyanın taranmış sayfaları yeniden belirlenir.
    tx.execute("DELETE FROM ocr_files WHERE file_id = ?1", [id])?;
    tx.execute("DELETE FROM names_fts WHERE rowid = ?1", [id])?;
    tx.execute(
        "INSERT INTO names_fts (rowid, name) VALUES (?1, ?2)",
        params![id, searchable(name)],
    )?;
    Ok(id)
}

/// Metnin FTS'e yazılan hâli. Ayrışık yazılmış harflerin (g + işaret) kelimeyi
/// bozmaması için işaretler atılır; burada konum korumak gerekmez.
fn searchable(text: &str) -> String {
    normalize(text)
        .chars()
        .filter(|&c| !is_combining_mark(c))
        .collect()
}

// Veritabanındaki karşılıklar. Değişirlerse eski kayıtlar için göç gerekir.

fn doc_kind_name(kind: DocKind) -> &'static str {
    match kind {
        DocKind::Docx => "docx",
        DocKind::Pdf => "pdf",
        DocKind::Udf => "udf",
        DocKind::Pptx => "pptx",
        DocKind::Xlsx => "xlsx",
        DocKind::Txt => "txt",
        DocKind::Csv => "csv",
    }
}

/// `row.get()` bu tanım sayesinde doğrudan `DocKind` döndürebilir.
impl FromSql for DocKind {
    fn column_result(value: ValueRef) -> FromSqlResult<Self> {
        match value.as_str()? {
            "docx" => Ok(DocKind::Docx),
            "pdf" => Ok(DocKind::Pdf),
            "udf" => Ok(DocKind::Udf),
            "pptx" => Ok(DocKind::Pptx),
            "xlsx" => Ok(DocKind::Xlsx),
            "txt" => Ok(DocKind::Txt),
            "csv" => Ok(DocKind::Csv),
            _ => Err(FromSqlError::InvalidType),
        }
    }
}

/// `pages` tablosunun `kind`, `number` ve `name` sütunları. Tersi `read_page`dedir.
fn place_columns(place: &Place) -> (&'static str, Option<u32>, Option<&str>) {
    match place {
        Place::Page { number } => ("page", Some(*number), None),
        Place::Paragraph { number } => ("paragraph", Some(*number), None),
        Place::Slide { number } => ("slide", Some(*number), None),
        Place::SlideNotes { number } => ("slide_notes", Some(*number), None),
        // as_deref: `&Option<String>` yerine, metni kopyalamadan `Option<&str>` verir.
        Place::Row { sheet, number } => ("row", Some(*number), sheet.as_deref()),
        Place::Section { name } => ("section", None, Some(name)),
        Place::None => ("none", None, None),
    }
}

/// Sorgunun ilk dört sütunu sırayla `kind, number, name, text` olmalıdır.
fn read_page(row: &Row) -> rusqlite::Result<Page> {
    let kind: String = row.get(0)?;
    let place = match kind.as_str() {
        "page" => Place::Page {
            number: row.get(1)?,
        },
        "paragraph" => Place::Paragraph {
            number: row.get(1)?,
        },
        "slide" => Place::Slide {
            number: row.get(1)?,
        },
        "slide_notes" => Place::SlideNotes {
            number: row.get(1)?,
        },
        "row" => Place::Row {
            sheet: row.get(2)?,
            number: row.get(1)?,
        },
        "section" => Place::Section { name: row.get(2)? },
        "none" => Place::None,
        _ => return Err(FromSqlError::InvalidType.into()),
    };
    Ok(Page {
        place,
        text: row.get(3)?,
    })
}

fn reason_name(reason: ExtractError) -> &'static str {
    match reason {
        ExtractError::Encrypted => "encrypted",
        ExtractError::Corrupt => "corrupt",
        ExtractError::NoText => "no_text",
        ExtractError::Io => "io",
        ExtractError::OnlineOnly => "online_only",
        ExtractError::OcrFailed => "ocr_failed",
    }
}

/// Dizindeki bir dosyanın, yeniden okunup okunmayacağını belirleyen bilgileri.
#[derive(Debug, Clone, PartialEq)]
pub struct FileStamp {
    pub id: i64,
    pub path: String,
    pub size: u64,
    pub modified_ms: i64,
    pub extractor_version: u32,
    /// `ExtractError` adı (`corrupt` gibi); okunan dosyada `None`.
    pub unreadable_reason: Option<String>,
}

/// Alanlar docs/ARCHITECTURE.md içindeki `UnreadableFile` ile aynıdır.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnreadableFile {
    pub file_id: i64,
    pub path: String,
    pub name: String,
    /// `ExtractError` adı (`corrupt` gibi).
    pub reason: String,
}

// İkinci bir `impl` bloğu: tarama için eklenen sorgular.
impl Index {
    /// Dosya okuyucuya verilmeden önce çağrılır. Okuma nasıl biterse bitsin ardından
    /// `unmark_reading` çağrılmalıdır.
    pub fn mark_reading(&self, file: &FileInfo) -> Result<(), IndexError> {
        self.conn.execute(
            "INSERT OR REPLACE INTO reading
                (path, folder_id, kind, size, modified_ms, extractor_version)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                file.path,
                file.folder_id,
                doc_kind_name(file.kind),
                file.size,
                file.modified_ms,
                file.extractor_version,
            ],
        )?;
        Ok(())
    }

    pub fn unmark_reading(&self, path: &str) -> Result<(), IndexError> {
        self.conn
            .execute("DELETE FROM reading WHERE path = ?1", [path])?;
        Ok(())
    }

    /// Program normal kapanırken yarıda kalan okuma dosyanın suçu değildir; işaret silinir.
    pub fn forget_reading(&self) -> Result<(), IndexError> {
        self.conn.execute("DELETE FROM reading", [])?;
        Ok(())
    }

    /// İşareti kalmış dosyaları bozuk diye kaydeder: program onları okurken kapanmış.
    /// Dosya değişmedikçe yeniden okunmaz. Tarama başlarken çağrılır.
    pub fn fail_unfinished(&mut self) -> Result<(), IndexError> {
        let tx = self.conn.transaction()?;
        {
            let mut statement = tx.prepare(
                "SELECT path, folder_id, kind, size, modified_ms, extractor_version FROM reading",
            )?;
            let mut rows = statement.query([])?;
            while let Some(row) = rows.next()? {
                let path: String = row.get(0)?;
                let file = FileInfo {
                    path: &path,
                    folder_id: row.get(1)?,
                    kind: row.get(2)?,
                    size: row.get(3)?,
                    modified_ms: row.get(4)?,
                    extractor_version: row.get(5)?,
                };
                replace_file(&tx, &file, Some(ExtractError::Corrupt))?;
            }
        }
        let failed = tx.execute("DELETE FROM reading", [])?;
        tx.commit()?;
        if failed > 0 {
            self.changed();
        }
        Ok(())
    }

    /// Okunamayan dosyalar, yola göre sıralı.
    pub fn list_unreadable(&self) -> Result<Vec<UnreadableFile>, IndexError> {
        let mut statement = self.conn.prepare(
            "SELECT id, path, name, unreadable_reason FROM files
             WHERE unreadable_reason IS NOT NULL ORDER BY path",
        )?;
        let files = statement
            .query_map([], |row| {
                Ok(UnreadableFile {
                    file_id: row.get(0)?,
                    path: row.get(1)?,
                    name: row.get(2)?,
                    reason: row.get(3)?,
                })
            })?
            .collect::<Result<_, _>>()?;
        Ok(files)
    }

    /// Klasöre ait dosyalar.
    pub fn file_stamps(&self, folder_id: i64) -> Result<Vec<FileStamp>, IndexError> {
        let mut statement = self.conn.prepare(
            "SELECT id, path, size, modified_ms, extractor_version, unreadable_reason
             FROM files WHERE folder_id = ?1",
        )?;
        let stamps = statement
            .query_map([folder_id], |row| {
                Ok(FileStamp {
                    id: row.get(0)?,
                    path: row.get(1)?,
                    size: row.get(2)?,
                    modified_ms: row.get(3)?,
                    extractor_version: row.get(4)?,
                    unreadable_reason: row.get(5)?,
                })
            })?
            .collect::<Result<_, _>>()?;
        Ok(stamps)
    }
}

/// Alanlar docs/ARCHITECTURE.md içindeki `RecentSearch` ile aynıdır.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RecentSearch {
    pub query: String,
    /// Arandığında bulunan belge sayısı.
    pub total: u64,
}

/// Alanlar docs/ARCHITECTURE.md içindeki `RecentFile` ile aynıdır.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentFile {
    pub file_id: i64,
    pub path: String,
    pub name: String,
    pub kind: DocKind,
    pub opened_ms: i64,
}

/// Alanlar docs/ARCHITECTURE.md içindeki `IndexSummary` ile aynıdır.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexSummary {
    /// Okunamayanlar dahil: onlar da adlarıyla aranır.
    pub indexed: u64,
    pub unreadable: u64,
    /// Son tamamlanan tam tarama; hiç olmadıysa `None`.
    pub last_scan_ms: Option<i64>,
}

// Başlangıç ekranının sorguları. Sorgular müvekkil bilgisi içerebilir: günlüğe ve hata
// metnine yazılmaz. SQLite hataları bağlanan değerleri içermez.
impl Index {
    /// Aramayı listenin başına yazar. Aranacak kelimesi olmayan sorgu yazılmaz.
    pub fn add_recent_search(&mut self, query: &str, total: u64) -> Result<(), IndexError> {
        let query = query.trim();
        if parse_query(query).is_empty() || query.chars().count() > LONGEST_RECENT_QUERY {
            return Ok(());
        }
        // "Kıdem  Tazminatı" ile "kidem tazminati" aynı aramadır.
        let key = searchable(query)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");

        let tx = self.conn.transaction()?;
        // Eskisi silinip yeniden eklenir: en yeni `id`yi alır, yani üste çıkar.
        tx.execute("DELETE FROM recent_searches WHERE key = ?1", [&key])?;
        tx.execute(
            "INSERT INTO recent_searches (key, query, total) VALUES (?1, ?2, ?3)",
            params![key, query, total],
        )?;
        tx.execute(
            "DELETE FROM recent_searches WHERE id NOT IN
                (SELECT id FROM recent_searches ORDER BY id DESC LIMIT ?1)",
            [RECENT_SEARCHES],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// En yeni başta.
    pub fn recent_searches(&self) -> Result<Vec<RecentSearch>, IndexError> {
        let mut statement = self
            .conn
            .prepare("SELECT query, total FROM recent_searches ORDER BY id DESC")?;
        let searches = statement
            .query_map([], |row| {
                Ok(RecentSearch {
                    query: row.get(0)?,
                    total: row.get(1)?,
                })
            })?
            .collect::<Result<_, _>>()?;
        Ok(searches)
    }

    /// Son aramaları diskte iz bırakmadan siler. `secure_delete` silinen yerin üstüne
    /// yazar; eski kopyalar WAL dosyasında kaldığı için o da ana dosyaya işlenip boşaltılır.
    /// Dizin o sırada meşgulse boşaltma program kapanırken olur.
    pub fn clear_recent_searches(&self) -> Result<(), IndexError> {
        self.conn.execute("DELETE FROM recent_searches", [])?;
        // Bu PRAGMA bir sonuç satırı döndürür; bu yüzden `query_row`.
        self.conn
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
        Ok(())
    }

    /// Belgenin açıldığını yazar. Dizinde olmayan kimlik hatadır.
    pub fn record_opened(&self, file_id: i64, now_ms: i64) -> Result<(), IndexError> {
        self.conn.execute(
            "INSERT OR REPLACE INTO recent_files (file_id, opened_ms) VALUES (?1, ?2)",
            params![file_id, now_ms],
        )?;
        self.conn.execute(
            "DELETE FROM recent_files WHERE file_id NOT IN
                (SELECT file_id FROM recent_files ORDER BY opened_ms DESC LIMIT ?1)",
            [RECENT_FILES],
        )?;
        Ok(())
    }

    /// En son açılan başta.
    pub fn recent_files(&self) -> Result<Vec<RecentFile>, IndexError> {
        let mut statement = self.conn.prepare(
            "SELECT files.id, files.path, files.name, files.kind, recent_files.opened_ms
             FROM recent_files JOIN files ON files.id = recent_files.file_id
             ORDER BY recent_files.opened_ms DESC",
        )?;
        let files = statement
            .query_map([], |row| {
                Ok(RecentFile {
                    file_id: row.get(0)?,
                    path: row.get(1)?,
                    name: row.get(2)?,
                    kind: row.get(3)?,
                    opened_ms: row.get(4)?,
                })
            })?
            .collect::<Result<_, _>>()?;
        Ok(files)
    }

    pub fn set_last_scan(&self, finished_ms: i64) -> Result<(), IndexError> {
        self.conn.execute(
            "INSERT OR REPLACE INTO last_scan (id, finished_ms) VALUES (1, ?1)",
            [finished_ms],
        )?;
        Ok(())
    }

    pub fn summary(&self) -> Result<IndexSummary, IndexError> {
        let counts = self.counts()?;
        let last_scan_ms = self
            .conn
            .query_row("SELECT finished_ms FROM last_scan", [], |row| row.get(0))
            .optional()?;
        Ok(IndexSummary {
            indexed: counts.indexed + counts.unreadable,
            unreadable: counts.unreadable,
            last_scan_ms,
        })
    }
}

/// Alanlar docs/ARCHITECTURE.md içindeki `UnsupportedCount` ile aynıdır.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct UnsupportedCount {
    /// Noktasız ve küçük harfle: `doc`.
    pub extension: String,
    pub count: u64,
}

impl Index {
    /// Klasörün sayımını verilenle değiştirir.
    pub fn set_unsupported(
        &mut self,
        folder_id: i64,
        counts: &[(&str, u64)],
    ) -> Result<(), IndexError> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM unsupported WHERE folder_id = ?1", [folder_id])?;
        for (extension, count) in counts {
            tx.execute(
                "INSERT INTO unsupported (folder_id, extension, count) VALUES (?1, ?2, ?3)",
                params![folder_id, extension, count],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Bütün klasörlerin toplamı, en çok olan başta.
    pub fn unsupported_summary(&self) -> Result<Vec<UnsupportedCount>, IndexError> {
        let mut statement = self.conn.prepare(
            "SELECT extension, sum(count) FROM unsupported
             GROUP BY extension ORDER BY sum(count) DESC, extension",
        )?;
        let counts = statement
            .query_map([], |row| {
                Ok(UnsupportedCount {
                    extension: row.get(0)?,
                    count: row.get(1)?,
                })
            })?
            .collect::<Result<_, _>>()?;
        Ok(counts)
    }
}

/// Taranmış sayfası okunacak bir PDF.
#[derive(Debug, Clone, PartialEq)]
pub struct ScannedFile {
    pub id: i64,
    pub path: String,
    pub size: u64,
    pub modified_ms: i64,
}

/// Kuyruktaki belge ve sayfa sayıları.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct OcrCounts {
    pub files_done: u64,
    pub files_waiting: u64,
    pub pages_done: u64,
    pub pages_waiting: u64,
}

/// Bir sayfanın OCR sonucu.
#[derive(Debug, Clone, PartialEq)]
pub enum OcrPage {
    /// Metin boş olabilir: sayfada yazı yok.
    Read(String),
    Failed,
}

/// Hiç sayfası okunamamış belgede bu kadar hatadan sonra kalan sayfalar denenmez.
const MAX_FAILED_PAGES: u64 = 5;
/// Program bir belgeyi çizerken bu kadar kez kapandıysa belge bir daha denenmez. Bir kez
/// kapanmak elektrik kesintisi de olabilir.
const MAX_ATTEMPTS: u64 = 2;

// OCR kuyruğunun sorguları.
impl Index {
    /// Taranmış sayfası olup olmadığına henüz bakılmamış PDF'ler, en yeni belge başta.
    /// Şifreli, bozuk veya erişilemeyen dosyalar alınmaz.
    pub fn ocr_candidates(&self, version: u32) -> Result<Vec<ScannedFile>, IndexError> {
        self.scanned_files(
            "SELECT files.id, path, size, modified_ms
             FROM files LEFT JOIN ocr_files ON ocr_files.file_id = files.id
             WHERE kind = 'pdf'
               AND coalesce(unreadable_reason, 'no_text') IN ('no_text', 'ocr_failed')
               AND coalesce(version, 0) <> ?1
             ORDER BY modified_ms DESC, files.id",
            version,
        )
    }

    /// Okunmayı bekleyen sayfası olan belgeler, en yenisi başta.
    pub fn ocr_waiting_files(&self, version: u32) -> Result<Vec<ScannedFile>, IndexError> {
        self.scanned_files(
            "SELECT id, path, size, modified_ms FROM files
             WHERE id IN (SELECT file_id FROM ocr_pages JOIN ocr_files USING (file_id)
                          WHERE state = 'waiting' AND version = ?1)
             ORDER BY modified_ms DESC, id",
            version,
        )
    }

    fn scanned_files(&self, sql: &str, version: u32) -> Result<Vec<ScannedFile>, IndexError> {
        let mut statement = self.conn.prepare(sql)?;
        let files = statement
            .query_map([version], |row| {
                Ok(ScannedFile {
                    id: row.get(0)?,
                    path: row.get(1)?,
                    size: row.get(2)?,
                    modified_ms: row.get(3)?,
                })
            })?
            .collect::<Result<_, _>>()?;
        Ok(files)
    }

    /// Belgenin `after` numarasından sonra bekleyen ilk sayfası.
    pub fn ocr_next_page(&self, file_id: i64, after: u32) -> Result<Option<u32>, IndexError> {
        let mut statement = self.conn.prepare_cached(
            "SELECT min(number) FROM ocr_pages
             WHERE file_id = ?1 AND state = 'waiting' AND number > ?2",
        )?;
        Ok(statement.query_row([file_id, i64::from(after)], |row| row.get(0))?)
    }

    /// Metni PDF'in kendisinden gelen sayfalar.
    pub fn text_pages(&self, file_id: i64) -> Result<HashSet<u32>, IndexError> {
        let mut statement = self
            .conn
            .prepare_cached("SELECT number FROM pages WHERE file_id = ?1 AND NOT scanned")?;
        let numbers = statement
            .query_map([file_id], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        Ok(numbers)
    }

    /// Belge pdfium'a verilmeden önce çağrılır. Dönünce `ocr_pdf_done` çağrılmalıdır.
    pub fn ocr_pdf_begin(&self, file_id: i64) -> Result<(), IndexError> {
        self.conn.execute(
            "INSERT INTO ocr_files (file_id, attempts) VALUES (?1, 1)
             ON CONFLICT (file_id) DO UPDATE SET attempts = attempts + 1",
            [file_id],
        )?;
        Ok(())
    }

    pub fn ocr_pdf_done(&self, file_id: i64) -> Result<(), IndexError> {
        self.conn.execute(
            "UPDATE ocr_files SET attempts = 0 WHERE file_id = ?1",
            [file_id],
        )?;
        Ok(())
    }

    /// Programı üst üste çökerten belgelerin kalan sayfalarından vazgeçer. OCR başlarken
    /// çağrılır.
    pub fn ocr_give_up_crashing(&mut self, version: u32) -> Result<(), IndexError> {
        let tx = self.conn.transaction()?;
        let crashing: Vec<i64> = tx
            .prepare("SELECT file_id FROM ocr_files WHERE attempts >= ?1")?
            .query_map([MAX_ATTEMPTS], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        for &id in &crashing {
            tx.execute(
                "UPDATE ocr_files SET attempts = 0, version = ?2 WHERE file_id = ?1",
                params![id, version],
            )?;
            fail_waiting_pages(&tx, id)?;
            finish_ocr(&tx, id)?;
        }
        tx.commit()?;
        if !crashing.is_empty() {
            self.changed();
        }
        Ok(())
    }

    /// Belgenin okunacak sayfalarını kuyruğa yazar. Önceki sürümün okuduğu metin, yenisi
    /// gelene kadar aranabilir kalır.
    pub fn set_ocr_pages(
        &mut self,
        file_id: i64,
        version: u32,
        numbers: &[u32],
    ) -> Result<(), IndexError> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM ocr_pages WHERE file_id = ?1", [file_id])?;
        tx.execute(
            "INSERT OR REPLACE INTO ocr_files (file_id, version) VALUES (?1, ?2)",
            params![file_id, version],
        )?;
        for number in numbers {
            tx.execute(
                "INSERT INTO ocr_pages (file_id, number) VALUES (?1, ?2)",
                params![file_id, number],
            )?;
        }
        let finished = finish_ocr(&tx, file_id)?;
        tx.commit()?;
        if finished {
            self.changed();
        }
        Ok(())
    }

    /// Sayfanın sonucunu yazar; metin hemen aranabilir olur. `on_change`, sayfa başına değil
    /// belge bitince çağrılır: arayüz saatlerce her saniye yenilenmesin.
    pub fn save_ocr_page(
        &mut self,
        file_id: i64,
        number: u32,
        result: &OcrPage,
    ) -> Result<(), IndexError> {
        let tx = self.conn.transaction()?;
        let state = match result {
            OcrPage::Read(_) => "done",
            OcrPage::Failed => "failed",
        };
        tx.execute(
            "UPDATE ocr_pages SET state = ?3 WHERE file_id = ?1 AND number = ?2",
            params![file_id, number, state],
        )?;
        tx.execute(
            "DELETE FROM pages WHERE file_id = ?1 AND number = ?2 AND scanned",
            params![file_id, number],
        )?;
        match result {
            OcrPage::Read(text) if !text.is_empty() => {
                tx.execute(
                    "INSERT INTO pages (file_id, position, kind, number, text, scanned)
                     VALUES (?1, ?2, 'page', ?2, ?3, 1)",
                    params![file_id, number, text],
                )?;
                tx.execute(
                    "INSERT INTO pages_fts (rowid, text) VALUES (?1, ?2)",
                    params![tx.last_insert_rowid(), searchable(text)],
                )?;
                // Artık okunabilen bir belgedir.
                tx.execute(
                    "UPDATE files SET unreadable_reason = NULL WHERE id = ?1",
                    [file_id],
                )?;
            }
            OcrPage::Read(_) => {}
            OcrPage::Failed => {
                let (failed, done): (u64, u64) = tx.query_row(
                    "SELECT count(*) FILTER (WHERE state = 'failed'),
                            count(*) FILTER (WHERE state = 'done')
                     FROM ocr_pages WHERE file_id = ?1",
                    [file_id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )?;
                if done == 0 && failed >= MAX_FAILED_PAGES {
                    fail_waiting_pages(&tx, file_id)?;
                }
            }
        }
        let finished = finish_ocr(&tx, file_id)?;
        tx.commit()?;
        if finished {
            self.changed();
        }
        Ok(())
    }

    /// `ocr_files`ta olup taranmış sayfası bulunmayan PDF'ler sayılmaz.
    pub fn ocr_counts(&self) -> Result<OcrCounts, IndexError> {
        let counts = self.conn.query_row(
            "SELECT count(*), count(*) FILTER (WHERE waiting > 0),
                    coalesce(sum(pages), 0), coalesce(sum(waiting), 0)
             FROM (SELECT count(*) AS pages, sum(state = 'waiting') AS waiting
                   FROM ocr_pages GROUP BY file_id)",
            [],
            |row| {
                let (files, files_waiting): (u64, u64) = (row.get(0)?, row.get(1)?);
                let (pages, pages_waiting): (u64, u64) = (row.get(2)?, row.get(3)?);
                Ok(OcrCounts {
                    files_done: files - files_waiting,
                    files_waiting,
                    pages_done: pages - pages_waiting,
                    pages_waiting,
                })
            },
        )?;
        Ok(counts)
    }

    pub fn ocr_paused(&self) -> Result<bool, IndexError> {
        let paused = self
            .conn
            .query_row("SELECT paused FROM ocr_settings", [], |row| row.get(0))?;
        Ok(paused)
    }

    pub fn set_ocr_paused(&self, paused: bool) -> Result<(), IndexError> {
        self.conn
            .execute("UPDATE ocr_settings SET paused = ?1", [paused])?;
        Ok(())
    }
}

fn fail_waiting_pages(tx: &Transaction, file_id: i64) -> rusqlite::Result<usize> {
    tx.execute(
        "UPDATE ocr_pages SET state = 'failed' WHERE file_id = ?1 AND state = 'waiting'",
        [file_id],
    )
}

/// Bekleyen sayfa kalmadıysa `true` döner. Belgeden hiç metin çıkmadıysa nedenini yazar.
fn finish_ocr(tx: &Transaction, file_id: i64) -> rusqlite::Result<bool> {
    let waiting: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM ocr_pages WHERE file_id = ?1 AND state = 'waiting')",
        [file_id],
        |row| row.get(0),
    )?;
    if waiting {
        return Ok(false);
    }
    tx.execute(
        "UPDATE files SET unreadable_reason = ?2
         WHERE id = ?1 AND NOT EXISTS (SELECT 1 FROM pages WHERE file_id = ?1)",
        params![file_id, reason_name(ExtractError::OcrFailed)],
    )?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extract::Extractor;

    fn index_with_folder() -> (Index, i64) {
        let index = Index::open_in_memory().unwrap();
        let folder_id = index.add_folder("/belgeler").unwrap();
        (index, folder_id)
    }

    fn file(folder_id: i64, path: &str) -> FileInfo<'_> {
        FileInfo {
            folder_id,
            path,
            kind: DocKind::Docx,
            size: 10,
            modified_ms: 1_000,
            extractor_version: 1,
        }
    }

    fn pages(texts: &[&str]) -> Vec<Page> {
        texts
            .iter()
            .zip(1..)
            .map(|(text, number)| Page {
                place: Place::Paragraph { number },
                text: text.to_string(),
            })
            .collect()
    }

    /// Eşleşen sayfaların özgün metni.
    fn matching_texts(index: &Index, query: &str) -> Vec<String> {
        let mut statement = index
            .conn
            .prepare(
                "SELECT pages.text FROM pages_fts JOIN pages ON pages.id = pages_fts.rowid
                 WHERE pages_fts MATCH ?1 ORDER BY pages.id",
            )
            .unwrap();
        let rows = statement.query_map([query], |row| row.get(0)).unwrap();
        rows.collect::<Result<_, _>>().unwrap()
    }

    fn places(snippets: &[Snippet]) -> Vec<Place> {
        snippets.iter().map(|s| s.place.clone()).collect()
    }

    /// Adı eşleşen dosyaların kimlikleri.
    fn matching_names(index: &Index, query: &str) -> Vec<i64> {
        let mut statement = index
            .conn
            .prepare("SELECT rowid FROM names_fts WHERE names_fts MATCH ?1")
            .unwrap();
        let rows = statement.query_map([query], |row| row.get(0)).unwrap();
        rows.collect::<Result<_, _>>().unwrap()
    }

    /// FTS tablolarına doğrudan bakar: JOIN, sahipsiz kalmış satırları gizlerdi.
    fn row_counts(index: &Index) -> [i64; 4] {
        ["files", "pages", "pages_fts", "names_fts"].map(|table| {
            index
                .conn
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                    row.get(0)
                })
                .unwrap()
        })
    }

    fn user_version(conn: &Connection) -> usize {
        conn.pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap()
    }

    #[test]
    fn empty_database_is_migrated() {
        let index = Index::open_in_memory().unwrap();
        assert_eq!(user_version(&index.conn), MIGRATIONS.len());
        assert_eq!(row_counts(&index), [0, 0, 0, 0]);
    }

    #[test]
    fn current_database_keeps_its_data() {
        let (mut index, folder) = index_with_folder();
        index
            .save_pages(&file(folder, "/belgeler/a.docx"), &pages(&["kira"]))
            .unwrap();

        let index = Index::prepare(index.conn).unwrap();
        assert_eq!(user_version(&index.conn), MIGRATIONS.len());
        assert_eq!(matching_texts(&index, "kira"), ["kira"]);
    }

    #[test]
    fn version_1_database_is_migrated_with_its_data() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA_V1).unwrap();
        conn.execute_batch(
            "PRAGMA user_version = 1;
             INSERT INTO folders VALUES (1, '/belgeler');
             INSERT INTO files VALUES (5, 1, '/belgeler/a.docx', 'a.docx', 'docx', 10, 1000, 1, NULL);
             INSERT INTO pages VALUES (7, 5, 1, 'paragraph', 'Kira Sözleşmesi');
             INSERT INTO pages_fts (rowid, text) VALUES (7, 'kira sozlesmesi');
             INSERT INTO names_fts (rowid, name) VALUES (5, 'a.docx');",
        )
        .unwrap();

        let mut index = Index::prepare(conn).unwrap();

        assert_eq!(user_version(&index.conn), MIGRATIONS.len());
        let hits = index.search("sozlesme", None, 10).unwrap().hits;
        assert_eq!((hits.len(), hits[0].file_id), (1, 5));
        // Yeni tablo kullanılabiliyor.
        index.mark_reading(&file(1, "/belgeler/b.docx")).unwrap();
        index.fail_unfinished().unwrap();
        assert_eq!(index.list_unreadable().unwrap()[0].name, "b.docx");
    }

    // 0.1.x dizini: şema 2.
    #[test]
    fn version_2_database_is_migrated_with_its_data() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA_V1).unwrap();
        conn.execute_batch(SCHEMA_V2).unwrap();
        conn.execute_batch(
            "PRAGMA user_version = 2;
             INSERT INTO folders VALUES (1, '/belgeler');
             INSERT INTO files VALUES (5, 1, '/belgeler/a.docx', 'a.docx', 'docx', 10, 1000, 1, NULL);",
        )
        .unwrap();

        let mut index = Index::prepare(conn).unwrap();

        assert_eq!(user_version(&index.conn), MIGRATIONS.len());
        assert_eq!(index.summary().unwrap().indexed, 1);
        assert_eq!(index.summary().unwrap().last_scan_ms, None);
        index.record_opened(5, 7).unwrap();
        index.add_recent_search("kira", 1).unwrap();
        index.set_last_scan(9).unwrap();
        assert_eq!(index.recent_files().unwrap()[0].name, "a.docx");
        assert_eq!(index.recent_searches().unwrap()[0].query, "kira");
        assert_eq!(index.summary().unwrap().last_scan_ms, Some(9));
    }

    // Son aramaların eklendiği dizin: şema 3.
    #[test]
    fn version_3_database_is_migrated_with_its_data() {
        let conn = Connection::open_in_memory().unwrap();
        for sql in [SCHEMA_V1, SCHEMA_V2, SCHEMA_V3] {
            conn.execute_batch(sql).unwrap();
        }
        conn.execute_batch(
            "PRAGMA user_version = 3;
             INSERT INTO folders VALUES (1, '/belgeler');
             INSERT INTO recent_searches (key, query, total) VALUES ('kira', 'kira', 1);",
        )
        .unwrap();

        let mut index = Index::prepare(conn).unwrap();

        assert_eq!(user_version(&index.conn), MIGRATIONS.len());
        assert_eq!(index.recent_searches().unwrap().len(), 1);
        index.set_unsupported(1, &[("doc", 2)]).unwrap();
        assert_eq!(index.unsupported_summary().unwrap()[0].count, 2);
    }

    // Eşleşme konumunun genelleştirildiği dizin: şema 4.
    #[test]
    fn version_4_database_is_migrated_with_its_data() {
        let conn = Connection::open_in_memory().unwrap();
        for sql in [SCHEMA_V1, SCHEMA_V2, SCHEMA_V3, SCHEMA_V4] {
            conn.execute_batch(sql).unwrap();
        }
        conn.execute_batch(
            "PRAGMA user_version = 4;
             INSERT INTO folders VALUES (1, '/belgeler');
             INSERT INTO recent_searches (key, query, total) VALUES ('kira', 'kira', 1);",
        )
        .unwrap();

        let mut index = Index::prepare(conn).unwrap();

        assert_eq!(user_version(&index.conn), MIGRATIONS.len());
        assert_eq!(index.recent_searches().unwrap().len(), 1);
        index.set_unsupported(1, &[("doc", 2)]).unwrap();
        assert_eq!(index.unsupported_summary().unwrap()[0].count, 2);
    }

    fn queries(index: &Index) -> Vec<String> {
        let searches = index.recent_searches().unwrap();
        searches.into_iter().map(|s| s.query).collect()
    }

    #[test]
    fn recent_searches_are_unique_newest_first_and_limited() {
        let mut index = Index::open_in_memory().unwrap();
        for blank in ["", "   ", "\"\"", "...", &"a".repeat(201)] {
            index.add_recent_search(blank, 1).unwrap();
        }
        assert!(queries(&index).is_empty());

        index.add_recent_search("Kıdem  Tazminatı", 2).unwrap();
        index.add_recent_search("kira", 3).unwrap();
        index.add_recent_search("  kidem tazminati ", 4).unwrap();
        assert_eq!(queries(&index), ["kidem tazminati", "kira"]);
        assert_eq!(index.recent_searches().unwrap()[0].total, 4);
        // Tırnaklı arama başka bir aramadır.
        index.add_recent_search("\"kira\"", 1).unwrap();
        assert_eq!(queries(&index).len(), 3);

        for i in 0..10 {
            index.add_recent_search(&format!("arama {i}"), 1).unwrap();
        }
        let kept = queries(&index);
        assert_eq!(kept.len(), RECENT_SEARCHES);
        assert_eq!((&*kept[0], &*kept[7]), ("arama 9", "arama 2"));
    }

    #[test]
    fn cleared_searches_do_not_stay_in_any_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("dizin.db");
        let mut index = Index::open(&path).unwrap();
        // Programdaki gibi ikinci bir bağlantı açık: WAL kendiliğinden silinmez.
        let other = Index::open(&path).unwrap();
        index.add_recent_search("Gizlisorgu", 1).unwrap();
        index.clear_recent_searches().unwrap();
        assert!(queries(&other).is_empty());

        for entry in std::fs::read_dir(dir.path()).unwrap() {
            let content = std::fs::read(entry.unwrap().path()).unwrap();
            let text = String::from_utf8_lossy(&content).to_lowercase();
            assert!(!text.contains("gizlisorgu"));
        }
    }

    #[test]
    fn recent_files_follow_the_index() {
        let (mut index, folder) = index_with_folder();
        let ids: Vec<i64> = (0..10)
            .map(|i| add(&mut index, folder, &format!("/belgeler/{i}.docx"), &["a"]))
            .collect();
        for (time, id) in (1..).zip(&ids) {
            index.record_opened(*id, time).unwrap();
        }
        // Yeniden açılan üste çıkar, ikinci kez yazılmaz.
        index.record_opened(ids[5], 100).unwrap();
        let recent = |index: &Index| -> Vec<i64> {
            let files = index.recent_files().unwrap();
            files.into_iter().map(|f| f.file_id).collect()
        };
        let expected = [5, 9, 8, 7, 6, 4, 3, 2].map(|i| ids[i]);
        assert_eq!(recent(&index), expected);
        assert!(index.record_opened(999, 101).is_err());

        // Yeniden okunan dosya listede kalır, dizinden düşen çıkar.
        add(&mut index, folder, "/belgeler/5.docx", &["b"]);
        index.remove_file(ids[9]).unwrap();
        assert_eq!(recent(&index)[..2], [ids[5], ids[8]]);
        index.remove_folder(folder).unwrap();
        assert!(recent(&index).is_empty());
    }

    /// Metinler ve konumlar, belgeler yeniden okunmadan kalır. 2, yayımlanmış 0.1.1'dir.
    #[test]
    fn places_are_kept_without_rescanning() {
        places_are_kept_from(2);
        places_are_kept_from(3);
    }

    fn places_are_kept_from(version: usize) {
        let conn = Connection::open_in_memory().unwrap();
        for sql in &MIGRATIONS[..version] {
            conn.execute_batch(sql).unwrap();
        }
        conn.pragma_update(None, "user_version", version).unwrap();
        // PDF'in 2. sayfası boş olduğu için atlanmış. Satırlar belge sırasıyla durmuyor.
        conn.execute_batch(
            "INSERT INTO folders VALUES (1, '/belgeler');
             INSERT INTO files VALUES
                (5, 1, '/belgeler/a.pdf', 'a.pdf', 'pdf', 10, 1000, 1, NULL),
                (6, 1, '/belgeler/b.docx', 'b.docx', 'docx', 10, 1000, 1, NULL);
             INSERT INTO pages VALUES
                (7, 5, 3, 'page', 'Kira üç'),
                (8, 5, 1, 'page', 'Kira bir'),
                (9, 6, 4, 'paragraph', 'Kira dört');
             INSERT INTO pages_fts (rowid, text) VALUES
                (7, 'kira uc'), (8, 'kira bir'), (9, 'kira dort');
             INSERT INTO names_fts (rowid, name) VALUES (5, 'a.pdf'), (6, 'b.docx');",
        )
        .unwrap();

        let mut index = Index::prepare(conn).unwrap();

        assert_eq!(user_version(&index.conn), MIGRATIONS.len());
        let pdf = [1, 3].map(|number| Place::Page { number });
        assert_eq!(places(&index.preview(5, "kira").unwrap()), pdf);
        let hits = index.search("kira", Some(DocKind::Pdf), 10).unwrap().hits;
        assert_eq!(places(&hits[0].snippets), pdf);
        assert_eq!(
            places(&index.preview(6, "kira").unwrap()),
            [Place::Paragraph { number: 4 }]
        );
        // Tarama bu bilgilere bakar; değişmedikleri için dosyalar yeniden okunmaz.
        for stamp in index.file_stamps(1).unwrap() {
            let values = (stamp.size, stamp.modified_ms, stamp.extractor_version);
            assert_eq!(values, (10, 1000, 1));
        }

        // Eski kayıt yenisiyle değişebiliyor, silme tetikleyicisi çalışıyor.
        index
            .save_pages(&file(1, "/belgeler/b.docx"), &pages(&["yeni"]))
            .unwrap();
        assert_eq!(row_counts(&index), [2, 3, 3, 2]);
        index.remove_folder(1).unwrap();
        assert_eq!(row_counts(&index), [0, 0, 0, 0]);
    }

    #[test]
    fn unfinished_files_become_corrupt_once() {
        let (mut index, folder) = index_with_folder();
        let info = file(folder, "/belgeler/a.docx");
        index.save_pages(&info, &pages(&["eski"])).unwrap();

        // Okuma sürerken eski metin aranabilir; normal biten okuma iz bırakmaz.
        index.mark_reading(&info).unwrap();
        assert_eq!(matching_texts(&index, "eski"), ["eski"]);
        index.unmark_reading(info.path).unwrap();
        index.fail_unfinished().unwrap();
        assert!(index.list_unreadable().unwrap().is_empty());

        index.mark_reading(&info).unwrap();
        index.fail_unfinished().unwrap();
        let unreadable = index.list_unreadable().unwrap();
        assert_eq!((unreadable.len(), &*unreadable[0].reason), (1, "corrupt"));
        assert!(matching_texts(&index, "eski").is_empty());

        // İşaret kalktı: sonradan düzelen kayıt yeniden bozulmaz.
        index.save_pages(&info, &pages(&["yeni"])).unwrap();
        index.fail_unfinished().unwrap();
        assert!(index.list_unreadable().unwrap().is_empty());
    }

    #[test]
    fn mark_goes_away_with_its_folder_and_on_normal_exit() {
        let (mut index, folder) = index_with_folder();
        index
            .mark_reading(&file(folder, "/belgeler/a.docx"))
            .unwrap();
        index.remove_folder(folder).unwrap();
        index.fail_unfinished().unwrap();

        let folder = index.add_folder("/belgeler").unwrap();
        index
            .mark_reading(&file(folder, "/belgeler/a.docx"))
            .unwrap();
        index.forget_reading().unwrap();
        index.fail_unfinished().unwrap();
        assert!(index.list_unreadable().unwrap().is_empty());
    }

    #[test]
    fn newer_database_is_refused_and_left_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("dizin.db");
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch("CREATE TABLE gelecek (a); PRAGMA user_version = 99;")
            .unwrap();
        drop(conn);
        let before = std::fs::read(&path).unwrap();

        // `Index` yazdırılamadığı için `unwrap_err` yerine `err().unwrap()`.
        let error = Index::open(&path).err().unwrap();
        assert!(matches!(
            error,
            IndexError::NewerSchema { found: 99, supported } if supported == MIGRATIONS.len()
        ));
        assert!(error.to_string().contains("programı güncelleyin"));
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }

    #[test]
    fn file_database_uses_wal_and_survives_reopening() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("dizin.db");
        let index = Index::open(&path).unwrap();
        let mode: String = index
            .conn
            .pragma_query_value(None, "journal_mode", |row| row.get(0))
            .unwrap();
        assert_eq!(mode, "wal");
        index.add_folder("/belgeler").unwrap();
        drop(index);

        let index = Index::open(&path).unwrap();
        assert_eq!(index.list_folders().unwrap().len(), 1);
    }

    #[test]
    fn removed_text_does_not_stay_in_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("dizin.db");
        let mut index = Index::open(&path).unwrap();
        let folder = index.add_folder("/belgeler").unwrap();
        let text = "Gizlikelime burada geçiyor. ".repeat(50);
        for i in 0..20 {
            let name = format!("/belgeler/{i}.docx");
            index
                .save_pages(&file(folder, &name), &pages(&[&text]))
                .unwrap();
        }
        index.remove_folder(folder).unwrap();
        drop(index); // son bağlantı kapanınca WAL ana dosyaya işlenir ve silinir

        let content = std::fs::read(&path).unwrap();
        let word = b"Gizlikelime";
        assert!(!content.windows(word.len()).any(|part| part == word));
    }

    #[test]
    fn turkish_text_is_found_by_its_simplified_form() {
        let (mut index, folder) = index_with_folder();
        let original = "Kira SÖZLEŞMESİ ve Iğdır alacağı";
        // Aynı kelime, ğ harfi "g + işaret" olarak yazılmış.
        let decomposed = "alacag\u{306}ı";
        index
            .save_pages(
                &file(folder, "/belgeler/a.docx"),
                &pages(&[original, decomposed]),
            )
            .unwrap();

        assert_eq!(matching_texts(&index, "sozlesme*"), [original]);
        assert_eq!(matching_texts(&index, "igdir"), [original]);
        assert_eq!(matching_texts(&index, "alacagi"), [original, decomposed]);
    }

    #[test]
    fn rewriting_a_file_replaces_old_rows_and_keeps_the_id() {
        let (mut index, folder) = index_with_folder();
        let info = file(folder, "/belgeler/a.docx");
        let first = index.save_pages(&info, &pages(&["eski", "metin"])).unwrap();
        let second = index.save_pages(&info, &pages(&["yeni"])).unwrap();

        assert_eq!(first, second);
        assert_eq!(row_counts(&index), [1, 1, 1, 1]);
        assert!(matching_texts(&index, "eski").is_empty());
        assert_eq!(matching_texts(&index, "yeni"), ["yeni"]);
    }

    #[test]
    fn unreadable_file_loses_its_text_but_is_found_by_name() {
        let (mut index, folder) = index_with_folder();
        let info = file(folder, "/belgeler/Taranmış Vekâlet.pdf");
        index.save_pages(&info, &pages(&["eski"])).unwrap();
        let id = index.save_unreadable(&info, ExtractError::NoText).unwrap();

        assert_eq!(row_counts(&index), [1, 0, 0, 1]);
        assert_eq!(matching_names(&index, "taranmis"), [id]);
        assert_eq!(matching_names(&index, "vekalet"), [id]);
        // Yolun klasör kısmı ada karışmaz.
        assert!(matching_names(&index, "belgeler").is_empty());
        assert_eq!(
            index.counts().unwrap(),
            Counts {
                indexed: 0,
                unreadable: 1
            }
        );

        // Dosya düzelirse okunamayanlardan çıkar.
        index.save_pages(&info, &pages(&["metin"])).unwrap();
        assert_eq!(
            index.counts().unwrap(),
            Counts {
                indexed: 1,
                unreadable: 0
            }
        );
    }

    #[test]
    fn failed_write_leaves_the_old_record() {
        let (mut index, folder) = index_with_folder();
        let info = file(folder, "/belgeler/a.docx");
        index.save_pages(&info, &pages(&["eski"])).unwrap();

        // Bu tetikleyici yazmayı ikinci parçada durdurur.
        index
            .conn
            .execute_batch(
                "CREATE TEMP TRIGGER stop BEFORE INSERT ON pages WHEN new.position = 2
                 BEGIN SELECT RAISE(ABORT, 'dur'); END;",
            )
            .unwrap();
        assert!(index.save_pages(&info, &pages(&["yeni", "yeni"])).is_err());

        assert_eq!(matching_texts(&index, "eski"), ["eski"]);
        assert!(matching_texts(&index, "yeni").is_empty());
    }

    #[test]
    fn removing_a_file_clears_all_its_rows() {
        let (mut index, folder) = index_with_folder();
        let id = index
            .save_pages(&file(folder, "/belgeler/a.docx"), &pages(&["bir"]))
            .unwrap();
        index.remove_file(id).unwrap();
        assert_eq!(row_counts(&index), [0, 0, 0, 0]);
    }

    #[test]
    fn removing_a_folder_clears_only_its_own_files() {
        let (mut index, first) = index_with_folder();
        let second = index.add_folder("/arsiv").unwrap();
        index
            .save_pages(&file(first, "/belgeler/a.docx"), &pages(&["bir", "iki"]))
            .unwrap();
        index
            .save_pages(&file(second, "/arsiv/b.docx"), &pages(&["kalan"]))
            .unwrap();

        index.remove_folder(first).unwrap();

        assert_eq!(row_counts(&index), [1, 1, 1, 1]);
        assert_eq!(matching_texts(&index, "kalan"), ["kalan"]);
        assert_eq!(
            index.list_folders().unwrap(),
            [Folder {
                id: second,
                path: "/arsiv".to_string(),
                file_count: 1
            }]
        );
    }

    #[test]
    fn adding_the_same_folder_twice_returns_the_same_id() {
        let (index, folder) = index_with_folder();
        assert_eq!(index.add_folder("/belgeler").unwrap(), folder);
        assert_eq!(index.list_folders().unwrap().len(), 1);
    }

    #[test]
    fn file_needs_an_existing_folder() {
        let mut index = Index::open_in_memory().unwrap();
        assert!(index.save_pages(&file(7, "/x/a.docx"), &[]).is_err());
    }

    // --- Arama ---

    fn add(index: &mut Index, folder: i64, path: &str, texts: &[&str]) -> i64 {
        index
            .save_pages(&file(folder, path), &pages(texts))
            .unwrap()
    }

    fn found_ids(index: &Index, query: &str) -> Vec<i64> {
        let result = index.search(query, None, 100).unwrap();
        result.hits.iter().map(|hit| hit.file_id).collect()
    }

    #[test]
    fn search_finds_turkish_forms() {
        let (mut index, folder) = index_with_folder();
        let id = add(
            &mut index,
            folder,
            "/belgeler/a.docx",
            &["Giriş.", "Kira Sözleşmesi uyarınca alacağı ödenir."],
        );
        for query in ["sozlesme", "SÖZLEŞME", "alacak", "\"kira sözleşmesi\""] {
            let result = index.search(query, None, 10).unwrap();
            assert_eq!(result.hits.len(), 1, "{query}");
            let hit = &result.hits[0];
            assert_eq!((hit.file_id, hit.match_count), (id, 1));
            assert!(!hit.name_only);
            assert_eq!(hit.snippets[0].place, Place::Paragraph { number: 2 });
        }
        // Tam ifade kelimenin yarısını kabul etmez, kelimeler yan yana olmalıdır.
        assert!(found_ids(&index, "\"kira sozlesme\"").is_empty());
        assert!(found_ids(&index, "\"kira alacagi\"").is_empty());
    }

    #[test]
    fn all_terms_must_be_in_the_file_but_not_on_one_page() {
        let (mut index, folder) = index_with_folder();
        let both = add(&mut index, folder, "/belgeler/a.docx", &["kira", "tahliye"]);
        add(&mut index, folder, "/belgeler/b.docx", &["kira"]);
        // Bir terim metinde, öbürü adda.
        let mixed = add(&mut index, folder, "/belgeler/Tahliye.docx", &["kira"]);

        let mut ids = found_ids(&index, "kira tahliye");
        ids.sort();
        assert_eq!(ids, [both, mixed]);
        let result = index.search("kira tahliye", None, 10).unwrap();
        assert!(result.hits.iter().all(|hit| !hit.name_only));
    }

    #[test]
    fn name_matches_come_last_and_include_unreadable_files() {
        let (mut index, folder) = index_with_folder();
        let scanned = index
            .save_unreadable(
                &FileInfo {
                    modified_ms: 9_000,
                    ..file(folder, "/belgeler/Kira taraması.pdf")
                },
                ExtractError::NoText,
            )
            .unwrap();
        let text = add(&mut index, folder, "/belgeler/a.docx", &["kira"]);

        let result = index.search("kira", None, 10).unwrap();
        assert_eq!(found_ids(&index, "kira"), [text, scanned]);
        let hit = &result.hits[1];
        assert!(hit.name_only && hit.snippets.is_empty() && hit.match_count == 0);
        assert_eq!((result.total, result.indexed), (2, 2));
    }

    #[test]
    fn better_match_first_then_newer_file() {
        let (mut index, folder) = index_with_folder();
        let one = add(&mut index, folder, "/belgeler/a.docx", &["kira bir"]);
        let newer = index
            .save_pages(
                &FileInfo {
                    modified_ms: 5_000,
                    ..file(folder, "/belgeler/b.docx")
                },
                &pages(&["kira iki"]),
            )
            .unwrap();
        let many = add(
            &mut index,
            folder,
            "/belgeler/c.docx",
            &["kira üç", "kira dört", "kira beş", "kira altı"],
        );
        // bm25, terim belgelerin çoğunda geçerse puanı sıfıra yaklaştırır.
        for i in 0..20 {
            add(
                &mut index,
                folder,
                &format!("/belgeler/x{i}.docx"),
                &["dolgu metni"],
            );
        }

        assert_eq!(found_ids(&index, "kira"), [many, newer, one]);
        let result = index.search("kira", None, 10).unwrap();
        assert_eq!(result.hits[0].match_count, 4);
        assert_eq!(result.hits[0].snippets.len(), SEARCH_SNIPPETS);
    }

    #[test]
    fn kind_is_filtered_before_the_limit() {
        let (mut index, folder) = index_with_folder();
        for i in 0..5 {
            add(
                &mut index,
                folder,
                &format!("/belgeler/{i}.docx"),
                &["kira kira"],
            );
        }
        let pdf = index
            .save_pages(
                &FileInfo {
                    kind: DocKind::Pdf,
                    ..file(folder, "/belgeler/a.pdf")
                },
                &pages(&["burada bir kez kira geçiyor"]),
            )
            .unwrap();

        let result = index.search("kira", Some(DocKind::Pdf), 1).unwrap();
        assert_eq!(result.hits[0].file_id, pdf);
        assert_eq!((result.total, result.indexed), (1, 6));

        let result = index.search("kira", None, 2).unwrap();
        assert_eq!((result.hits.len(), result.total), (2, 6));
    }

    #[test]
    fn special_characters_are_harmless() {
        let (mut index, folder) = index_with_folder();
        let id = add(&mut index, folder, "/belgeler/a.docx", &["kira and near"]);
        for query in [
            "",
            "\"",
            "\"\"",
            "*",
            "(",
            ")",
            "-",
            "^",
            ":",
            "'",
            ";",
            "\0",
            "\u{64B}",
            "\"\u{64B}\"",
            "AND",
            "OR",
            "NOT kira",
            "NEAR(kira, 2)",
            "text:kira",
            "kira*",
            "-kira",
            "(kira",
            "\"kira",
            "kira\"*\"",
            "{text}: kira",
            "kira + near",
            "' OR 1=1 --",
            "%",
            "📄",
        ] {
            let result = index.search(query, None, 10);
            assert!(result.is_ok(), "{query:?}: {result:?}");
            assert!(index.preview(id, query).is_ok());
        }
        // AND işlem değil, aranan kelimedir.
        assert_eq!(found_ids(&index, "AND"), [id]);
        assert_eq!(found_ids(&index, "-kira*"), [id]);
        assert!(found_ids(&index, "NOT kira").is_empty());
    }

    #[test]
    fn quotes_are_escaped_in_match_expressions() {
        assert_eq!(quoted("a\"b"), "\"a\"\"b\"");
        let terms = parse_query("alacak \"kira bedeli\"");
        let expressions: Vec<String> = terms.iter().map(match_expression).collect();
        assert_eq!(
            expressions,
            ["(\"alacak\"* OR \"alacag\"*)", "\"kira bedeli\""]
        );
    }

    #[test]
    fn preview_returns_all_sentences_up_to_a_limit() {
        let (mut index, folder) = index_with_folder();
        let id = add(&mut index, folder, "/belgeler/a.docx", &["kira"; 5]);
        let found = index.preview(id, "kira").unwrap();
        assert_eq!(
            places(&found),
            [1, 2, 3, 4, 5].map(|number| Place::Paragraph { number })
        );

        let long = add(&mut index, folder, "/belgeler/b.docx", &["kira"; 600]);
        assert_eq!(index.preview(long, "kira").unwrap().len(), PREVIEW_SNIPPETS);
        assert!(index.preview(999, "kira").unwrap().is_empty());
    }

    /// Slaytlı ve tablolu belge okuyan sahte okuyucu; gerçekleri sonraki işlerde gelecek.
    struct FakeExtractor;

    impl Extractor for FakeExtractor {
        fn version(&self) -> u32 {
            1
        }

        fn extract(&self, _path: &Path) -> Result<Vec<Page>, ExtractError> {
            let row = |sheet: Option<&str>, number| Place::Row {
                sheet: sheet.map(str::to_string),
                number,
            };
            let name = "Ek".to_string();
            let places = [
                Place::Slide { number: 4 },
                Place::Slide { number: 4 }, // aynı slaytta ikinci paragraf
                Place::SlideNotes { number: 4 },
                row(Some("Sayfa1"), 42),
                row(Some("Özet"), 2), // numara geri gider, belge sırası bozulmaz
                row(Some("Özet"), 42),
                row(None, 42),
                Place::Section { name },
                Place::None,
            ];
            Ok(places
                .map(|place| Page {
                    place,
                    text: "Kira bedeli".to_string(),
                })
                .to_vec())
        }
    }

    #[test]
    fn every_kind_of_place_survives_the_index() {
        let (mut index, folder) = index_with_folder();
        let path = "/belgeler/a.docx";
        let written = FakeExtractor.extract(Path::new(path)).unwrap();
        let expected: Vec<Place> = written.iter().map(|page| page.place.clone()).collect();
        let id = index.save_pages(&file(folder, path), &written).unwrap();

        assert_eq!(places(&index.preview(id, "kira").unwrap()), expected);
        let hit = &index.search("kira", None, 10).unwrap().hits[0];
        assert_eq!(hit.match_count, expected.len());
        assert_eq!(places(&hit.snippets), expected[..SEARCH_SNIPPETS]);
    }

    #[test]
    fn file_path_by_id() {
        let (mut index, folder) = index_with_folder();
        let id = add(&mut index, folder, "/belgeler/a.docx", &[]);
        assert_eq!(
            index.file_path(id).unwrap().as_deref(),
            Some("/belgeler/a.docx")
        );
        assert_eq!(index.file_path(999).unwrap(), None);
    }

    /// Uçtan uca: test belgelerini oku, dizine yaz, ara.
    #[test]
    fn fixtures_are_searchable() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        crate::extract::init_pdfium(&root.join("pdfium"));
        let fixtures = root.join("tests/fixtures");
        let (mut index, folder) = index_with_folder();
        for (name, kind) in [
            ("sozlesme.docx", DocKind::Docx),
            ("tablo.docx", DocKind::Docx),
            ("iki-sayfa.pdf", DocKind::Pdf),
            ("taranmis.pdf", DocKind::Pdf),
            ("sunum.pptx", DocKind::Pptx),
            ("odemeler.xlsx", DocKind::Xlsx),
            ("notlar.txt", DocKind::Txt),
            ("giderler.csv", DocKind::Csv),
        ] {
            let path = fixtures.join(name);
            let info = FileInfo {
                kind,
                ..file(folder, path.to_str().unwrap())
            };
            match crate::extract::extractor_for(&path).unwrap().extract(&path) {
                Ok(pages) => index.save_pages(&info, &pages).unwrap(),
                Err(reason) => index.save_unreadable(&info, reason).unwrap(),
            };
        }
        let names = |query: &str| -> Vec<String> {
            let hits = index.search(query, None, 10).unwrap().hits;
            let mut names: Vec<String> = hits.into_iter().map(|hit| hit.name).collect();
            names.sort();
            names
        };

        assert_eq!(
            names("sozlesme"),
            [
                "giderler.csv",
                "odemeler.xlsx",
                "sozlesme.docx",
                "sunum.pptx"
            ]
        );
        assert_eq!(
            names("alacak"),
            [
                "iki-sayfa.pdf",
                "odemeler.xlsx",
                "sozlesme.docx",
                "sunum.pptx"
            ]
        );
        assert_eq!(names("ikinci taksit"), ["tablo.docx"]);
        assert_eq!(names("tahliye istinaf uzlasma"), ["sunum.pptx"]);
        assert_eq!(
            names("\"bilirkişi raporu\""),
            ["iki-sayfa.pdf", "notlar.txt"]
        );
        // Virgüllü yazılan sayı da bulunur: nokta ve virgül kelimeyi aynı yerden böler.
        assert_eq!(names("\"1500,5\" ticaret"), ["odemeler.xlsx"]);
        let hits = index.search("2026114", None, 10).unwrap().hits;
        let sheet = Some("Arşiv & Eski".to_string());
        assert_eq!(places(&hits[0].snippets), [Place::Row { sheet, number: 1 }]);
        let hits = index.search("raporunu", None, 10).unwrap().hits;
        assert_eq!(places(&hits[0].snippets), [Place::SlideNotes { number: 1 }]);
        assert_eq!(names("taranmış"), ["taranmis.pdf"]);

        let hits = index.search("alacak", Some(DocKind::Pdf), 10).unwrap().hits;
        let snippet = &hits[0].snippets[0];
        assert_eq!(snippet.place, Place::Page { number: 2 });
        assert!(snippet.text.contains("işçilik alacağı hesaplanmıştır."));

        let row = |number| Place::Row {
            sheet: None,
            number,
        };
        let hits = index.search("şubat kırtasiye", None, 10).unwrap().hits;
        assert_eq!(places(&hits[0].snippets), [row(3)]);
        assert_eq!(
            hits[0].snippets[0].text,
            "Kırtasiye | 320,50 | Şubat; iki klasör"
        );
        // Cümle iki satıra bölünmüş; parça ilk satırın numarasını taşır.
        let hits = index.search("\"raporu dosyaya\"", None, 10).unwrap().hits;
        assert_eq!(places(&hits[0].snippets), [row(3)]);
    }

    fn add_pdf(index: &mut Index, folder: i64, path: &str) -> i64 {
        let info = FileInfo {
            kind: DocKind::Pdf,
            ..file(folder, path)
        };
        index.save_unreadable(&info, ExtractError::NoText).unwrap()
    }

    fn read(text: &str) -> OcrPage {
        OcrPage::Read(text.to_string())
    }

    fn reason(index: &Index, id: i64) -> Option<String> {
        let files = index.list_unreadable().unwrap();
        files
            .into_iter()
            .find(|f| f.file_id == id)
            .map(|f| f.reason)
    }

    #[test]
    fn scanned_pages_become_searchable_one_by_one() {
        let (mut index, folder) = index_with_folder();
        let id = add_pdf(&mut index, folder, "/belgeler/a.pdf");
        assert_eq!(index.ocr_candidates(1).unwrap()[0].id, id);
        index.set_ocr_pages(id, 1, &[1, 2, 3]).unwrap();
        assert!(index.ocr_candidates(1).unwrap().is_empty());
        assert_eq!(reason(&index, id).as_deref(), Some("no_text"));

        index.save_ocr_page(id, 1, &OcrPage::Failed).unwrap();
        index
            .save_ocr_page(id, 2, &read("Kira Sözleşmesi"))
            .unwrap();
        assert_eq!(reason(&index, id), None);
        assert_eq!(index.ocr_next_page(id, 0).unwrap(), Some(3));
        let counts = index.ocr_counts().unwrap();
        assert_eq!((counts.files_waiting, counts.pages_waiting), (1, 1));
        index.save_ocr_page(id, 3, &read("")).unwrap();
        let counts = index.ocr_counts().unwrap();
        assert_eq!((counts.files_done, counts.pages_done), (1, 3));
        assert!(index.ocr_waiting_files(1).unwrap().is_empty());

        let hit = &index.search("sozlesme", None, 10).unwrap().hits[0];
        assert!(hit.scanned && hit.snippets[0].scanned && !hit.name_only);
        assert_eq!(hit.snippets[0].place, Place::Page { number: 2 });
        assert!(index.preview(id, "kira").unwrap()[0].scanned);

        // Dosya değişince kuyruk ve metin sıfırlanır; klasör silinince hiçbir şey kalmaz.
        add_pdf(&mut index, folder, "/belgeler/a.pdf");
        assert_eq!(index.ocr_counts().unwrap(), OcrCounts::default());
        assert_eq!(index.ocr_candidates(1).unwrap().len(), 1);
        index.set_ocr_pages(id, 1, &[1]).unwrap();
        index.save_ocr_page(id, 1, &read("kira")).unwrap();
        index.remove_folder(folder).unwrap();
        assert_eq!(row_counts(&index), [0, 0, 0, 0]);
        assert_eq!(index.ocr_counts().unwrap(), OcrCounts::default());
    }

    #[test]
    fn only_readable_or_textless_pdfs_are_candidates() {
        let (mut index, folder) = index_with_folder();
        let pdf = |path| FileInfo {
            kind: DocKind::Pdf,
            ..file(folder, path)
        };
        index
            .save_pages(&file(folder, "/belgeler/a.docx"), &pages(&["kira"]))
            .unwrap();
        index
            .save_unreadable(&pdf("/belgeler/b.pdf"), ExtractError::Encrypted)
            .unwrap();
        index
            .save_unreadable(&pdf("/belgeler/c.pdf"), ExtractError::Corrupt)
            .unwrap();
        index
            .save_unreadable(&pdf("/belgeler/d.pdf"), ExtractError::OnlineOnly)
            .unwrap();
        let mixed = index
            .save_pages(&pdf("/belgeler/e.pdf"), &pages(&["kira"]))
            .unwrap();
        let found = index.ocr_candidates(1).unwrap();
        assert_eq!(found.iter().map(|f| f.id).collect::<Vec<_>>(), [mixed]);
        assert_eq!(index.text_pages(mixed).unwrap(), HashSet::from([1]));
        // Taranmış sayfası olmayan belge sayılara girmez ve okunabilir kalır.
        index.set_ocr_pages(mixed, 1, &[]).unwrap();
        assert_eq!(index.ocr_counts().unwrap(), OcrCounts::default());
        assert_eq!(reason(&index, mixed), None);
    }

    #[test]
    fn documents_without_any_text_say_so() {
        let (mut index, folder) = index_with_folder();
        let blank = add_pdf(&mut index, folder, "/belgeler/a.pdf");
        index.set_ocr_pages(blank, 1, &[1]).unwrap();
        index.save_ocr_page(blank, 1, &read("")).unwrap();
        assert_eq!(reason(&index, blank).as_deref(), Some("ocr_failed"));

        // Her sayfası hata veren uzun belgeden erken vazgeçilir.
        let broken = add_pdf(&mut index, folder, "/belgeler/b.pdf");
        let numbers: Vec<u32> = (1..=100).collect();
        index.set_ocr_pages(broken, 1, &numbers).unwrap();
        for number in 1..=5 {
            assert!(index.ocr_next_page(broken, 0).unwrap().is_some());
            index
                .save_ocr_page(broken, number, &OcrPage::Failed)
                .unwrap();
        }
        assert_eq!(index.ocr_next_page(broken, 0).unwrap(), None);
        assert_eq!(reason(&index, broken).as_deref(), Some("ocr_failed"));
    }

    #[test]
    fn document_that_keeps_crashing_the_program_is_given_up() {
        let (mut index, folder) = index_with_folder();
        let id = add_pdf(&mut index, folder, "/belgeler/a.pdf");
        index.set_ocr_pages(id, 1, &[1, 2]).unwrap();
        index.save_ocr_page(id, 1, &read("kira")).unwrap();
        // Bir kez yarıda kalmak (elektrik kesintisi) yetmez.
        index.ocr_pdf_begin(id).unwrap();
        index.ocr_give_up_crashing(1).unwrap();
        assert_eq!(index.ocr_next_page(id, 0).unwrap(), Some(2));
        index.ocr_pdf_begin(id).unwrap();
        index.ocr_give_up_crashing(1).unwrap();
        assert_eq!(index.ocr_next_page(id, 0).unwrap(), None);
        assert_eq!(matching_texts(&index, "kira"), ["kira"]);

        // Sayfaları daha listelenirken çökerten belge.
        let id = add_pdf(&mut index, folder, "/belgeler/b.pdf");
        for _ in 0..2 {
            index.ocr_pdf_begin(id).unwrap();
        }
        assert_eq!(index.ocr_candidates(1).unwrap().len(), 1);
        index.ocr_give_up_crashing(1).unwrap();
        assert!(index.ocr_candidates(1).unwrap().is_empty());
        assert_eq!(reason(&index, id).as_deref(), Some("ocr_failed"));
    }

    #[test]
    fn new_ocr_version_reads_again_and_keeps_the_old_text_meanwhile() {
        let (mut index, folder) = index_with_folder();
        let id = add_pdf(&mut index, folder, "/belgeler/a.pdf");
        index.set_ocr_pages(id, 1, &[1]).unwrap();
        index.save_ocr_page(id, 1, &read("eski")).unwrap();

        assert_eq!(index.ocr_candidates(2).unwrap().len(), 1);
        assert!(index.text_pages(id).unwrap().is_empty());
        index.set_ocr_pages(id, 2, &[1]).unwrap();
        assert_eq!(matching_texts(&index, "eski"), ["eski"]);
        index.save_ocr_page(id, 1, &read("yeni")).unwrap();
        assert!(matching_texts(&index, "eski").is_empty());
        assert_eq!(matching_texts(&index, "yeni"), ["yeni"]);
    }

    #[test]
    fn scanned_page_takes_its_place_between_text_pages() {
        let page = |number, text: &str| Page {
            place: Place::Page { number },
            text: text.to_string(),
        };
        let (mut index, folder) = index_with_folder();
        let info = FileInfo {
            kind: DocKind::Pdf,
            ..file(folder, "/belgeler/a.pdf")
        };
        let id = index
            .save_pages(&info, &[page(1, "kira"), page(3, "kira")])
            .unwrap();
        index.set_ocr_pages(id, 1, &[2]).unwrap();
        index.save_ocr_page(id, 2, &read("kira")).unwrap();
        let numbers = [1, 2, 3].map(|number| Place::Page { number });
        assert_eq!(places(&index.preview(id, "kira").unwrap()), numbers);
        let hits = index.search("kira", None, 10).unwrap().hits;
        assert_eq!(places(&hits[0].snippets), numbers);
    }

    /// Ara sürümlerde PDF sayfasının sırası boş sayfalar atlanarak verilmişti.
    #[test]
    fn version_5_pdf_positions_become_page_numbers() {
        let conn = Connection::open_in_memory().unwrap();
        for sql in &MIGRATIONS[..5] {
            conn.execute_batch(sql).unwrap();
        }
        conn.execute_batch(
            "PRAGMA user_version = 5;
             INSERT INTO folders VALUES (1, '/belgeler');
             INSERT INTO files VALUES
                (5, 1, '/belgeler/a.pdf', 'a.pdf', 'pdf', 10, 1000, 1, NULL),
                (6, 1, '/belgeler/b.pdf', 'b.pdf', 'pdf', 10, 1000, 1, 'no_text');
             INSERT INTO pages (id, file_id, position, kind, number, text) VALUES
                (7, 5, 1, 'page', 2, 'kira iki'), (8, 5, 2, 'page', 3, 'kira üç');
             INSERT INTO pages_fts (rowid, text) VALUES (7, 'kira iki'), (8, 'kira uc');",
        )
        .unwrap();
        let mut index = Index::prepare(conn).unwrap();

        // Eski dizindeki taranmış belgeler yeniden taranmadan kuyruğa girer.
        assert_eq!(index.ocr_candidates(1).unwrap().len(), 2);
        index.set_ocr_pages(5, 1, &[1]).unwrap();
        index.save_ocr_page(5, 1, &read("kira bir")).unwrap();
        let numbers = [1, 2, 3].map(|number| Place::Page { number });
        assert_eq!(places(&index.preview(5, "kira").unwrap()), numbers);
    }

    #[test]
    fn pause_is_remembered() {
        let index = Index::open_in_memory().unwrap();
        assert!(!index.ocr_paused().unwrap());
        index.set_ocr_paused(true).unwrap();
        let index = Index::prepare(index.conn).unwrap();
        assert!(index.ocr_paused().unwrap());
    }
}
