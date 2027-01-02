//! Office belgelerinin (.docx, .pptx, .xlsx) ortak yanı: hepsi içinde XML dosyaları olan bir
//! zip'tir. Zip'ten dosya okuma, sınırlar, parola denetimi ve paragraf çıkarma buradadır.

use std::io::{self, BufRead, BufReader, Read, Seek};

use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::attributes::Attribute;
use quick_xml::events::{BytesRef, BytesStart, Event};
use quick_xml::{Reader, XmlVersion};
use zip::ZipArchive;
use zip::result::ZipError;

use super::ExtractError;

/// Belleğe alınan belgelerde (.docx, .pptx), açılan bütün XML'lerin toplam sınırı. Küçük bir zip, açılınca belleği
/// dolduracak kadar büyüyebilir (zip bombası). Gerçek belgeler bunun çok altındadır.
pub const MAX_XML_BYTES: u64 = 100 * 1024 * 1024;

/// Eski Office kapsayıcısının (OLE) ilk baytları. Parolalı belge zip değil, budur.
const OLE_MAGIC: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

/// Açılmış Office belgesi. `R`: diskteki dosya veya testlerde bellekteki baytlar.
#[derive(Debug)]
pub struct Package<R> {
    archive: ZipArchive<R>,
    bytes_left: u64,
}

/// Belgenin bir parçasından öbürüne bağ; örneğin slayttan notlarına.
#[derive(Debug, PartialEq)]
pub struct Relation {
    pub id: String,
    /// Uzun bir adres; yalnızca sonu anlamlıdır: `…/relationships/notesSlide`
    pub kind: String,
    /// Hedefin zip içindeki tam yolu.
    pub target: String,
}

impl Relation {
    /// Bağın türü bu mu? Adresin başı, dosyanın hangi standartla kaydedildiğine göre
    /// değişir; yalnızca son parçasına bakılır.
    pub fn is(&self, kind: &str) -> bool {
        self.kind.rsplit('/').next() == Some(kind)
    }
}

impl<R: Read + Seek> Package<R> {
    pub fn open(mut file: R, max_bytes: u64) -> Result<Package<R>, ExtractError> {
        if is_ole(&mut file)? {
            return Err(ole_error(file)?);
        }
        Ok(Package {
            archive: ZipArchive::new(file).map_err(zip_error)?,
            bytes_left: max_bytes,
        })
    }

    /// Zip içindeki dosyanın metni; öyle bir dosya yoksa `None`.
    pub fn read(&mut self, name: &str) -> Result<Option<String>, ExtractError> {
        let entry = match self.archive.by_name(name) {
            Ok(entry) => entry,
            Err(ZipError::FileNotFound) => return Ok(None),
            Err(error) => return Err(zip_error(error)),
        };
        // Zip'in bildirdiği boyuta güvenilmez. Sınırın bir bayt fazlasına kadar okunur;
        // o bayt da geldiyse içerik sınırdan büyüktür.
        let mut xml = Vec::new();
        entry.take(self.bytes_left + 1).read_to_end(&mut xml)?;
        // checked_sub: sonuç eksiye düşecekse `None` verir.
        self.bytes_left = self
            .bytes_left
            .checked_sub(xml.len() as u64)
            .ok_or(ExtractError::Corrupt)?;
        String::from_utf8(xml)
            .map(Some)
            .map_err(|_| ExtractError::Corrupt)
    }

    /// Zip içindeki dosyayı açar ama belleğe almaz; okundukça açılır. Belgenin sınırı
    /// dolunca dosya bitmiş gibi davranır, `is_used_up` bunu söyler.
    pub fn stream(&mut self, name: &str) -> Result<Option<impl BufRead>, ExtractError> {
        match self.archive.by_name(name) {
            Ok(file) => Ok(Some(BufReader::new(Limited {
                file,
                bytes_left: &mut self.bytes_left,
            }))),
            Err(ZipError::FileNotFound) => Ok(None),
            Err(error) => Err(zip_error(error)),
        }
    }

    pub fn is_used_up(&self) -> bool {
        self.bytes_left == 0
    }

    /// Parçanın bağları. `ppt/slides/slide1.xml` dosyasınınkiler
    /// `ppt/slides/_rels/slide1.xml.rels` içindedir; o dosya yoksa bağ da yoktur.
    pub fn relations(&mut self, part: &str) -> Result<Vec<Relation>, ExtractError> {
        let (folder, file) = part.rsplit_once('/').unwrap_or(("", part));
        let Some(xml) = self.read(&format!("{folder}/_rels/{file}.rels"))? else {
            return Ok(Vec::new());
        };
        let mut relations = Vec::new();
        walk(xml.as_bytes(), "Relationships", |item| {
            let Xml::Start("Relationship", tag) = item else {
                return Ok(());
            };
            // External: internet adresi gibi, belgenin dışını gösteren bağ.
            if attribute(tag, "TargetMode")?.as_deref() == Some("External") {
                return Ok(());
            }
            let required = |name| attribute(tag, name)?.ok_or(ExtractError::Corrupt);
            relations.push(Relation {
                id: required("Id")?,
                kind: required("Type")?,
                target: resolve(folder, &required("Target")?),
            });
            Ok(())
        })?;
        Ok(relations)
    }
}

/// Okunan her baytı belgenin ortak sınırından düşer.
struct Limited<'a, T> {
    file: T,
    bytes_left: &'a mut u64,
}

impl<T: Read> Read for Limited<'_, T> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count = self.file.by_ref().take(*self.bytes_left).read(buffer)?;
        *self.bytes_left -= count as u64;
        Ok(count)
    }
}

/// Bağdaki yolu tam yola çevirir: `ppt/slides` + `../notesSlides/a.xml` →
/// `ppt/notesSlides/a.xml`. Başında `/` olan yol zaten tamdır.
fn resolve(folder: &str, target: &str) -> String {
    let mut path: Vec<&str> = match target.starts_with('/') {
        true => Vec::new(),
        false => folder.split('/').collect(),
    };
    for piece in target.split('/') {
        match piece {
            "" | "." => {}
            ".." => {
                path.pop();
            }
            name => path.push(name),
        }
    }
    path.join("/")
}

fn is_ole(file: &mut (impl Read + Seek)) -> Result<bool, ExtractError> {
    let mut start = Vec::new();
    file.by_ref()
        .take(OLE_MAGIC.len() as u64)
        .read_to_end(&mut start)?;
    file.rewind()?;
    Ok(start == OLE_MAGIC)
}

/// Parolalı belge ile uzantısı değiştirilmiş eski .doc veya .ppt dosyasını ayırır:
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

fn zip_error(error: ZipError) -> ExtractError {
    match error {
        ZipError::Io(error) => error.into(),
        ZipError::UnsupportedArchive(ZipError::PASSWORD_REQUIRED) => ExtractError::Encrypted,
        _ => ExtractError::Corrupt,
    }
}

/// `walk`ın sırayla verdiği parçalar. Adlarda ad alanı öneki yoktur: `x:row` yerine `row`.
pub enum Xml<'a> {
    Start(&'a str, &'a BytesStart<'a>),
    End(&'a str),
    /// Kaçışları çözülmüş metin; bir metin birkaç parça hâlinde gelebilir.
    Text(&'a str),
}

/// XML'i akış hâlinde okur, her parça için `action`ı çağırır. Belleğe yalnızca o anki parça
/// alınır. Ana etiket `root` değilse veya XML yarıda bitiyorsa `Corrupt` döner.
pub fn walk(
    file: impl BufRead,
    root: &str,
    mut action: impl FnMut(Xml) -> Result<(), ExtractError>,
) -> Result<(), ExtractError> {
    let mut reader = Reader::from_reader(file);
    reader.config_mut().expand_empty_elements = true;
    let mut buffer = Vec::new();
    let mut depth = 0;
    let mut found_root = false;
    loop {
        buffer.clear();
        match reader.read_event_into(&mut buffer).map_err(xml_error)? {
            Event::Start(tag) => {
                let name = tag.local_name().into_inner();
                if depth == 0 && name != root {
                    return Err(ExtractError::Corrupt);
                }
                found_root = true;
                depth += 1;
                action(Xml::Start(name, &tag))?;
            }
            Event::End(tag) => {
                depth -= 1;
                action(Xml::End(tag.local_name().into_inner()))?;
            }
            Event::Text(text) => action(Xml::Text(&text.xml10_content()))?,
            Event::CData(text) => action(Xml::Text(&text.xml10_content()))?,
            Event::GeneralRef(reference) => action(Xml::Text(&reference_text(&reference)?))?,
            Event::Eof if depth == 0 && found_root => return Ok(()),
            Event::Eof => return Err(ExtractError::Corrupt),
            _ => {}
        }
    }
}

/// Akışta disk hatası da XML okurken ortaya çıkar; bozuk dosyadan ayrılır.
fn xml_error(error: quick_xml::Error) -> ExtractError {
    match error {
        quick_xml::Error::Io(error) => error.kind().into(),
        _ => ExtractError::Corrupt,
    }
}

/// `&amp;` ve `&#39;` gibi bir kaçışın karşılığı.
fn reference_text(reference: &BytesRef) -> Result<String, ExtractError> {
    let number = reference
        .resolve_char_ref()
        .map_err(|_| ExtractError::Corrupt)?;
    match number {
        Some(character) => Ok(character.to_string()),
        None => resolve_predefined_entity(&reference.xml10_content())
            .map(str::to_string)
            .ok_or(ExtractError::Corrupt),
    }
}

pub fn attribute(tag: &BytesStart, name: &str) -> Result<Option<String>, ExtractError> {
    let found = tag
        .try_get_attribute(name)
        .map_err(|_| ExtractError::Corrupt)?;
    found
        .map(|attribute| attribute_text(&attribute))
        .transpose()
}

fn attribute_text(attribute: &Attribute) -> Result<String, ExtractError> {
    let value = attribute
        .normalized_value(XmlVersion::Implicit1_0)
        .map_err(|_| ExtractError::Corrupt)?;
    Ok(value.into_owned())
}

/// Slaydın veya çalışma sayfasının bağ kimliği: `<p:sldId id="256" r:id="rId2"/>` → `rId2`.
/// Önekli `id` aranır; öneksiz olan başka bir numaradır.
pub fn relation_id(tag: &BytesStart) -> Result<Option<String>, ExtractError> {
    for attribute in tag.attributes() {
        let attribute = attribute.map_err(|_| ExtractError::Corrupt)?;
        if attribute.key.prefix().is_some() && attribute.key.local_name().into_inner() == "id" {
            return attribute_text(&attribute).map(Some);
        }
    }
    Ok(None)
}

/// XML'i baştan sona bir kez okur ve dolu paragrafları belge sırasıyla döner. `root`
/// beklenen ana etikettir; yoksa dosya bozuktur.
///
/// Word ve PowerPoint paragrafı aynı biçimde yazar: `<w:p><w:r><w:t>` ve `<a:p><a:r><a:t>`.
/// Etiketler ad alanı öneki olmadan karşılaştırıldığı için ikisi de okunur. Tablonun,
/// grubun veya metin kutusunun içinde olması fark etmez.
pub fn paragraphs(xml: &str, root: &str) -> Result<Vec<String>, ExtractError> {
    let mut reader = Reader::from_str(xml);
    // `<w:tab/>` gibi boş etiketler de Start + End olarak gelsin; tek yerde işlensin.
    reader.config_mut().expand_empty_elements = true;

    let mut paragraphs: Vec<String> = Vec::new();
    // Açık paragrafların `paragraphs` içindeki sıraları. Metin kutusu yüzünden
    // paragraf içinde paragraf olabilir; metin en içtekine (sonuncuya) eklenir.
    let mut open: Vec<usize> = Vec::new();
    let mut in_text = false; // <w:t> içinde miyiz?
    let mut depth = 0; // kapanmamış etiket sayısı
    let mut found_root = false;

    loop {
        // Etiketin veya metnin paragrafa ekleyeceği parça.
        let mut piece = String::new();

        match reader.read_event().map_err(|_| ExtractError::Corrupt)? {
            Event::Start(tag) => {
                let name = tag.local_name().into_inner();
                let skipped = match name {
                    // pPr içindeki <w:tab> bir ayardır, sekme değildir; moveFrom taşınmış
                    // metnin eski yeri, Fallback metin kutusunun kopyasıdır.
                    "pPr" | "moveFrom" | "Fallback" => true,
                    // Slayt numarası alanı. Yazılsaydı her slayt ve not "3" diye bir
                    // paragraf taşırdı.
                    "fld" => attribute(&tag, "type")?.as_deref() == Some("slidenum"),
                    _ => false,
                };
                if skipped {
                    reader
                        .read_to_end(tag.name())
                        .map_err(|_| ExtractError::Corrupt)?;
                    continue;
                }
                depth += 1;
                found_root |= name == root;
                match name {
                    "p" => {
                        open.push(paragraphs.len());
                        paragraphs.push(String::new());
                    }
                    // SmartArt'ta paragrafları saran etiketin adı da "t"dir; o metin değildir.
                    "t" => in_text = !open.is_empty(),
                    "tab" | "br" | "cr" => piece.push(' '),
                    "noBreakHyphen" => piece.push('-'),
                    _ => {}
                }
            }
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
                piece.push_str(&reference_text(&reference)?);
            }
            Event::Eof => break,
            _ => {}
        }

        if let Some(&index) = open.last() {
            paragraphs[index].push_str(&piece);
        }
    }

    // quick-xml yarıda biten dosyada hata vermez; kapanmamış etiketi biz denetleriz.
    if depth != 0 || !found_root {
        return Err(ExtractError::Corrupt);
    }
    paragraphs.retain(|text| !text.trim().is_empty());
    Ok(paragraphs)
}

/// Adı ve içeriği verilen dosyalardan bellekte zip yapar.
#[cfg(test)]
pub fn zip_of(files: &[(&str, &[u8])]) -> std::io::Cursor<Vec<u8>> {
    use std::io::{Cursor, Write};
    use zip::write::SimpleFileOptions;

    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, content) in files {
        writer
            .start_file(*name, SimpleFileOptions::default())
            .unwrap();
        writer.write_all(content).unwrap();
    }
    writer.finish().unwrap()
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    #[test]
    fn sinir_butun_dosyalarin_toplamidir() {
        let file = zip_of(&[("a", &[b'a'; 600]), ("b", &[b'b'; 400])]);
        let mut package = Package::open(file.clone(), 1000).unwrap();
        assert_eq!(package.read("a").unwrap().unwrap().len(), 600);
        assert_eq!(package.read("b").unwrap().unwrap().len(), 400);

        let mut package = Package::open(file, 999).unwrap();
        assert!(package.read("a").is_ok());
        assert_eq!(package.read("b"), Err(ExtractError::Corrupt));
    }

    #[test]
    fn olmayan_ve_utf8_olmayan_dosya() {
        let mut package = Package::open(zip_of(&[("a", &[0xFF, 0xFE])]), 10).unwrap();
        assert_eq!(package.read("yok"), Ok(None));
        assert_eq!(package.read("a"), Err(ExtractError::Corrupt));
    }

    #[test]
    fn parolali_belge_ve_eski_office() {
        let open = |bytes: &[u8]| Package::open(Cursor::new(bytes.to_vec()), 10).unwrap_err();
        let mut file = OLE_MAGIC.to_vec();
        assert_eq!(open(&file), ExtractError::Corrupt);
        file.extend("EncryptedPackage".encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(open(&file), ExtractError::Encrypted);
    }

    #[test]
    fn baglar_tam_yola_cevrilir() {
        let xml = br#"<Relationships>
            <Relationship Id="r1" Type="x/notesSlide" Target="../notesSlides/n.xml"/>
            <Relationship Id="r2" Type="x/slide" Target="/ppt/slides/s.xml"/>
            <Relationship Id="r3" Type="x/hyperlink" Target="https://ornek.test" TargetMode="External"/>
        </Relationships>"#;
        let mut package =
            Package::open(zip_of(&[("ppt/slides/_rels/a.xml.rels", xml)]), 1000).unwrap();
        let found: Vec<_> = package
            .relations("ppt/slides/a.xml")
            .unwrap()
            .into_iter()
            .map(|r| (r.id, r.target))
            .collect();
        let expected = [("r1", "ppt/notesSlides/n.xml"), ("r2", "ppt/slides/s.xml")]
            .map(|(id, target)| (id.to_string(), target.to_string()));
        assert_eq!(found, expected);
        assert_eq!(package.relations("ppt/slides/b.xml"), Ok(vec![]));

        // Kökün üstüne çıkan yol paniğe yol açmaz.
        assert_eq!(resolve("ppt", "../../../a.xml"), "a.xml");
    }

    #[test]
    fn eksik_bilgili_bag_bozuktur() {
        for xml in [
            r#"<Relationships><Relationship Id="r1"/></Relationships>"#,
            "<Relationships>",
            "",
        ] {
            let file = zip_of(&[("ppt/_rels/a.xml.rels", xml.as_bytes())]);
            let mut package = Package::open(file, 1000).unwrap();
            assert_eq!(package.relations("ppt/a.xml"), Err(ExtractError::Corrupt));
        }
    }
}
