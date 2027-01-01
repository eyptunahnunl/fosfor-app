//! Word (.docx) okuyucusu. Bir .docx, içinde XML dosyaları olan bir zip'tir;
//! belgenin gövdesi `word/document.xml` içindedir.

use std::fs::File;
use std::io::{BufReader, Read, Seek};
use std::path::Path;

use quick_xml::Reader;
use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::Event;
use zip::ZipArchive;
use zip::result::ZipError;

use super::{ExtractError, Extractor, Page, PageKind};

const VERSION: u32 = 1;

/// Açılmış `document.xml` için üst sınır. Küçük bir zip, açılınca belleği
/// dolduracak kadar büyüyebilir (zip bombası). Gerçek belgeler bunun çok altındadır.
const MAX_XML_BYTES: u64 = 100 * 1024 * 1024;

/// Eski Office kapsayıcısının (OLE) ilk baytları. Parolalı .docx zip değil, budur.
const OLE_MAGIC: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

pub struct DocxExtractor;

impl Extractor for DocxExtractor {
    fn version(&self) -> u32 {
        VERSION
    }

    fn extract(&self, path: &Path) -> Result<Vec<Page>, ExtractError> {
        let mut file = BufReader::new(File::open(path)?);
        if is_ole(&mut file)? {
            return Err(ole_error(file)?);
        }
        let xml = read_document_xml(file, MAX_XML_BYTES)?;
        let pages = parse_paragraphs(&xml)?;
        if pages.is_empty() {
            return Err(ExtractError::NoText);
        }
        Ok(pages)
    }
}

fn is_ole(file: &mut (impl Read + Seek)) -> Result<bool, ExtractError> {
    let mut start = Vec::new();
    file.by_ref()
        .take(OLE_MAGIC.len() as u64)
        .read_to_end(&mut start)?;
    file.rewind()?;
    Ok(start == OLE_MAGIC)
}

/// Parolalı .docx ile uzantısı değiştirilmiş eski .doc dosyasını ayırır:
/// yalnızca parolalı olanda "EncryptedPackage" adlı (UTF-16) bir bölüm vardır.
fn ole_error(file: impl Read) -> Result<ExtractError, ExtractError> {
    let name: Vec<u8> = "EncryptedPackage"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    let mut content = Vec::new();
    file.take(MAX_XML_BYTES).read_to_end(&mut content)?;
    if content.windows(name.len()).any(|part| part == name) {
        Ok(ExtractError::Encrypted)
    } else {
        Ok(ExtractError::Corrupt)
    }
}

fn read_document_xml(file: impl Read + Seek, max_bytes: u64) -> Result<String, ExtractError> {
    let mut archive = ZipArchive::new(file).map_err(zip_error)?;
    let entry = archive.by_name("word/document.xml").map_err(zip_error)?;

    // Zip'in bildirdiği boyuta güvenilmez. Sınırın bir bayt fazlasına kadar okunur;
    // o bayt da geldiyse içerik sınırdan büyüktür.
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

/// XML'i baştan sona bir kez okur ve dolu paragrafları belge sırasıyla döner.
///
/// Etiketler ad alanı öneki olmadan karşılaştırılır: `w:p` yerine `p`.
fn parse_paragraphs(xml: &str) -> Result<Vec<Page>, ExtractError> {
    let mut reader = Reader::from_str(xml);
    // `<w:tab/>` gibi boş etiketler de Start + End olarak gelsin; tek yerde işlensin.
    reader.config_mut().expand_empty_elements = true;

    let mut paragraphs: Vec<String> = Vec::new();
    // Açık paragrafların `paragraphs` içindeki sıraları. Metin kutusu yüzünden
    // paragraf içinde paragraf olabilir; metin en içtekine (sonuncuya) eklenir.
    let mut open: Vec<usize> = Vec::new();
    let mut in_text = false; // <w:t> içinde miyiz?
    let mut depth = 0; // kapanmamış etiket sayısı
    let mut found_document = false;

    loop {
        // Etiketin veya metnin paragrafa ekleyeceği parça.
        let mut piece = String::new();

        match reader.read_event().map_err(|_| ExtractError::Corrupt)? {
            Event::Start(tag) => match tag.local_name().into_inner() {
                // Atlanan bölümler: pPr içindeki <w:tab> bir ayardır, sekme değildir;
                // moveFrom taşınmış metnin eski yeri, Fallback metin kutusunun kopyasıdır.
                "pPr" | "moveFrom" | "Fallback" => {
                    reader
                        .read_to_end(tag.name())
                        .map_err(|_| ExtractError::Corrupt)?;
                }
                name => {
                    depth += 1;
                    match name {
                        "document" => found_document = true,
                        "p" => {
                            open.push(paragraphs.len());
                            paragraphs.push(String::new());
                        }
                        "t" => in_text = true,
                        "tab" | "br" | "cr" => piece.push(' '),
                        "noBreakHyphen" => piece.push('-'),
                        _ => {}
                    }
                }
            },
            Event::End(tag) => {
                depth -= 1;
                match tag.local_name().into_inner() {
                    "p" => {
                        open.pop();
                    }
                    "t" => in_text = false,
                    _ => {}
                }
            }
            Event::Text(text) if in_text => piece.push_str(&text.xml10_content()),
            Event::CData(text) if in_text => piece.push_str(&text.xml10_content()),
            // `&amp;` ve `&#39;` gibi kaçışlar ayrı olay olarak gelir.
            Event::GeneralRef(reference) if in_text => {
                let number = reference
                    .resolve_char_ref()
                    .map_err(|_| ExtractError::Corrupt)?;
                match number {
                    Some(character) => piece.push(character),
                    None => piece.push_str(
                        resolve_predefined_entity(&reference.xml10_content())
                            .ok_or(ExtractError::Corrupt)?,
                    ),
                }
            }
            Event::Eof => break,
            _ => {}
        }

        if let Some(&index) = open.last() {
            paragraphs[index].push_str(&piece);
        }
    }

    // quick-xml yarıda biten dosyada hata vermez; kapanmamış etiketi biz denetleriz.
    if depth != 0 || !found_document {
        return Err(ExtractError::Corrupt);
    }

    let pages = paragraphs
        .into_iter()
        .filter(|text| !text.trim().is_empty())
        .zip(1..)
        .map(|(text, number)| Page {
            number,
            kind: PageKind::Paragraph,
            text,
        })
        .collect();
    Ok(pages)
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Write};
    use std::path::PathBuf;

    use zip::ZipWriter;
    use zip::write::SimpleFileOptions;

    use super::*;

    fn extract_fixture(name: &str) -> Result<Vec<Page>, ExtractError> {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name);
        DocxExtractor.extract(&path)
    }

    /// Numaraların 1'den başlayıp atlamadan gittiğini de doğrular.
    fn assert_paragraphs(pages: &[Page], expected: &[&str]) {
        let expected: Vec<Page> = expected
            .iter()
            .zip(1..)
            .map(|(text, number)| Page {
                number,
                kind: PageKind::Paragraph,
                text: text.to_string(),
            })
            .collect();
        assert_eq!(pages, expected);
    }

    fn document(body: &str) -> String {
        format!(r#"<w:document xmlns:w="w"><w:body>{body}</w:body></w:document>"#)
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
    fn sozlesme_metni() {
        assert_paragraphs(
            &extract_fixture("sozlesme.docx").unwrap(),
            &[
                "ÖRNEK KİRA SÖZLEŞMESİ",
                "Kira Sözleşmesi uyarınca kiraya verenin alacağı her ayın başında ödenir.",
                "Iğdır'daki ılık bahçe için güvence bedeli & şartlar ayrıca düzenlenmiştir.",
            ],
        );
    }

    #[test]
    fn tablo_metni() {
        assert_paragraphs(
            &extract_fixture("tablo.docx").unwrap(),
            &[
                "Ödeme planı aşağıdaki tablodadır.",
                "Açıklama",
                "Tutar",
                "Birinci taksit",
                "1.500 TL",
                "İkinci taksit",
                "2.750 TL",
                "Gecikme hâlinde borçluya ihtar gönderilir.",
                "Taraflar bu planı kabul etmiştir.",
            ],
        );
    }

    #[test]
    fn bozuk_zip() {
        assert_eq!(extract_fixture("bozuk.docx"), Err(ExtractError::Corrupt));
    }

    /// Belgeyi her baytında keser ve bozar. Sonuç hata da olabilir, metin de;
    /// önemli olan panik olmamasıdır.
    #[test]
    fn bozulan_baytlar_panik_yapmaz() {
        let original = include_bytes!("../../tests/fixtures/sozlesme.docx");
        let read = |bytes: &[u8]| {
            read_document_xml(Cursor::new(bytes), MAX_XML_BYTES)
                .and_then(|xml| parse_paragraphs(&xml))
        };
        for i in 0..original.len() {
            assert!(read(&original[..i]).is_err());

            let mut broken = original.to_vec();
            broken[i] ^= 0xFF;
            let _ = read(&broken);
        }
    }

    #[test]
    fn olmayan_dosya() {
        assert_eq!(extract_fixture("yok.docx"), Err(ExtractError::Io));
    }

    #[test]
    fn eksik_document_xml() {
        let file = zip_with("baska.xml", b"<a/>");
        assert_eq!(
            read_document_xml(file, MAX_XML_BYTES),
            Err(ExtractError::Corrupt)
        );
    }

    #[test]
    fn acilinca_siniri_asan_icerik() {
        let file = zip_with("word/document.xml", &[b'a'; 1000]);
        assert_eq!(
            read_document_xml(file.clone(), 999),
            Err(ExtractError::Corrupt)
        );
        assert_eq!(read_document_xml(file, 1000).unwrap().len(), 1000);
    }

    #[test]
    fn utf8_olmayan_icerik() {
        let file = zip_with("word/document.xml", &[0xFF, 0xFE]);
        assert_eq!(read_document_xml(file, 10), Err(ExtractError::Corrupt));
    }

    #[test]
    fn bozuk_xml() {
        for xml in [
            "",
            "düz metin",
            "<w:document><w:body>",
            "<w:document><w:p></w:document>",
            "<w:document><w:p><w:t>a &bilinmeyen; b</w:t></w:p></w:document>",
            "<w:document><w:pPr>",
        ] {
            assert_eq!(parse_paragraphs(xml), Err(ExtractError::Corrupt), "{xml}");
        }
    }

    #[test]
    fn parolali_docx_ve_eski_doc() {
        let mut file = OLE_MAGIC.to_vec();
        assert!(is_ole(&mut Cursor::new(&file)).unwrap());
        assert_eq!(ole_error(file.as_slice()), Ok(ExtractError::Corrupt));

        file.extend("EncryptedPackage".encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(ole_error(file.as_slice()), Ok(ExtractError::Encrypted));
    }

    #[test]
    fn sekme_ve_satir_sonu_bosluk_olur() {
        let xml = document(
            "<w:p><w:pPr><w:tabs><w:tab w:pos=\"1\"/></w:tabs></w:pPr>\
             <w:r><w:t>bir</w:t><w:tab/><w:t>iki</w:t><w:br/><w:t>üç</w:t></w:r></w:p>",
        );
        assert_paragraphs(&parse_paragraphs(&xml).unwrap(), &["bir iki üç"]);
    }

    #[test]
    fn bos_paragraflar_atlanir_ve_sayilmaz() {
        let xml = document(
            "<w:p/><w:p><w:pPr/><w:r><w:t>bir</w:t></w:r></w:p>\
             <w:p><w:r><w:t> </w:t></w:r></w:p><w:p><w:r><w:t>iki</w:t></w:r></w:p>",
        );
        assert_paragraphs(&parse_paragraphs(&xml).unwrap(), &["bir", "iki"]);
    }

    #[test]
    fn metin_kutusu_ayri_paragraftir_ve_kopyasi_atlanir() {
        let xml = document(
            "<w:p><w:r><w:t>dış </w:t></w:r><mc:AlternateContent>\
             <mc:Choice><w:p><w:r><w:t>kutu</w:t></w:r></w:p></mc:Choice>\
             <mc:Fallback><w:p><w:r><w:t>kutu</w:t></w:r></w:p></mc:Fallback>\
             </mc:AlternateContent><w:r><w:t>metin</w:t></w:r></w:p>",
        );
        assert_paragraphs(&parse_paragraphs(&xml).unwrap(), &["dış metin", "kutu"]);
    }

    #[test]
    fn silinen_ve_tasinan_metin_alinmaz() {
        let xml = document(
            "<w:p><w:del><w:r><w:delText>silindi</w:delText></w:r></w:del>\
             <w:moveFrom><w:r><w:t>eski yer</w:t></w:r></w:moveFrom>\
             <w:r><w:t>kaldı</w:t></w:r></w:p>",
        );
        assert_paragraphs(&parse_paragraphs(&xml).unwrap(), &["kaldı"]);
    }
}
