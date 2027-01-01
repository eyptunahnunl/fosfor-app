//! Arama dizini: klasörler, dosyalar ve metinleri tek bir SQLite dosyasında durur.
//!
//! Dizin dosyası belgelerin metnini içerir, bu yüzden uygulamanın yerel veri
//! klasöründe tutulmalıdır. Yolu bu modül seçmez, çağıran verir.

use std::fmt;
use std::path::Path;

use rusqlite::{Connection, Transaction, params};

use crate::extract::{ExtractError, Page, PageKind};
use crate::normalize::{is_combining_mark, normalize};

/// Şemayı bir sürüm ileri taşıyan SQL'ler, sırayla. İlki 0'dan 1'e geçirir.
/// Yayımlanmış bir adım değiştirilmez; yeni değişiklik sona yeni adım olarak eklenir.
const MIGRATIONS: &[&str] = &[SCHEMA_V1];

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

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DocKind {
    Docx,
    Pdf,
    Udf,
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

pub struct Index {
    conn: Connection,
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

        for (done, sql) in MIGRATIONS.iter().enumerate().skip(version) {
            // Adım ve yeni sürüm numarası birlikte yazılır; yarıda kalırsa ikisi de geri alınır.
            let tx = conn.transaction()?;
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", done + 1)?;
            tx.commit()?;
        }
        Ok(Index { conn })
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
                "INSERT INTO pages (file_id, number, kind, text) VALUES (?1, ?2, ?3, ?4)",
            )?;
            let mut add_text =
                tx.prepare_cached("INSERT INTO pages_fts (rowid, text) VALUES (?1, ?2)")?;
            for page in pages {
                let page_id = add_page.insert(params![
                    file_id,
                    page.number,
                    page_kind_name(page.kind),
                    page.text
                ])?;
                add_text.execute(params![page_id, searchable(&page.text)])?;
            }
        }
        tx.commit()?;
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
        Ok(file_id)
    }

    /// Dosyayı dizinden siler. Diskteki dosyaya dokunmaz.
    pub fn remove_file(&self, id: i64) -> Result<(), IndexError> {
        self.conn.execute("DELETE FROM files WHERE id = ?1", [id])?;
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
    }
}

fn page_kind_name(kind: PageKind) -> &'static str {
    match kind {
        PageKind::Page => "page",
        PageKind::Paragraph => "paragraph",
    }
}

fn reason_name(reason: ExtractError) -> &'static str {
    match reason {
        ExtractError::Encrypted => "encrypted",
        ExtractError::Corrupt => "corrupt",
        ExtractError::NoText => "no_text",
        ExtractError::Io => "io",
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

// İkinci bir `impl` bloğu: tarama için eklenen sorgular.
impl Index {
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

#[cfg(test)]
mod tests {
    use super::*;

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
                number,
                kind: PageKind::Paragraph,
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

        // Aynı numaralı iki sayfa kabul edilmez; yazma ikinci sayfada durur.
        let mut broken = pages(&["yeni", "yeni"]);
        broken[1].number = 1;
        assert!(index.save_pages(&info, &broken).is_err());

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
}
