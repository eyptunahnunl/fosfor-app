//! Düz metin (.txt) okuyucusu. Konum satır numarasıdır: Not Defteri de onu gösterir,
//! düz metinde "paragraf" ise belirsizdir.

use std::path::Path;

use super::plain::{self, Parser, push_row};
use super::{ExtractError, Extractor, Page};

const VERSION: u32 = 1;

/// Dosyanın en çok bu kadarı okunur; kalanı aranmaz. Dizin, metnin yaklaşık iki katı yer
/// tutar ve her satırda geçen bir kelimede arama MB başına 11 ms uzar (ölçüldü). 5 MB
/// binlerce sayfadır; daha büyüğü neredeyse hep günlük dosyasıdır.
const MAX_BYTES: u64 = 5 * 1024 * 1024;

/// Bundan kısa satırın devamı aranmaz: liste satırları birleşmesin.
const MIN_WRAPPED_CHARS: usize = 40;
/// Birleşen satırların toplamı için üst sınır.
const MAX_JOINED_BYTES: usize = 2000;

pub struct TxtExtractor;

impl Extractor for TxtExtractor {
    fn version(&self) -> u32 {
        VERSION
    }

    /// Boş dosya hata değildir; adıyla bulunur.
    fn extract(&self, path: &Path) -> Result<Vec<Page>, ExtractError> {
        plain::read(path, MAX_BYTES, Lines::default)
    }
}

/// Her dolu satır bir parçadır. Editörün sabit genişlikte böldüğü cümle ise birleştirilir,
/// yoksa satır sonuna denk gelen tam ifade bulunamazdı. Parça ilk satırın numarasını taşır.
#[derive(Default)]
struct Lines {
    pages: Vec<Page>,
    /// Bitmiş satır sayısı
    count: u32,
    line: String,
    /// Devamı gelebilecek parça
    joined: String,
    joined_from: u32,
    last_line_chars: usize,
}

impl Lines {
    fn end_line(&mut self) {
        self.count += 1;
        let line = self.line.trim();
        // Uzun bir satırdan sonra küçük harfle başlayan satır, önceki cümlenin devamıdır.
        let continues = self.last_line_chars >= MIN_WRAPPED_CHARS
            && self.joined.len() + line.len() <= MAX_JOINED_BYTES
            && line.starts_with(char::is_lowercase);
        if continues {
            self.joined.push(' ');
        } else {
            push_row(&mut self.pages, self.joined_from, &self.joined);
            self.joined.clear();
            self.joined_from = self.count;
        }
        self.joined.push_str(line);
        self.last_line_chars = line.chars().count();
        self.line.clear();
    }
}

impl Parser for Lines {
    fn push(&mut self, character: char) {
        if character == '\n' {
            self.end_line();
        } else {
            self.line.push(character);
        }
    }

    fn finish(mut self) -> Vec<Page> {
        self.end_line();
        push_row(&mut self.pages, self.joined_from, &self.joined);
        self.pages
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extract::plain::tests::rows;

    fn lines(text: &str) -> Vec<(u32, String)> {
        rows(&TxtExtractor, text.as_bytes()).unwrap()
    }

    fn expect(rows: &[(u32, &str)]) -> Vec<(u32, String)> {
        rows.iter()
            .map(|(n, text)| (*n, text.to_string()))
            .collect()
    }

    #[test]
    fn her_dolu_satir_kendi_numarasiyla_gelir() {
        assert_eq!(
            lines("Toplantı notu\r\n\r\n  \r\n\tKira sözleşmesi \r\nAlacak"),
            expect(&[(1, "Toplantı notu"), (4, "Kira sözleşmesi"), (5, "Alacak")])
        );
    }

    #[test]
    fn sabit_genislikte_bolunmus_cumle_birlesir() {
        let text = "Kiracı, her ayın beşinci gününe kadar kira\n\
                    bedelini ödemeyi kabul eder.\n\
                    Depozito üç aylıktır.\n\nelma\narmut";
        assert_eq!(
            lines(text),
            expect(&[
                (
                    1,
                    "Kiracı, her ayın beşinci gününe kadar kira bedelini ödemeyi kabul eder."
                ),
                (3, "Depozito üç aylıktır."),
                (5, "elma"),
                (6, "armut"),
            ])
        );
    }

    #[test]
    fn kucuk_harfli_uzun_dosya_tek_parcaya_donusmez() {
        let text = "küçük harfle başlayan ve uzun olan bir satır\n".repeat(1000);
        let rows = lines(&text);
        assert!(rows.len() > 10);
        assert!(rows.iter().all(|(_, text)| text.len() <= MAX_JOINED_BYTES));
    }

    #[test]
    fn bos_dosya_hata_degildir() {
        assert_eq!(lines(""), []);
        assert_eq!(lines(" \n\n"), []);
    }
}
