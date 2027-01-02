//! UYAP belgesi (.udf) okuyucusu. Bir .udf, içinde `content.xml` bulunan bir zip'tir:
//!
//! ```xml
//! <template format_id="1.8">
//!   <content><![CDATA[belgenin bütün metni]]></content>
//!   <elements>
//!     <paragraph><content startOffset="0" length="5" /></paragraph>
//!   </elements>
//! </template>
//! ```
//!
//! Üst bilgi, gövde, tablo hücreleri ve alt bilgi aynı metin havuzunu kullanır; hepsinde
//! paragraflar `<paragraph>` öğesidir (`header`, `footer`, `table/row/cell` içinde olsa da).
//!
//! `startOffset` ve `length` UTF-16 birimi sayılır, çünkü UYAP editörü bir Java programıdır
//! ve Java metni böyle sayar. Bu gerçek bir UYAP dosyasıyla doğrulanmadı; fark yalnızca
//! emoji gibi nadir karakterlerde ortaya çıkar.

use std::fs::File;
use std::io::{BufReader, Read, Seek};
use std::ops::Range;
use std::path::Path;

use quick_xml::Reader;
use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::{BytesStart, Event};
use zip::ZipArchive;
use zip::result::ZipError;

use super::{ExtractError, Extractor, Page, Place};

const VERSION: u32 = 1;

/// Açılmış `content.xml` için üst sınır (zip bombasına karşı). Resimler de bu dosyanın
/// içinde durur, gerçek belgeler yine de bunun çok altındadır.
const MAX_XML_BYTES: u64 = 100 * 1024 * 1024;

pub struct UdfExtractor;

impl Extractor for UdfExtractor {
    fn version(&self) -> u32 {
        VERSION
    }

    fn extract(&self, path: &Path) -> Result<Vec<Page>, ExtractError> {
        let file = BufReader::new(File::open(path)?);
        let xml = read_content_xml(file, MAX_XML_BYTES)?;
        let pages = parse_content(&xml)?;
        if pages.is_empty() {
            return Err(ExtractError::NoText);
        }
        Ok(pages)
    }
}

fn read_content_xml(file: impl Read + Seek, max_bytes: u64) -> Result<String, ExtractError> {
    let mut archive = ZipArchive::new(file).map_err(zip_error)?;
    let entry = archive.by_name("content.xml").map_err(zip_error)?;

    // Zip'in bildirdiği boyuta güvenilmez; sınırın bir bayt fazlasına kadar okunur.
    let mut xml = Vec::new();
    entry.take(max_bytes + 1).read_to_end(&mut xml)?;
    if xml.len() as u64 > max_bytes {
        return Err(ExtractError::Corrupt);
    }
    String::from_utf8(xml).map_err(|_| ExtractError::Corrupt)
}

fn zip_error(error: ZipError) -> ExtractError {
    match error {
        ZipError::Io(error) => error.into(),
        ZipError::UnsupportedArchive(ZipError::PASSWORD_REQUIRED) => ExtractError::Encrypted,
        _ => ExtractError::Corrupt,
    }
}

/// XML'den okunan ham bilgi.
#[derive(Default)]
struct Content {
    /// Metin havuzu.
    text: String,
    /// Her paragrafın havuzda gösterdiği aralıklar (UTF-16 birimi), belge sırasıyla.
    paragraphs: Vec<Vec<Range<usize>>>,
    /// Okunamayan bir `startOffset` veya `length` görüldü mü?
    bad_offsets: bool,
}

/// XML'i baştan sona bir kez okur.
fn read_xml(xml: &str) -> Result<Content, ExtractError> {
    let mut reader = Reader::from_str(xml);
    // `<content ... />` gibi boş etiketler de Start + End olarak gelsin.
    reader.config_mut().expand_empty_elements = true;

    let mut content = Content::default();
    let mut cdata = String::new();
    let mut plain = String::new(); // CDATA kullanmayan dosyalar için
    let mut open: Vec<usize> = Vec::new(); // açık paragrafların sıraları
    let mut depth = 0; // kapanmamış etiket sayısı
    let mut in_pool = false; // kökün altındaki <content> içinde miyiz?
    let mut found_pool = false;

    loop {
        match reader.read_event().map_err(|_| ExtractError::Corrupt)? {
            Event::Start(tag) => {
                depth += 1;
                let name = tag.local_name().into_inner();
                if depth == 1 && name != "template" {
                    return Err(ExtractError::Corrupt);
                }
                // Havuz ile paragraf parçalarının adı aynı ("content"); derinlik ayırır.
                if depth == 2 && name == "content" {
                    in_pool = true;
                    found_pool = true;
                } else if name == "paragraph" {
                    open.push(content.paragraphs.len());
                    content.paragraphs.push(Vec::new());
                } else if let Some(&index) = open.last() {
                    // content, field, space, tab, image...: konum bildiren her öğe.
                    match range_of(&tag) {
                        Ok(Some(range)) => content.paragraphs[index].push(range),
                        Ok(None) => {}
                        Err(()) => content.bad_offsets = true,
                    }
                }
            }
            Event::End(tag) => {
                depth -= 1;
                match tag.local_name().into_inner() {
                    "paragraph" => {
                        open.pop();
                    }
                    "content" if depth == 1 => in_pool = false,
                    _ => {}
                }
            }
            Event::CData(text) if in_pool => cdata.push_str(&text.xml10_content()),
            Event::Text(text) if in_pool => plain.push_str(&text.xml10_content()),
            Event::GeneralRef(reference) if in_pool => {
                let number = reference
                    .resolve_char_ref()
                    .map_err(|_| ExtractError::Corrupt)?;
                match number {
                    Some(character) => plain.push(character),
                    None => plain.push_str(
                        resolve_predefined_entity(&reference.xml10_content())
                            .ok_or(ExtractError::Corrupt)?,
                    ),
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }

    // quick-xml yarıda biten dosyada hata vermez; kapanmamış etiketi biz denetleriz.
    if depth != 0 || !found_pool {
        return Err(ExtractError::Corrupt);
    }
    // CDATA varsa çevresindeki boşluklar metne sayılmaz, yoksa konumlar kayar.
    content.text = if cdata.is_empty() { plain } else { cdata };
    Ok(content)
}

/// Öğenin gösterdiği aralık. İki öznitelik de yoksa `None`, bozuksa `Err`.
fn range_of(tag: &BytesStart) -> Result<Option<Range<usize>>, ()> {
    let number = |name: &str| -> Result<Option<usize>, ()> {
        match tag.try_get_attribute(name).map_err(|_| ())? {
            Some(attribute) => {
                let value: &str = &attribute.value;
                value.parse().map(Some).map_err(|_| ())
            }
            None => Ok(None),
        }
    };
    match (number("startOffset")?, number("length")?) {
        (Some(start), Some(length)) => {
            let end = start.checked_add(length).ok_or(())?;
            Ok(Some(start..end))
        }
        (None, None) => Ok(None),
        _ => Err(()),
    }
}

fn parse_content(xml: &str) -> Result<Vec<Page>, ExtractError> {
    let content = read_xml(xml)?;
    let texts = paragraphs_by_offset(&content)
        // Konumlara güvenilemiyorsa metin kaybolmasın diye satır satır bölünür.
        .unwrap_or_else(|| content.text.lines().map(String::from).collect());

    let pages = texts
        .iter()
        .map(|text| clean(text))
        .filter(|text| !text.trim().is_empty())
        .zip(1..)
        .map(|(text, number)| Page {
            place: Place::Paragraph { number },
            text,
        })
        .collect();
    Ok(pages)
}

/// Paragrafları konumlarına göre kurar. Bir konum bozuksa, metnin dışına taşıyorsa,
/// iki parça üst üste biniyorsa veya metnin bir kısmı hiçbir paragrafta yoksa `None`.
fn paragraphs_by_offset(content: &Content) -> Option<Vec<String>> {
    if content.bad_offsets {
        return None;
    }
    let units: Vec<u16> = content.text.encode_utf16().collect();
    // Her birim en çok bir kez kullanılır; bozuk dosya belleği şişiremez.
    let mut used = vec![false; units.len()];
    let mut texts = Vec::new();

    for ranges in &content.paragraphs {
        let mut paragraph = Vec::new();
        for range in ranges {
            // `get` aralık taşıyorsa panik yapmak yerine None döner.
            let slots = used.get_mut(range.clone())?;
            if slots.contains(&true) {
                return None;
            }
            slots.fill(true);
            paragraph.extend_from_slice(&units[range.clone()]);
        }
        // Aralık bir karakteri ortasından bölüyorsa burada hata çıkar.
        texts.push(String::from_utf16(&paragraph).ok()?);
    }

    // Boşluk ve yer tutucu dışında açıkta kalan metin olmamalı.
    let uncovered: Vec<u16> = units
        .iter()
        .zip(&used)
        .filter(|&(_, &used)| !used)
        .map(|(&unit, _)| unit)
        .collect();
    let uncovered = String::from_utf16_lossy(&uncovered);
    clean(&uncovered).trim().is_empty().then_some(texts)
}

/// Yer tutucuları atar, sekme ve satır sonlarını boşluk yapar.
fn clean(text: &str) -> String {
    text.trim_end_matches(['\n', '\r'])
        .chars()
        // U+200B boş paragrafı, U+FFFC resmin yerini gösterir.
        .filter(|&c| !matches!(c, '\u{200B}' | '\u{FFFC}'))
        .map(|c| {
            if matches!(c, '\t' | '\n' | '\r') {
                ' '
            } else {
                c
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Write};
    use std::path::PathBuf;

    use zip::ZipWriter;
    use zip::write::SimpleFileOptions;

    use super::*;

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name)
    }

    fn template(pool: &str, elements: &str) -> String {
        format!(
            "<template format_id=\"1.8\"><content><![CDATA[{pool}]]></content>\
             <elements>{elements}</elements></template>"
        )
    }

    /// Her (başlangıç, uzunluk) çifti için bir paragraf.
    fn paragraphs(ranges: &[(usize, usize)]) -> String {
        ranges
            .iter()
            .map(|(start, length)| {
                format!(
                    "<paragraph><content startOffset=\"{start}\" length=\"{length}\"/></paragraph>"
                )
            })
            .collect()
    }

    fn texts(xml: &str) -> Vec<String> {
        let pages = parse_content(xml).unwrap();
        for (page, number) in pages.iter().zip(1..) {
            assert_eq!(page.place, Place::Paragraph { number });
        }
        pages.into_iter().map(|page| page.text).collect()
    }

    fn zip_with(name: &str, content: &[u8]) -> Cursor<Vec<u8>> {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        writer
            .start_file(name, SimpleFileOptions::default())
            .unwrap();
        writer.write_all(content).unwrap();
        writer.finish().unwrap()
    }

    #[test]
    fn dilekce_metni() {
        let pages = UdfExtractor.extract(&fixture("dilekce.udf")).unwrap();
        let texts: Vec<&str> = pages.iter().map(|page| page.text.as_str()).collect();
        assert_eq!(
            texts,
            [
                "ÖRNEK DİLEKÇE",
                "Davacının alacağı, taraflar arasındaki hizmet sözleşmesinden doğmuştur.",
                "Faiz < %10 & masraflar dâhil değildir.",
            ]
        );
        assert_eq!(
            pages.into_iter().map(|p| p.place).collect::<Vec<_>>(),
            [1, 2, 3].map(|number| Place::Paragraph { number })
        );
    }

    #[test]
    fn ust_bilgi_tablo_ve_alt_bilgi_belge_sirasiyla_okunur() {
        let pool = "Üst\nGövde\nA\tB\nC\nAlt";
        let cell = |start, length| format!("<cell>{}</cell>", paragraphs(&[(start, length)]));
        let elements = format!(
            "<header>{}</header>{}<table><row>{}{}</row></table><footer>{}</footer>",
            paragraphs(&[(0, 4)]),
            paragraphs(&[(4, 6)]),
            cell(10, 4),
            cell(14, 2),
            paragraphs(&[(16, 3)]),
        );
        assert_eq!(
            texts(&template(pool, &elements)),
            ["Üst", "Gövde", "A B", "C", "Alt"]
        );
    }

    #[test]
    fn paragraftaki_parcalar_birlesir() {
        // Resim yer tutucusu, sekme ve alan; kelime iki parçaya bölünmüş.
        let pool = "\u{FFFC}Sözleş\tmesi Örnek\n\u{200B}\nson";
        let elements = "<paragraph><image startOffset=\"0\" length=\"1\"/>\
             <content startOffset=\"1\" length=\"6\"/><tab startOffset=\"7\" length=\"1\"/>\
             <content startOffset=\"8\" length=\"5\"/><field fieldName=\"ad\" startOffset=\"13\" length=\"6\"/>\
             </paragraph>\
             <paragraph><content startOffset=\"19\" length=\"2\"/></paragraph>\
             <paragraph><content startOffset=\"21\" length=\"3\"/></paragraph>";
        // Boş paragraf sayılmaz.
        assert_eq!(
            texts(&template(pool, elements)),
            ["Sözleş mesi Örnek", "son"]
        );
    }

    #[test]
    fn konumlar_utf16_birimidir() {
        // "📄" iki UTF-16 birimidir.
        let xml = template("📄 ab\ncd", &paragraphs(&[(0, 6), (6, 2)]));
        assert_eq!(texts(&xml), ["📄 ab", "cd"]);
    }

    #[test]
    fn bozuk_veya_eksik_konumda_satir_satir_bolunur() {
        let huge = usize::MAX;
        let cases = [
            String::new(),                    // hiç paragraf yok
            paragraphs(&[(0, 4)]),            // metnin yarısı açıkta
            paragraphs(&[(0, 4), (4, 99)]),   // taşıyor
            paragraphs(&[(0, 4), (huge, 1)]), // toplama taşması
            paragraphs(&[(0, 7), (0, 7)]),    // üst üste
            paragraphs(&[(0, 5), (5, 2)])
                + "<paragraph><content startOffset=\"x\" length=\"1\"/></paragraph>",
            paragraphs(&[(0, 7)]) + "<paragraph><content startOffset=\"1\"/></paragraph>",
            "<paragraph><content startOffset=\"-1\" length=\"2\"/></paragraph>".to_string(),
        ];
        for elements in cases {
            assert_eq!(
                texts(&template("bir\niki", &elements)),
                ["bir", "iki"],
                "{elements}"
            );
        }
        // Aralık bir karakteri ortadan bölüyor.
        let xml = template("📄", &paragraphs(&[(0, 1), (1, 1)]));
        assert_eq!(texts(&xml), ["📄"]);
    }

    #[test]
    fn cdata_olmadan_ve_bolunmus_cdata() {
        let plain = "<template><content>a &amp; b</content></template>";
        assert_eq!(texts(plain), ["a & b"]);
        let split = "<template>\n<content>\n<![CDATA[x]]]]><![CDATA[>y]]>\n</content>\
             <elements><paragraph><content startOffset=\"0\" length=\"5\"/></paragraph></elements></template>";
        assert_eq!(texts(split), ["x]]>y"]);
    }

    #[test]
    fn metin_yoksa_no_text() {
        for pool in ["", "\n\n", "\u{200B}\n\u{FFFC}"] {
            assert_eq!(parse_content(&template(pool, "")), Ok(Vec::new()));
        }
        let path = std::env::temp_dir().join(format!("fosfor-bos-{}.udf", std::process::id()));
        let file = zip_with("content.xml", template("", "").as_bytes());
        std::fs::write(&path, file.into_inner()).unwrap();
        let result = UdfExtractor.extract(&path);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(result, Err(ExtractError::NoText));
    }

    #[test]
    fn bozuk_zip_ve_olmayan_dosya() {
        let original = include_bytes!("../../tests/fixtures/dilekce.udf");
        let half = Cursor::new(&original[..original.len() / 2]);
        assert_eq!(
            read_content_xml(half, MAX_XML_BYTES),
            Err(ExtractError::Corrupt)
        );
        assert_eq!(
            UdfExtractor.extract(&fixture("yok.udf")),
            Err(ExtractError::Io)
        );
    }

    #[test]
    fn eksik_content_xml_ve_sinir() {
        assert_eq!(
            read_content_xml(zip_with("baska.xml", b"<a/>"), MAX_XML_BYTES),
            Err(ExtractError::Corrupt)
        );
        let file = zip_with("content.xml", &[b'a'; 1000]);
        assert_eq!(
            read_content_xml(file.clone(), 999),
            Err(ExtractError::Corrupt)
        );
        assert_eq!(read_content_xml(file, 1000).unwrap().len(), 1000);
    }

    #[test]
    fn bozuk_xml() {
        for xml in [
            "",
            "düz metin",
            "<template><content>",
            "<template></content></template>",
            "<baska><content>a</content></baska>",
            "<template><elements/></template>",
            "<template><content>&bilinmeyen;</content></template>",
        ] {
            assert_eq!(parse_content(xml), Err(ExtractError::Corrupt), "{xml}");
        }
    }

    /// Belgeyi her baytında keser ve bozar; önemli olan panik olmamasıdır.
    #[test]
    fn bozulan_baytlar_panik_yapmaz() {
        let original = include_bytes!("../../tests/fixtures/dilekce.udf");
        let read = |bytes: &[u8]| {
            read_content_xml(Cursor::new(bytes), MAX_XML_BYTES).and_then(|xml| parse_content(&xml))
        };
        for i in 0..original.len() {
            assert!(read(&original[..i]).is_err());

            let mut broken = original.to_vec();
            broken[i] ^= 0xFF;
            let _ = read(&broken);
        }

        // Zip'in içindeki XML de aynı sınavdan geçer.
        let xml = read_content_xml(Cursor::new(original), MAX_XML_BYTES).unwrap();
        for (i, _) in xml.char_indices() {
            let _ = parse_content(&xml[..i]);
            let _ = parse_content(&format!("{}9{}", &xml[..i], &xml[i..]));
        }
    }
}
