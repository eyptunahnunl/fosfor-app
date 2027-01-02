//! PowerPoint (.pptx) okuyucusu. Zip içindeki dosyalar birbirine bağlarla (`_rels`) bağlanır:
//!
//! ```text
//! ppt/presentation.xml        slaytların sırası
//!   → ppt/slides/slide7.xml   slayt; şekiller, gruplar, tablolar
//!       → ppt/notesSlides/…   konuşmacı notu
//!       → ppt/diagrams/data…  SmartArt metni
//! ```
//!
//! Slayt numarası sunumdaki sıradır. Dosya adındaki numara oluşturulma sırasıdır ve
//! slaytlar yer değiştirince aynı kalır. Gizli slaytlar da okunur ve sayılır.
//!
//! Okunmayanlar: grafikler, yorumlar, resimlerin alternatif metni, gömülü belgeler ve
//! ana slayttaki (şablon) yazılar.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read, Seek};
use std::path::Path;

use super::office::{MAX_XML_BYTES, Package, for_each_tag, paragraphs};
use super::{ExtractError, Extractor, Page, Place};

const VERSION: u32 = 1;

const PRESENTATION: &str = "ppt/presentation.xml";

pub struct PptxExtractor;

impl Extractor for PptxExtractor {
    fn version(&self) -> u32 {
        VERSION
    }

    fn extract(&self, path: &Path) -> Result<Vec<Page>, ExtractError> {
        let file = BufReader::new(File::open(path)?);
        let pages = read_slides(Package::open(file, MAX_XML_BYTES)?)?;
        if pages.is_empty() {
            return Err(ExtractError::NoText);
        }
        Ok(pages)
    }
}

/// Her paragraf ayrı parçadır; slaydın metni, SmartArt'ı ve notu bu sırayla gelir.
fn read_slides(mut package: Package<impl Read + Seek>) -> Result<Vec<Page>, ExtractError> {
    let xml = package.read(PRESENTATION)?.ok_or(ExtractError::Corrupt)?;
    let slides: HashMap<String, String> = package
        .relations(PRESENTATION)?
        .into_iter()
        .map(|relation| (relation.id, relation.target))
        .collect();

    let mut pages = Vec::new();
    for (id, number) in slide_ids(&xml)?.iter().zip(1..) {
        let part = slides.get(id).ok_or(ExtractError::Corrupt)?;
        let slide = package.read(part)?.ok_or(ExtractError::Corrupt)?;
        add(&mut pages, &slide, "sld", Place::Slide { number })?;

        let mut notes = Vec::new();
        for relation in package.relations(part)? {
            // Adresin başı, dosyanın hangi standartla kaydedildiğine göre değişir.
            let (root, place, target) = match relation.kind.rsplit('/').next() {
                Some("diagramData") => ("dataModel", Place::Slide { number }, &mut pages),
                Some("notesSlide") => ("notes", Place::SlideNotes { number }, &mut notes),
                _ => continue,
            };
            // Bağı kalmış ama kendisi silinmiş ek, slaydı okunamaz yapmaz.
            if let Some(xml) = package.read(&relation.target)? {
                add(target, &xml, root, place)?;
            }
        }
        pages.append(&mut notes);
    }
    Ok(pages)
}

fn add(pages: &mut Vec<Page>, xml: &str, root: &str, place: Place) -> Result<(), ExtractError> {
    for text in paragraphs(xml, root)? {
        pages.push(Page {
            place: place.clone(),
            text,
        });
    }
    Ok(())
}

/// Slaytların bağ kimlikleri, sunumdaki sırayla: `<p:sldId id="256" r:id="rId2"/>`.
fn slide_ids(xml: &str) -> Result<Vec<String>, ExtractError> {
    let mut ids = Vec::new();
    for_each_tag(xml, |tag| {
        if tag.local_name().into_inner() != "sldId" {
            return Ok(());
        }
        // Aranan, önekli olan `id`dir. Yalnızca öneksiz `id` taşıyan `sldId`ler slaytların
        // bölümlere ayrıldığı ikinci listededir; onlar atlanır.
        for attribute in tag.attributes() {
            let attribute = attribute.map_err(|_| ExtractError::Corrupt)?;
            if attribute.key.prefix().is_some() && attribute.key.local_name().into_inner() == "id" {
                ids.push(attribute.value.to_string());
            }
        }
        Ok(())
    })?;
    Ok(ids)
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
        PptxExtractor.extract(&path)
    }

    fn slide(number: u32, text: &str) -> Page {
        Page {
            place: Place::Slide { number },
            text: text.to_string(),
        }
    }

    fn notes(number: u32, text: &str) -> Page {
        Page {
            place: Place::SlideNotes { number },
            text: text.to_string(),
        }
    }

    /// Tek slaytlı sunum; `files` var olan dosyaların yerine geçer veya yenisini ekler.
    fn read(files: &[(&str, &str)]) -> Result<Vec<Page>, ExtractError> {
        let mut all = vec![
            (
                PRESENTATION,
                r#"<p:presentation><p:sldIdLst><p:sldId id="256" r:id="r1"/></p:sldIdLst></p:presentation>"#,
            ),
            (
                "ppt/_rels/presentation.xml.rels",
                r#"<Relationships><Relationship Id="r1" Type="x/slide" Target="slides/a.xml"/></Relationships>"#,
            ),
            (
                "ppt/slides/a.xml",
                "<p:sld><a:p><a:r><a:t>metin</a:t></a:r></a:p></p:sld>",
            ),
        ];
        all.retain(|(name, _)| files.iter().all(|(new, _)| new != name));
        all.extend(files);
        // İçeriği boş verilen dosya hiç yazılmaz.
        all.retain(|(_, content)| !content.is_empty());
        let all: Vec<(&str, &[u8])> = all.iter().map(|(n, c)| (*n, c.as_bytes())).collect();
        read_slides(Package::open(zip_of(&all), MAX_XML_BYTES)?)
    }

    /// Slaytların dosya adları sunumdaki sıradan farklıdır, sonuncusu gizlidir.
    #[test]
    fn sunum_metni() {
        assert_eq!(
            extract_fixture("sunum.pptx").unwrap(),
            [
                slide(1, "ÖRNEK DAVA SUNUMU"),
                slide(1, "Kira Sözleşmesi uyarınca alacak doğmuştur."),
                notes(1, "Duruşmada önce bilirkişi raporunu göster."),
                slide(2, "Kalem"),
                slide(2, "Tutar"),
                slide(2, "Kira & aidat"),
                slide(2, "1.500 TL"),
                slide(2, "Gruplanmış kutuda tahliye tarihi"),
                slide(2, "Arabuluculuk"),
                slide(2, "İstinaf"),
                slide(3, "Gizli slaytta uzlaşma teklifi"),
            ]
        );
    }

    #[test]
    fn bozuk_zip_ve_olmayan_dosya() {
        assert_eq!(extract_fixture("bozuk.pptx"), Err(ExtractError::Corrupt));
        assert_eq!(extract_fixture("yok.pptx"), Err(ExtractError::Io));
    }

    /// Sonuç hata da olabilir, metin de; önemli olan panik olmamasıdır.
    #[test]
    fn bozulan_baytlar_panik_yapmaz() {
        let original = include_bytes!("../../tests/fixtures/sunum.pptx");
        let read =
            |bytes: &[u8]| Package::open(Cursor::new(bytes), 1_000_000).and_then(read_slides);
        for i in 0..original.len() {
            assert!(read(&original[..i]).is_err());

            let mut broken = original.to_vec();
            broken[i] ^= 0xFF;
            let _ = read(&broken);
        }
    }

    #[test]
    fn eksik_veya_bozuk_ana_parca() {
        assert_eq!(read(&[]), Ok(vec![slide(1, "metin")]));
        for (name, content) in [
            (PRESENTATION, ""),
            (PRESENTATION, "<p:presentation>"),
            ("ppt/_rels/presentation.xml.rels", ""),
            ("ppt/slides/a.xml", ""),
            ("ppt/slides/a.xml", "<p:sld><a:p>"),
            ("ppt/slides/a.xml", "<baska/>"),
        ] {
            let result = read(&[(name, content)]);
            assert_eq!(result, Err(ExtractError::Corrupt), "{name}: {content}");
        }
    }

    #[test]
    fn silinmis_not_slaydi_okunamaz_yapmaz() {
        let relations = r#"<Relationships>
            <Relationship Id="r1" Type="x/notesSlide" Target="../notesSlides/yok.xml"/>
        </Relationships>"#;
        assert_eq!(
            read(&[("ppt/slides/_rels/a.xml.rels", relations)]),
            Ok(vec![slide(1, "metin")])
        );
    }

    #[test]
    fn bolum_listesi_slaytlari_yinelemez() {
        let xml = r#"<p:presentation><p:sldIdLst><p:sldId id="256" r:id="r1"/></p:sldIdLst>
            <p14:sectionLst><p14:section><p14:sldIdLst><p14:sldId id="256"/></p14:sldIdLst>
            </p14:section></p14:sectionLst></p:presentation>"#;
        assert_eq!(slide_ids(xml).unwrap(), ["r1"]);
    }

    #[test]
    fn slayt_numarasi_alani_atlanir_tarih_kalir() {
        let xml = r#"<p:sld><a:p><a:fld type="slidenum"><a:t>7</a:t></a:fld></a:p>
            <a:p><a:r><a:t>bir</a:t></a:r><a:br/><a:fld type="datetime1"><a:t>2 Ocak</a:t></a:fld></a:p></p:sld>"#;
        assert_eq!(
            read(&[("ppt/slides/a.xml", xml)]),
            Ok(vec![slide(1, "bir 2 Ocak")])
        );
    }
}
