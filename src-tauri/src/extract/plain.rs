//! Düz metin ve CSV okuyucularının ortak kısmı: kodlamayı tanır, dosyayı parça parça
//! okuyup karakterlere çevirir.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use super::{ExtractError, Page, Place};

const CHUNK_BYTES: usize = 64 * 1024;

/// Bundan uzun satır (tek satırlık veri dökümü) aynı numarayla birden çok parçaya bölünür;
/// arama, eşleşen parçanın bütün metnini okur.
const MAX_PIECE_BYTES: usize = 8 * 1024;

/// Karakterleri sırayla alıp parçalara ayıran taraf. Satır sonu her zaman `\n` gelir.
pub trait Parser {
    fn push(&mut self, character: char);
    fn finish(self) -> Vec<Page>;
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Encoding {
    Utf8,
    Utf16Le,
    Utf16Be,
    Windows1254,
}

enum ReadError {
    NotUtf8,
    Extract(ExtractError),
}

impl From<io::Error> for ReadError {
    fn from(error: io::Error) -> Self {
        ReadError::Extract(error.into())
    }
}

/// Dosyanın ilk `max_bytes` baytını `new_parser`ın ürettiği ayrıştırıcıya verir. UTF-8 olmadığı yolda anlaşılırsa
/// baştan, yeni bir ayrıştırıcıyla Windows-1254 olarak okunur.
pub fn read<P: Parser>(
    path: &Path,
    max_bytes: u64,
    new_parser: impl Fn() -> P,
) -> Result<Vec<Page>, ExtractError> {
    let mut file = File::open(path)?;
    let (encoding, start) = detect_bom(&mut file)?;
    let mut read_as = |encoding| {
        file.seek(SeekFrom::Start(start))?;
        parse(&mut file, max_bytes, encoding, new_parser())
    };
    let result = match read_as(encoding) {
        Err(ReadError::NotUtf8) => read_as(Encoding::Windows1254),
        other => other,
    };
    result.map_err(|error| match error {
        ReadError::Extract(error) => error,
        ReadError::NotUtf8 => ExtractError::Corrupt,
    })
}

/// Dosya başındaki kodlama işaretine (BOM) bakar; kodlamayı ve metnin başladığı yeri döner.
fn detect_bom(file: &mut File) -> io::Result<(Encoding, u64)> {
    let mut start = Vec::new();
    file.take(3).read_to_end(&mut start)?;
    Ok(match start.as_slice() {
        [0xEF, 0xBB, 0xBF] => (Encoding::Utf8, 3),
        [0xFF, 0xFE, ..] => (Encoding::Utf16Le, 2),
        [0xFE, 0xFF, ..] => (Encoding::Utf16Be, 2),
        _ => (Encoding::Utf8, 0),
    })
}

fn parse<P: Parser>(
    file: &mut File,
    max_bytes: u64,
    encoding: Encoding,
    mut parser: P,
) -> Result<Vec<Page>, ReadError> {
    let mut decoder = Decoder::new(encoding);
    let mut left = max_bytes;
    let mut total: u64 = 0;
    let mut strange: u64 = 0;
    let mut after_cr = false;

    loop {
        let mut chunk = Vec::new();
        file.take(left.min(CHUNK_BYTES as u64))
            .read_to_end(&mut chunk)?;
        left -= chunk.len() as u64;

        let text = if chunk.is_empty() {
            decoder.finish(left == 0)?
        } else {
            decoder.decode(&chunk)?
        };
        for character in text.chars() {
            total += 1;
            strange += u64::from(is_strange(character));
            match character {
                // Metinde NUL bulunmaz; bu, uzantısı .txt olan başka bir dosyadır.
                '\0' => return Err(ReadError::Extract(ExtractError::Corrupt)),
                '\n' if after_cr => {} // "\r\n" tek satır sonudur
                '\r' => parser.push('\n'),
                other => parser.push(other),
            }
            after_cr = character == '\r';
        }
        // Yirmi karakterden birden fazlası garipse içerik metin değildir.
        if strange * 20 > total {
            return Err(ReadError::Extract(ExtractError::Corrupt));
        }
        if chunk.is_empty() {
            return Ok(parser.finish());
        }
    }
}

/// Denetim karakteri veya çözülemeyen bayt. Renkli günlüklerdeki ESC de sayılır ama
/// sınırın altında kalır.
fn is_strange(character: char) -> bool {
    character == char::REPLACEMENT_CHARACTER
        || (character.is_control() && !matches!(character, '\t' | '\n' | '\r' | '\x0c'))
}

/// Baytları parça parça metne çevirir. Parçanın sonunda yarım kalan karakter `pending`
/// içinde sonraki parçayı bekler.
struct Decoder {
    encoding: Encoding,
    pending: Vec<u8>,
    saw_non_ascii: bool,
}

impl Decoder {
    fn new(encoding: Encoding) -> Self {
        Decoder {
            encoding,
            pending: Vec::new(),
            saw_non_ascii: false,
        }
    }

    fn decode(&mut self, bytes: &[u8]) -> Result<String, ReadError> {
        self.pending.extend_from_slice(bytes);
        let (text, used) = match self.encoding {
            Encoding::Utf8 => {
                let valid = match std::str::from_utf8(&self.pending) {
                    Ok(text) => text,
                    // `error_len` boşsa hata değil, sonu henüz okunmamış bir karakterdir.
                    Err(error) if error.error_len().is_none() => {
                        let valid = &self.pending[..error.valid_up_to()];
                        std::str::from_utf8(valid).map_err(|_| ReadError::NotUtf8)?
                    }
                    Err(_) => return Err(ReadError::NotUtf8),
                };
                (valid.to_string(), valid.len())
            }
            Encoding::Utf16Le => decode_utf16(&self.pending, u16::from_le_bytes),
            Encoding::Utf16Be => decode_utf16(&self.pending, u16::from_be_bytes),
            Encoding::Windows1254 => (
                self.pending
                    .iter()
                    .map(|&byte| windows_1254(byte))
                    .collect(),
                self.pending.len(),
            ),
        };
        self.pending.drain(..used);
        self.saw_non_ascii |= !text.is_ascii();
        Ok(text)
    }

    /// Dosya bitti. Yarım kalan UTF-8 karakteri, dosya sınırda kesildiyse veya daha önce
    /// geçerli bir Türkçe harf görüldüyse atılır. Yoksa dosya Windows-1254'tür: orada
    /// sondaki "ı", yarım bir UTF-8 karakterine benzer.
    fn finish(&mut self, cut: bool) -> Result<String, ReadError> {
        if self.pending.is_empty() || cut || self.saw_non_ascii {
            return Ok(String::new());
        }
        match self.encoding {
            Encoding::Utf8 => Err(ReadError::NotUtf8),
            _ => Ok(String::new()),
        }
    }
}

/// Metni ve kullanılan bayt sayısını döner.
fn decode_utf16(bytes: &[u8], unit: fn([u8; 2]) -> u16) -> (String, usize) {
    let (pairs, _) = bytes.as_chunks::<2>();
    let mut units: Vec<u16> = pairs.iter().map(|&pair| unit(pair)).collect();
    // Emoji gibi karakterler iki birimdir; ikincisi sonraki parçada olabilir.
    if units
        .last()
        .is_some_and(|last| (0xD800..0xDC00).contains(last))
    {
        units.pop();
    }
    (String::from_utf16_lossy(&units), units.len() * 2)
}

/// Windows'un Türkçe kod sayfası. 0xA0 ve sonrası, altı Türkçe harf dışında Unicode ile
/// aynıdır; 0x80-0x9F arası tablodadır. Tanımsız baytlar denetim karakteri olarak kalır.
fn windows_1254(byte: u8) -> char {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', '\u{8e}',
        '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}',
        '\u{9e}', 'Ÿ',
    ];
    match byte {
        0x80..=0x9F => HIGH[usize::from(byte - 0x80)],
        0xD0 => 'Ğ',
        0xDD => 'İ',
        0xDE => 'Ş',
        0xF0 => 'ğ',
        0xFD => 'ı',
        0xFE => 'ş',
        _ => char::from(byte),
    }
}

/// Satırı ekler: boşsa atlar, çok uzunsa kelime arasından böler.
pub fn push_row(pages: &mut Vec<Page>, number: u32, text: &str) {
    let mut rest = text.trim();
    while !rest.is_empty() {
        let (piece, after) = rest.split_at(piece_end(rest));
        pages.push(Page {
            place: Place::Row {
                sheet: None,
                number,
            },
            text: piece.trim_end().to_string(),
        });
        rest = after.trim_start();
    }
}

fn piece_end(text: &str) -> usize {
    if text.len() <= MAX_PIECE_BYTES {
        return text.len();
    }
    let limit = text.floor_char_boundary(MAX_PIECE_BYTES);
    match text[..limit].rfind(char::is_whitespace) {
        Some(space) if space > 0 => space,
        _ => limit,
    }
}

#[cfg(test)]
pub mod tests {
    use tempfile::TempDir;

    use super::*;
    use crate::extract::Extractor;

    /// İçeriği geçici bir dosyaya yazıp okur; (satır, metin) çiftleri döner.
    pub fn rows(
        extractor: &dyn Extractor,
        content: &[u8],
    ) -> Result<Vec<(u32, String)>, ExtractError> {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("a");
        std::fs::write(&path, content).unwrap();
        Ok(numbered(extractor.extract(&path)?))
    }

    fn numbered(pages: Vec<Page>) -> Vec<(u32, String)> {
        pages
            .into_iter()
            .map(|page| match page.place {
                Place::Row {
                    sheet: None,
                    number,
                } => (number, page.text),
                other => panic!("beklenmeyen konum: {other:?}"),
            })
            .collect()
    }

    /// Ayrıştırmadan, yalnızca çözülen metni toplar.
    struct Raw(String);

    impl Parser for Raw {
        fn push(&mut self, character: char) {
            self.0.push(character);
        }
        fn finish(self) -> Vec<Page> {
            vec![Page {
                place: Place::None,
                text: self.0,
            }]
        }
    }

    fn decoded_up_to(content: &[u8], max_bytes: u64) -> Result<String, ExtractError> {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("a.txt");
        std::fs::write(&path, content).unwrap();
        Ok(read(&path, max_bytes, || Raw(String::new()))?
            .remove(0)
            .text)
    }

    fn decoded(content: &[u8]) -> Result<String, ExtractError> {
        decoded_up_to(content, u64::MAX)
    }

    const TURKISH: &str = "Çağrı ĞÜŞİÖÇ ğüşıöç “tırnak” – 5 €";

    fn with_bom(bom: &[u8], units: impl Iterator<Item = [u8; 2]>) -> Vec<u8> {
        bom.iter().copied().chain(units.flatten()).collect()
    }

    fn windows_1254_bytes(text: &str) -> Vec<u8> {
        text.chars()
            .map(|c| (0..=255).find(|&byte| windows_1254(byte) == c).unwrap())
            .collect()
    }

    #[test]
    fn her_kodlamada_turkce_harfler_dogru() {
        let utf8 = TURKISH.as_bytes().to_vec();
        let utf8_bom = [b"\xEF\xBB\xBF", TURKISH.as_bytes()].concat();
        let utf16_le = with_bom(b"\xFF\xFE", TURKISH.encode_utf16().map(u16::to_le_bytes));
        let utf16_be = with_bom(b"\xFE\xFF", TURKISH.encode_utf16().map(u16::to_be_bytes));
        let windows = windows_1254_bytes(TURKISH);
        for content in [utf8, utf8_bom, utf16_le, utf16_be, windows] {
            assert_eq!(decoded(&content).unwrap(), TURKISH);
        }
    }

    /// Beklenen değer Python'un cp1254 çözücüsüyle üretildi; tanımsız baytlar çıkarıldı.
    #[test]
    fn windows_1254_tablosu_dogru() {
        let expected = "€‚ƒ„…†‡ˆ‰Š‹Œ‘’“”•–—˜™š›œŸ\u{a0}¡¢£¤¥¦§¨©ª«¬\u{ad}®¯°±²³´µ¶·¸¹º»¼½¾¿ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏĞÑÒÓÔÕÖ×ØÙÚÛÜİŞßàáâãäåæçèéêëìíîïğñòóôõö÷øùúûüışÿ";
        let undefined = [0x81, 0x8D, 0x8E, 0x8F, 0x90, 0x9D, 0x9E];
        let table: String = (0x80..=0xFF)
            .filter(|byte| !undefined.contains(byte))
            .map(windows_1254)
            .collect();
        assert_eq!(table, expected);
        assert!((0..0x80).all(|byte| windows_1254(byte) == char::from(byte)));
    }

    #[test]
    fn okuma_parcasinin_sinirindaki_karakter_bolunmez() {
        for shift in 0..4 {
            let text = format!("{}{}", "a".repeat(shift), "ş😀".repeat(CHUNK_BYTES / 3));
            assert!(decoded(text.as_bytes()).unwrap() == text);
            let utf16 = with_bom(b"\xFF\xFE", text.encode_utf16().map(u16::to_le_bytes));
            assert!(decoded(&utf16).unwrap() == text);
        }
    }

    #[test]
    fn utf8_olmadigi_gec_anlasilan_dosya_bastan_okunur() {
        let text = format!("{} sözleşme", "a".repeat(3 * CHUNK_BYTES));
        assert!(decoded(&windows_1254_bytes(&text)).unwrap() == text);
    }

    #[test]
    fn yarim_kalan_son_karakter() {
        // Windows-1254'te sondaki harf yarım bir UTF-8 karakterine benzer.
        assert_eq!(decoded(b"kap\xFD").unwrap(), "kapı");
        assert_eq!(decoded(b"ya\xF0").unwrap(), "yağ");
        assert_eq!(decoded(b"kap\xDD").unwrap(), "kapİ");
        // Yarıda kesilmiş UTF-8 dosyası yine UTF-8'dir.
        assert_eq!(decoded("şş".as_bytes()[..3].as_ref()).unwrap(), "ş");
    }

    #[test]
    fn sinirdan_sonrasi_okunmaz() {
        assert_eq!(decoded_up_to(b"bir iki", 3).unwrap(), "bir");
        // Sınır "ş"nin ortasına denk geliyor.
        assert_eq!(decoded_up_to("abcş".as_bytes(), 4).unwrap(), "abc");
    }

    #[test]
    fn satir_sonlari_tek_bicime_gelir() {
        assert_eq!(
            decoded(b"a\r\nb\rc\nd\r\n\r\ne").unwrap(),
            "a\nb\nc\nd\n\ne"
        );
    }

    #[test]
    fn ikili_icerik_metin_sayilmaz() {
        let noise: Vec<u8> = (1..=255).cycle().take(10_000).collect();
        for content in [b"MZ\x90\0\x03".as_slice(), b"k\0i\0r\0a\0", &noise] {
            assert_eq!(decoded(content), Err(ExtractError::Corrupt));
        }
        // Renkli günlük çıktısı metindir.
        let log = "\u{1b}[32mBİLGİ\u{1b}[0m belge kaydedildi, sıradaki işe geçiliyor\n";
        assert_eq!(decoded(log.as_bytes()).unwrap(), log);
    }

    #[test]
    fn cok_uzun_satir_kelime_arasindan_bolunur() {
        let text = "şık ".repeat(5000);
        let mut pages = Vec::new();
        push_row(&mut pages, 7, &text);
        assert!(pages.len() > 1);
        assert!(pages.iter().all(|page| page.text.len() <= MAX_PIECE_BYTES));
        let rows = numbered(pages);
        assert!(rows.iter().all(|(number, _)| *number == 7));
        let joined: Vec<_> = rows.into_iter().map(|(_, text)| text).collect();
        assert_eq!(joined.join(" "), text.trim());

        // Boşluksuz satır da bölünür, harfin ortasından değil.
        let mut pages = Vec::new();
        push_row(&mut pages, 1, &"ş".repeat(MAX_PIECE_BYTES));
        assert_eq!(pages.len(), 2);
    }
}
