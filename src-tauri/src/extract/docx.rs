//! Word (.docx) okuyucusu. Bir .docx, içinde XML dosyaları olan bir zip'tir;
//! belgenin gövdesi `word/document.xml` içindedir.

use std::fs::File;
use std::io::{BufReader, Read, Seek};
use std::path::Path;

use super::office::{MAX_XML_BYTES, Package, paragraphs};
use super::{ExtractError, Extractor, Page, Place};

const VERSION: u32 = 1;

pub struct DocxExtractor;

impl Extractor for DocxExtractor {
    fn version(&self) -> u32 {
        VERSION
    }

    fn extract(&self, path: &Path) -> Result<Vec<Page>, ExtractError> {
        let file = BufReader::new(File::open(path)?);
        let pages = parse_paragraphs(&read_document_xml(file)?)?;
        if pages.is_empty() {
            return Err(ExtractError::NoText);
        }
        Ok(pages)
    }
}

fn read_document_xml(file: impl Read + Seek) -> Result<String, ExtractError> {
    Package::open(file, MAX_XML_BYTES)?
        .read("word/document.xml")?
        .ok_or(ExtractError::Corrupt)
}

fn parse_paragraphs(xml: &str) -> Result<Vec<Page>, ExtractError> {
    let pages = paragraphs(xml, "document")?
        .into_iter()
        .zip(1..)
        .map(|(text, number)| Page {
            place: Place::Paragraph { number },
            text,
        })
        .collect();
    Ok(pages)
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
        DocxExtractor.extract(&path)
    }

    /// Numaraların 1'den başlayıp atlamadan gittiğini de doğrular.
    fn assert_paragraphs(pages: &[Page], expected: &[&str]) {
        let expected: Vec<Page> = expected
            .iter()
            .zip(1..)
            .map(|(text, number)| Page {
                place: Place::Paragraph { number },
                text: text.to_string(),
            })
            .collect();
        assert_eq!(pages, expected);
    }

    fn document(body: &str) -> String {
        format!(r#"<w:document xmlns:w="w"><w:body>{body}</w:body></w:document>"#)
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
            read_document_xml(Cursor::new(bytes)).and_then(|xml| parse_paragraphs(&xml))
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
        let file = zip_of(&[("baska.xml", b"<a/>")]);
        assert_eq!(read_document_xml(file), Err(ExtractError::Corrupt));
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
