//! Excel (.xlsx, .xlsm) okuyucusu. Zip içindeki dosyalar:
//!
//! ```text
//! xl/workbook.xml             çalışma sayfalarının adı ve sırası
//!   → xl/worksheets/sheet1.xml  satırlar: <row r="42"><c t="s"><v>7</v></c></row>
//!   → xl/sharedStrings.xml      metinler; hücre çoğu kez buradaki sırayı yazar (t="s")
//! ```
//!
//! Bir satır tek parçadır, hücreler " | " ile ayrılır: aynı satırdaki kelimeler birlikte
//! görünür ve dizin hücre başına kayıt tutmaz. Gizli sayfa, satır ve sütunlar da okunur.
//!
//! Sayılar saklandığı gibi yazılır ("1500.5"); hücrenin biçimi uygulanmaz. Tarihler de
//! Excel'de sayıdır (45292 gibi) ve öyle kalır. Formül hesaplanmaz, saklı sonucu okunur.
//! Okunmayanlar: yorumlar, metin kutuları, grafikler, üst ve alt bilgi, DOĞRU/YANLIŞ ve
//! hata değerleri. .xlsm'deki makrolara bakılmaz.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read, Seek};
use std::path::Path;

use super::office::{Package, Xml, attribute, relation_id, walk};
use super::{ExtractError, Extractor, Page, Place};

const VERSION: u32 = 1;

const WORKBOOK: &str = "xl/workbook.xml";

/// Büyük tabloda okuma buralarda durur; o ana kadarki satırlar aranır. XML akış hâlinde
/// okunduğu için `bytes` belleği değil süreyi sınırlar, belleği `text` ve `rows` sınırlar.
#[derive(Clone, Copy)]
struct Limits {
    /// Açılmış XML, bütün dosyalar toplamı.
    bytes: u64,
    /// Dolu satır.
    rows: usize,
    /// Dolu hücre.
    cells: usize,
    /// Metin, bayt. Ortak metinlere ve satırlara ayrı ayrı uygulanır.
    text: usize,
}

const LIMITS: Limits = Limits {
    bytes: 500 * 1024 * 1024,
    rows: 200_000,
    cells: 5_000_000,
    text: 50_000_000,
};

pub struct XlsxExtractor;

impl Extractor for XlsxExtractor {
    fn version(&self) -> u32 {
        VERSION
    }

    fn extract(&self, path: &Path) -> Result<Vec<Page>, ExtractError> {
        let file = BufReader::new(File::open(path)?);
        let pages = read_workbook(file, LIMITS)?;
        if pages.is_empty() {
            return Err(ExtractError::NoText);
        }
        Ok(pages)
    }
}

fn read_workbook(file: impl Read + Seek, limits: Limits) -> Result<Vec<Page>, ExtractError> {
    let mut package = Package::open(file, limits.bytes)?;
    let sheets = sheet_names(&mut package)?;
    let relations = package.relations(WORKBOOK)?;

    let mut strings = Vec::new();
    if let Some(part) = relations.iter().find(|r| r.is("sharedStrings")) {
        strings = read_strings(&mut package, &part.target, limits.text)?;
    }

    let parts: HashMap<&str, _> = relations.iter().map(|r| (r.id.as_str(), r)).collect();
    let mut table = Table {
        strings,
        pages: Vec::new(),
        left: limits,
        full: false,
    };
    for (id, name) in &sheets {
        let part = parts.get(id.as_str()).ok_or(ExtractError::Corrupt)?;
        // Yalnızca grafikten oluşan sayfanın (chartsheet) satırı yoktur.
        if !part.is("worksheet") {
            continue;
        }
        let Some(stream) = package.stream(&part.target)? else {
            return Err(ExtractError::Corrupt);
        };
        let result = table.read_sheet(stream, name);
        if table.full || package.is_used_up() {
            break; // sınır aşıldı; hata varsa yarıda kesmemizdendir
        }
        result?;
    }
    Ok(table.pages)
}

/// Çalışma sayfalarının bağ kimliği ve adı, sekme sırasıyla.
fn sheet_names(
    package: &mut Package<impl Read + Seek>,
) -> Result<Vec<(String, String)>, ExtractError> {
    let stream = package.stream(WORKBOOK)?.ok_or(ExtractError::Corrupt)?;
    let mut sheets = Vec::new();
    walk(stream, "workbook", |item| {
        if let Xml::Start("sheet", tag) = item
            && let Some(id) = relation_id(tag)?
        {
            sheets.push((id, attribute(tag, "name")?.unwrap_or_default()));
        }
        Ok(())
    })?;
    Ok(sheets)
}

/// Ortak metinler, sırasıyla: `<si><t>…</t></si>`. Hücrenin içinde biçim değişiyorsa metin
/// parçalıdır: `<si><r><t>Söz</t></r><r><t>leşme</t></r></si>`; parçalar boşluksuz birleşir.
fn read_strings(
    package: &mut Package<impl Read + Seek>,
    part: &str,
    max_text: usize,
) -> Result<Vec<String>, ExtractError> {
    let Some(stream) = package.stream(part)? else {
        return Ok(Vec::new());
    };
    let mut strings = vec![];
    let mut text = CellText::default();
    let mut total = 0;
    let result = walk(stream, "sst", |item| {
        text.follow(&item);
        if let Xml::End("si") = item {
            total += text.value.len();
            if total > max_text {
                return Err(ExtractError::Corrupt); // aşağıda ayırt edilir
            }
            strings.push(text.take());
        }
        Ok(())
    });
    // Sınır aşıldıysa o ana kadarki metinlerle devam edilir.
    if total <= max_text && !package.is_used_up() {
        result?;
    }
    Ok(strings)
}

/// `<t>` ve `<v>` içindeki metni biriktirir.
#[derive(Default)]
struct CellText {
    value: String,
    inside: bool,
    /// Japonca okunuş bilgisi (`rPh`): metnin kopyası, atlanır.
    phonetic: bool,
}

impl CellText {
    fn follow(&mut self, item: &Xml) {
        match item {
            Xml::Start("rPh", _) => self.phonetic = true,
            Xml::End("rPh") => self.phonetic = false,
            Xml::Start("t" | "v", _) => self.inside = !self.phonetic,
            Xml::End("t" | "v") => self.inside = false,
            Xml::Text(text) if self.inside => self.value.push_str(text),
            _ => {}
        }
    }

    /// Biriken metni verir ve boşaltır.
    fn take(&mut self) -> String {
        // Excel, Windows satır sonunun yarısını "_x000D_" diye yazar.
        std::mem::take(&mut self.value).replace("_x000D_", "")
    }
}

struct Table {
    strings: Vec<String>,
    pages: Vec<Page>,
    /// Sınırlara kalan pay.
    left: Limits,
    full: bool,
}

impl Table {
    fn read_sheet(
        &mut self,
        stream: impl std::io::BufRead,
        sheet: &str,
    ) -> Result<(), ExtractError> {
        let mut number = 0;
        let mut row = String::new();
        let mut kind = None; // hücrenin türü: `t` özniteliği
        let mut text = CellText::default();

        walk(stream, "worksheet", |item| {
            text.follow(&item);
            match item {
                Xml::Start("row", tag) => {
                    // Numara yazılmamışsa satır öncekinin hemen altındadır.
                    number = match attribute(tag, "r")? {
                        Some(value) => value.parse().map_err(|_| ExtractError::Corrupt)?,
                        None => number + 1,
                    };
                    row.clear();
                }
                Xml::Start("c", tag) => {
                    kind = attribute(tag, "t")?;
                    text.take();
                }
                Xml::End("c") => {
                    let value = text.take();
                    self.add_cell(&mut row, kind.as_deref(), &value)?;
                }
                Xml::End("row") if !row.is_empty() => {
                    if self.left.rows == 0 {
                        return Err(self.stop());
                    }
                    self.left.rows -= 1;
                    self.pages.push(Page {
                        place: Place::Row {
                            sheet: Some(sheet.to_string()),
                            number,
                        },
                        text: std::mem::take(&mut row),
                    });
                }
                _ => {}
            }
            Ok(())
        })
    }

    fn add_cell(
        &mut self,
        row: &mut String,
        kind: Option<&str>,
        value: &str,
    ) -> Result<(), ExtractError> {
        let number;
        let text = match kind {
            // Bulunamayan sıra, sınır yüzünden alınmamış bir metin olabilir.
            Some("s") => match value.trim().parse::<usize>() {
                Ok(index) => self.strings.get(index).map_or("", String::as_str),
                Err(_) => return Err(ExtractError::Corrupt),
            },
            Some("b" | "e") => "", // DOĞRU/YANLIŞ ve #YOK gibi hatalar
            None | Some("n") => {
                number = plain_number(value.trim());
                &number
            }
            _ => value, // satır içi metin, formülün metin sonucu, ISO tarih
        }
        .trim();
        if text.is_empty() {
            return Ok(());
        }
        let added = text.len() + SEPARATOR.len();
        if self.left.cells == 0 || self.left.text < added {
            return Err(self.stop());
        }
        self.left.cells -= 1;
        self.left.text -= added;
        if !row.is_empty() {
            row.push_str(SEPARATOR);
        }
        row.push_str(text);
        Ok(())
    }

    /// Okumayı durduran hata; `full` bunun bozuk dosya olmadığını söyler.
    fn stop(&mut self) -> ExtractError {
        self.full = true;
        ExtractError::Corrupt
    }
}

const SEPARATOR: &str = " | ";

/// Excel 4,6'yı dosyaya "4.5999999999999996" diye yazabilir ama 15 basamak gösterir.
/// Aynı yuvarlama burada da yapılır, yoksa kullanıcı gördüğü sayıyı bulamaz.
fn plain_number(value: &str) -> String {
    match value.parse::<f64>() {
        // Çok büyük ve çok küçük sayı ("1E+300") yüzlerce basamak olurdu, olduğu gibi kalır.
        Ok(number) if number == 0.0 || (1e-9..1e21).contains(&number.abs()) => {
            // {:.14e}: noktadan önce 1, sonra 14 basamak.
            let rounded = format!("{number:.14e}").parse().unwrap_or(number);
            rounded.to_string()
        }
        _ => value.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;
    use std::path::PathBuf;

    use super::super::office::zip_of;
    use super::*;

    fn extract_fixture(name: &str) -> Result<Vec<Page>, ExtractError> {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name);
        XlsxExtractor.extract(&path)
    }

    fn row(sheet: &str, number: u32, text: &str) -> Page {
        Page {
            place: Place::Row {
                sheet: Some(sheet.to_string()),
                number,
            },
            text: text.to_string(),
        }
    }

    const STRINGS: &str = "<sst><si><t>bir</t></si><si><r><t>i</t></r><r><t>ki</t></r></si></sst>";

    /// Tek sayfalı çalışma kitabı; `body` satırlardır.
    fn book(body: &str) -> Cursor<Vec<u8>> {
        parts(
            &format!("<worksheet><sheetData>{body}</sheetData></worksheet>"),
            STRINGS,
        )
    }

    fn parts(sheet: &str, strings: &str) -> Cursor<Vec<u8>> {
        zip_of(&[
            (
                WORKBOOK,
                br#"<workbook><sheets><sheet name="S" sheetId="1" r:id="r1"/></sheets></workbook>"#,
            ),
            (
                "xl/_rels/workbook.xml.rels",
                br#"<Relationships><Relationship Id="r1" Type="x/worksheet" Target="a.xml"/>
                    <Relationship Id="r2" Type="x/sharedStrings" Target="s.xml"/></Relationships>"#,
            ),
            ("xl/a.xml", sheet.as_bytes()),
            ("xl/s.xml", strings.as_bytes()),
        ])
    }

    fn texts(body: &str, limits: Limits) -> Vec<String> {
        let pages = read_workbook(book(body), limits).unwrap();
        pages.into_iter().map(|page| page.text).collect()
    }

    /// Sayfaların dosya adları sekme sırasından farklıdır, ikincisi gizlidir.
    #[test]
    fn tablo_metni() {
        assert_eq!(
            extract_fixture("odemeler.xlsx").unwrap(),
            [
                row("Ödemeler", 1, "Borçlu | Tutar | Açıklama"),
                row("Ödemeler", 2, "Örnek Ticaret | 1500.5 | Kira Sözleşmesi"),
                row("Ödemeler", 42, "Toplam | 4.6 | gecikmiş alacak"),
                row("Arşiv & Eski", 1, "Esas no | 2026114"),
            ]
        );
    }

    #[test]
    fn bozuk_zip_ve_olmayan_dosya() {
        assert_eq!(extract_fixture("bozuk.xlsx"), Err(ExtractError::Corrupt));
        assert_eq!(extract_fixture("yok.xlsx"), Err(ExtractError::Io));
    }

    /// Sonuç hata da olabilir, metin de; önemli olan panik olmamasıdır.
    #[test]
    fn bozulan_baytlar_panik_yapmaz() {
        let original = include_bytes!("../../tests/fixtures/odemeler.xlsx");
        for i in 0..original.len() {
            assert!(read_workbook(Cursor::new(&original[..i]), LIMITS).is_err());

            let mut broken = original.to_vec();
            broken[i] ^= 0xFF;
            let _ = read_workbook(Cursor::new(&broken), LIMITS);
        }
    }

    #[test]
    fn hucre_turleri() {
        let body = r#"<row><c t="s"><v>1</v></c><c t="inlineStr"><is><t>a &amp; b</t></is></c></row>
            <row><c t="str"><f>A1&amp;"x"</f><v>sonuç</v></c><c t="b"><v>1</v></c><c t="e"><v>#N/A</v></c></row>
            <row r="9"><c/><c t="s"><v>99</v></c></row>
            <row><c><v>7</v></c><c t="d"><v>2026-01-02</v></c></row>"#;
        assert_eq!(
            read_workbook(book(body), LIMITS).unwrap(),
            [
                row("S", 1, "iki | a & b"),
                row("S", 2, "sonuç"),
                row("S", 10, "7 | 2026-01-02"),
            ]
        );
    }

    #[test]
    fn sayilar_excelin_gosterdigi_gibi() {
        for (stored, expected) in [
            ("4.5999999999999996", "4.6"),
            ("0.30000000000000004", "0.3"),
            ("2026114", "2026114"),
            ("1500.50", "1500.5"),
            ("1.2E+3", "1200"),
            ("-7", "-7"),
            ("0", "0"),
            ("1E+300", "1E+300"),
            ("NaN", "NaN"),
            ("metin", "metin"),
        ] {
            assert_eq!(plain_number(stored), expected);
        }
    }

    #[test]
    fn okunus_ve_satir_sonu_kodu_atlanir() {
        let strings = "<sst><si><t>bir_x000D_\niki</t><rPh><t>okunuş</t></rPh></si></sst>";
        let sheet = r#"<worksheet><row><c t="s"><v>0</v></c></row></worksheet>"#;
        let pages = read_workbook(parts(sheet, strings), LIMITS).unwrap();
        assert_eq!(pages, [row("S", 1, "bir\niki")]);
    }

    #[test]
    fn sinira_kadar_okunur() {
        let body = r#"<row><c t="s"><v>0</v></c><c><v>1</v></c></row><row><c><v>2</v></c></row>
            <row><c><v>3</v></c></row>"#;
        assert_eq!(texts(body, LIMITS), ["bir | 1", "2", "3"]);
        assert_eq!(texts(body, Limits { rows: 2, ..LIMITS }), ["bir | 1", "2"]);
        // Yarım kalan satır alınmaz.
        assert_eq!(texts(body, Limits { cells: 1, ..LIMITS }), [""; 0]);
        assert_eq!(texts(body, Limits { cells: 3, ..LIMITS }), ["bir | 1", "2"]);
        // İki ortak metin 6, ilk satır 10 bayttır; ikinci satıra 4 bayt gerekir.
        assert_eq!(texts(body, Limits { text: 13, ..LIMITS }), ["bir | 1"]);
        // Sığmayan ortak metin aranmaz, kalanı okunur.
        assert_eq!(texts(body, Limits { text: 4, ..LIMITS }), [""; 0]);

        // Bayt sınırı: sayfanın ortasında biter.
        let long = "<row><c><v>5</v></c></row>".repeat(1000);
        let found = texts(
            &long,
            Limits {
                bytes: 5_000,
                ..LIMITS
            },
        );
        assert!((100..200).contains(&found.len()), "{}", found.len());
    }

    #[test]
    fn bozuk_icerik() {
        for sheet in [
            "",
            "<baska/>",
            "<worksheet><row>",
            r#"<worksheet><row r="x"/></worksheet>"#,
            r#"<worksheet><row><c t="s"><v>x</v></c></row></worksheet>"#,
        ] {
            let result = read_workbook(parts(sheet, STRINGS), LIMITS);
            assert_eq!(result, Err(ExtractError::Corrupt), "{sheet}");
        }
        let sheet = "<worksheet/>";
        let result = read_workbook(parts(sheet, "<sst><si>"), LIMITS);
        assert_eq!(result, Err(ExtractError::Corrupt));
    }
}
