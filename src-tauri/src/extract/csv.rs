//! CSV okuyucusu. Bir satırın alanları tek parçadır ve ` | ` ile ayrılır; aynı satırdaki
//! kelimeler birlikte görünür.

use std::path::Path;

use super::plain::{self, Parser, push_row};
use super::{ExtractError, Extractor, Page};

const VERSION: u32 = 1;

/// Dosyanın en çok bu kadarı okunur; kalanı aranmaz. Dizin, metnin yaklaşık iki katı yer
/// tutar ve her satırda geçen bir kelimede arama MB başına 11 ms uzar (ölçüldü). 10 MB
/// yaklaşık 100.000 satırdır.
const MAX_BYTES: u64 = 10 * 1024 * 1024;

/// Eşitlikte öndeki seçilir. Virgül sonda: `1,5;2,5` gibi ondalık virgüllerle karışır.
const DELIMITERS: [char; 3] = ['\t', ';', ','];
/// Ayırıcıyı tanımak için dosyanın başından bakılan kısım.
const SAMPLE_BYTES: usize = 64 * 1024;

const SEPARATOR: &str = " | ";

/// Excel hücresinin en uzun hâli. Tırnaklı alan bunu aşarsa kapanış tırnağı unutulmuş
/// demektir; dosyanın kalanı tek alana dönüşmesin.
const MAX_QUOTED_BYTES: usize = 32 * 1024;

pub struct CsvExtractor;

impl Extractor for CsvExtractor {
    fn version(&self) -> u32 {
        VERSION
    }

    /// Boş dosya hata değildir; adıyla bulunur.
    fn extract(&self, path: &Path) -> Result<Vec<Page>, ExtractError> {
        plain::read(path, MAX_BYTES, Csv::default)
    }
}

/// Alanın neresindeyiz?
#[derive(Default, PartialEq)]
enum State {
    /// Alan tırnakla başlamadı; içindeki tırnak sıradan karakterdir.
    #[default]
    Plain,
    Quoted,
    /// Tırnaklı alanda tırnak geldi: kapanış da olabilir, `""` kaçışının ilk yarısı da.
    QuoteInQuoted,
}

#[derive(Default)]
struct Csv {
    pages: Vec<Page>,
    /// Ayırıcı bulunana kadar biriken metin
    sample: String,
    started: bool,
    /// Tek sütunlu dosyada yoktur.
    delimiter: Option<char>,
    state: State,
    field: String,
    row: String,
    /// Bitmiş satır sayısı. Tırnak içindeki satır sonu sayılmaz; Excel de böyle numaralar.
    count: u32,
}

impl Csv {
    /// Ayırıcıyı seçer ve biriken metni işler.
    fn start(&mut self) {
        self.started = true;
        let sample = std::mem::take(&mut self.sample);
        let (delimiter, text) = match declared_delimiter(&sample) {
            Some((delimiter, rest)) => (Some(delimiter), rest),
            None => (guess_delimiter(&sample), sample.as_str()),
        };
        self.delimiter = delimiter;
        for character in text.chars() {
            self.step(character);
        }
    }

    fn step(&mut self, character: char) {
        match self.state {
            State::Quoted => match character {
                '"' => self.state = State::QuoteInQuoted,
                _ => {
                    self.field
                        .push(if character == '\n' { ' ' } else { character });
                    if self.field.len() > MAX_QUOTED_BYTES {
                        self.state = State::Plain;
                    }
                }
            },
            State::QuoteInQuoted if character == '"' => {
                self.field.push('"');
                self.state = State::Quoted;
            }
            State::QuoteInQuoted | State::Plain => {
                self.state = State::Plain;
                if character == '\n' {
                    self.end_row();
                } else if Some(character) == self.delimiter {
                    self.end_field();
                } else if character == '"' && self.field.is_empty() {
                    self.state = State::Quoted;
                } else {
                    self.field.push(character);
                }
            }
        }
    }

    fn end_field(&mut self) {
        let field = self.field.trim();
        if !field.is_empty() {
            if !self.row.is_empty() {
                self.row.push_str(SEPARATOR);
            }
            self.row.push_str(field);
        }
        self.field.clear();
    }

    fn end_row(&mut self) {
        self.end_field();
        self.count += 1;
        push_row(&mut self.pages, self.count, &self.row);
        self.row.clear();
    }
}

impl Parser for Csv {
    fn push(&mut self, character: char) {
        if self.started {
            self.step(character);
            return;
        }
        self.sample.push(character);
        if self.sample.len() >= SAMPLE_BYTES {
            self.start();
        }
    }

    fn finish(mut self) -> Vec<Page> {
        if !self.started {
            self.start();
        }
        self.end_row();
        self.pages
    }
}

/// Excel'in tanıdığı `sep=;` ilk satırı. Excel bu satırı göstermez ve saymaz.
fn declared_delimiter(sample: &str) -> Option<(char, &str)> {
    let (first, rest) = sample.split_once('\n')?;
    let mut value = first.trim_matches('"').strip_prefix("sep=")?.chars();
    match (value.next(), value.next()) {
        (Some(delimiter), None) => Some((delimiter, rest)),
        _ => None,
    }
}

/// En çok satırda aynı sayıda geçen ayırıcı. Tırnak içindekiler sayılmaz.
fn guess_delimiter(sample: &str) -> Option<char> {
    let mut counts: Vec<[u32; 3]> = vec![[0; 3]];
    let mut quoted = false;
    for character in sample.chars() {
        match character {
            '"' => quoted = !quoted,
            _ if quoted => {}
            '\n' => counts.push([0; 3]),
            _ => {
                if let Some(i) = DELIMITERS.iter().position(|&d| d == character)
                    && let Some(last) = counts.last_mut()
                {
                    last[i] += 1;
                }
            }
        }
    }

    let mut best = None;
    let mut best_rows = 0;
    for (i, &delimiter) in DELIMITERS.iter().enumerate() {
        let mut column: Vec<u32> = counts.iter().map(|row| row[i]).filter(|&n| n > 0).collect();
        column.sort_unstable();
        let rows = column.chunk_by(|a, b| a == b).map(<[u32]>::len).max();
        if rows.unwrap_or(0) > best_rows {
            best = Some(delimiter);
            best_rows = rows.unwrap_or(0);
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extract::plain::tests::rows;

    fn check(content: &str, expected: &[(u32, &str)]) {
        let expected: Vec<_> = expected
            .iter()
            .map(|(number, text)| (*number, text.to_string()))
            .collect();
        assert_eq!(rows(&CsvExtractor, content.as_bytes()).unwrap(), expected);
    }

    #[test]
    fn ayiriciyi_tanir() {
        let expected = [(1, "Ad | Tutar"), (2, "Örnek A.Ş. | 1.500")];
        for delimiter in [",", ";", "\t"] {
            let content = "Ad@Tutar\nÖrnek A.Ş.@1.500\n".replace('@', delimiter);
            check(&content, &expected);
        }
    }

    #[test]
    fn ondalik_virgul_ayirici_sanilmaz() {
        check(
            "1,5;2,5;3,5\n4,5;5,5;6,5",
            &[(1, "1,5 | 2,5 | 3,5"), (2, "4,5 | 5,5 | 6,5")],
        );
        check(
            "Gider raporu, 2026\n\nKalem;Tutar\nKira;1.500,50\nAidat;200",
            &[
                (1, "Gider raporu, 2026"),
                (3, "Kalem | Tutar"),
                (4, "Kira | 1.500,50"),
                (5, "Aidat | 200"),
            ],
        );
    }

    #[test]
    fn tirnakli_alanlar() {
        check(
            "Ad,Not\r\n\"Örnek, Kişi\",\"\"\"Kira\"\" bedeli\r\nödenmedi\"\r\n,5\" boru\r\n",
            &[
                (1, "Ad | Not"),
                (2, "Örnek, Kişi | \"Kira\" bedeli ödenmedi"),
                (3, "5\" boru"),
            ],
        );
    }

    #[test]
    fn excelin_ayirici_satiri_sayilmaz() {
        check(
            "sep=;\r\nAd;Not\r\n1,5;x",
            &[(1, "Ad | Not"), (2, "1,5 | x")],
        );
    }

    #[test]
    fn tek_sutun_ve_bos_satirlar() {
        check("Ad\n\nAyşe\n;;;\n", &[(1, "Ad"), (3, "Ayşe")]);
        check("", &[]);
    }

    #[test]
    fn kapanmayan_tirnak_dosyanin_kalanini_yutmaz() {
        let content = format!("a,\"b\n{}", "satır,değer\n".repeat(10_000));
        let rows = rows(&CsvExtractor, content.as_bytes()).unwrap();
        assert!(rows.len() > 5_000);
        assert_eq!(rows.last().unwrap().1, "satır | değer");
    }

    #[test]
    fn ornekten_buyuk_dosya_eksiksiz_okunur() {
        let content = "satır;değer\n".repeat(20_000);
        let rows = rows(&CsvExtractor, content.as_bytes()).unwrap();
        assert_eq!(rows.len(), 20_000);
        assert!(rows.iter().all(|(_, text)| text == "satır | değer"));
        assert_eq!(rows.last().unwrap().0, 20_000);
    }
}
