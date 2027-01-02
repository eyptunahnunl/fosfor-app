#!/usr/bin/env python3
"""Bu klasördeki uydurma test belgelerini üretir.

Kullanım: python3 src-tauri/tests/fixtures/uret.py
Yalnızca Python 3 standart kütüphanesi gerekir. İçerik değişirse README.md
içindeki beklenen metinler de güncellenmelidir.
"""

import hashlib
import io
import zipfile
import zlib
from pathlib import Path
from xml.sax.saxutils import escape

KLASOR = Path(__file__).resolve().parent
PAROLA = b"fosfor-test"


def zip_yap(dosyalar):
    """Adı ve metni verilen dosyalardan zip üretir. Tarih sabittir ki çıktı değişmesin."""
    tampon = io.BytesIO()
    with zipfile.ZipFile(tampon, "w") as arsiv:
        for ad, metin in dosyalar:
            bilgi = zipfile.ZipInfo(ad, (2026, 1, 1, 0, 0, 0))
            bilgi.compress_type = zipfile.ZIP_DEFLATED
            bilgi.create_system = 0
            arsiv.writestr(bilgi, metin.encode("utf-8"))
    return tampon.getvalue()


# --- .docx ---

XML = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n'
OOXML = "http://schemas.openxmlformats.org"


def paragraf(*parcalar):
    """Her parça ayrı bir <w:r> olur; Word de bir kelimeyi böyle bölebilir."""
    metinler = "".join(
        f'<w:r><w:t xml:space="preserve">{escape(p)}</w:t></w:r>' for p in parcalar
    )
    return f"<w:p>{metinler}</w:p>"


def tablo(satirlar):
    sutunlar = '<w:gridCol w:w="4500"/>' * len(satirlar[0])
    govde = "".join(
        "<w:tr>"
        + "".join(
            f'<w:tc><w:tcPr><w:tcW w:w="4500" w:type="dxa"/></w:tcPr>{paragraf(h)}</w:tc>'
            for h in satir
        )
        + "</w:tr>"
        for satir in satirlar
    )
    return (
        '<w:tbl><w:tblPr><w:tblW w:w="0" w:type="auto"/></w:tblPr>'
        f"<w:tblGrid>{sutunlar}</w:tblGrid>{govde}</w:tbl>"
    )


def docx(*bloklar):
    return zip_yap(
        [
            (
                "[Content_Types].xml",
                f'{XML}<Types xmlns="{OOXML}/package/2006/content-types">'
                '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
                '<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>'
                "</Types>",
            ),
            (
                "_rels/.rels",
                f'{XML}<Relationships xmlns="{OOXML}/package/2006/relationships">'
                f'<Relationship Id="rId1" Type="{OOXML}/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>'
                "</Relationships>",
            ),
            (
                "word/document.xml",
                f'{XML}<w:document xmlns:w="{OOXML}/wordprocessingml/2006/main">'
                f"<w:body>{''.join(bloklar)}<w:sectPr/></w:body></w:document>",
            ),
        ]
    )


# --- .pptx ---


def sekil(metin):
    """Metni taşıyan şekil. Sunumda paragraf <a:p>, metin <a:t> içindedir."""
    parcalar = metin if isinstance(metin, tuple) else (metin,)
    return (
        '<p:sp><p:nvSpPr><p:cNvPr id="2" name="Metin"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr/>'
        f"<p:txBody><a:bodyPr/>{slayt_paragrafi(*parcalar)}</p:txBody></p:sp>"
    )


def slayt_paragrafi(*parcalar):
    return "<a:p>" + "".join(f"<a:r><a:t>{escape(p)}</a:t></a:r>" for p in parcalar) + "</a:p>"


def grup(*sekiller):
    return (
        '<p:grpSp><p:nvGrpSpPr><p:cNvPr id="3" name="Grup"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>'
        f"<p:grpSpPr/>{''.join(sekiller)}</p:grpSp>"
    )


def cerceve(tur, icerik):
    """Tablo ve SmartArt'ın durduğu çerçeve."""
    return (
        '<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="4" name="Cerceve"/><p:cNvGraphicFramePr/>'
        '<p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="0" y="0"/><a:ext cx="1" cy="1"/></p:xfrm>'
        f'<a:graphic><a:graphicData uri="{OOXML}/drawingml/2006/{tur}">{icerik}</a:graphicData>'
        "</a:graphic></p:graphicFrame>"
    )


def slayt_tablosu(satirlar):
    hucre = "<a:tc><a:txBody><a:bodyPr/>{}</a:txBody><a:tcPr/></a:tc>"
    govde = "".join(
        '<a:tr h="1">' + "".join(hucre.format(slayt_paragrafi(h)) for h in satir) + "</a:tr>"
        for satir in satirlar
    )
    sutunlar = '<a:gridCol w="1"/>' * len(satirlar[0])
    return cerceve("table", f"<a:tbl><a:tblPr/><a:tblGrid>{sutunlar}</a:tblGrid>{govde}</a:tbl>")


SLAYT_NO = '<a:p><a:fld id="{00000000-0000-0000-0000-000000000000}" type="slidenum"><a:t>9</a:t></a:fld></a:p>'


def pptx(slaytlar):
    """Slaytlar sunumdaki sırayla verilir; `dosya` zip içindeki addır.

    En küçük yapıdır, ana slayt ve tema içermez; okuyucu onlara bakmaz.
    """
    ns = (
        f'xmlns:a="{OOXML}/drawingml/2006/main" xmlns:p="{OOXML}/presentationml/2006/main" '
        f'xmlns:r="{OOXML}/officeDocument/2006/relationships" '
        f'xmlns:dgm="{OOXML}/drawingml/2006/diagram"'
    )
    tur = f"{OOXML}/officeDocument/2006/relationships"

    def baglar(liste):
        ogeler = "".join(
            f'<Relationship Id="{kimlik}" Type="{tur}/{ad}" Target="{hedef}"/>'
            for kimlik, ad, hedef in liste
        )
        return f'{XML}<Relationships xmlns="{OOXML}/package/2006/relationships">{ogeler}</Relationships>'

    def agac(sekiller):
        return (
            '<p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/>'
            f"</p:nvGrpSpPr><p:grpSpPr/>{''.join(sekiller)}</p:spTree></p:cSld>"
        )

    icerik_turu = "application/vnd.openxmlformats-officedocument"
    parcalar = [("/ppt/presentation.xml", "presentationml.presentation.main")]
    dosyalar = [
        ("_rels/.rels", baglar([("rId1", "officeDocument", "ppt/presentation.xml")])),
        (
            "ppt/presentation.xml",
            f"{XML}<p:presentation {ns}><p:sldIdLst>"
            + "".join(f'<p:sldId id="{256 + i}" r:id="rId{i}"/>' for i in range(1, len(slaytlar) + 1))
            + '</p:sldIdLst><p:notesSz cx="6858000" cy="9144000"/></p:presentation>',
        ),
        (
            "ppt/_rels/presentation.xml.rels",
            baglar(
                (f"rId{i}", "slide", f"slides/{s['dosya']}") for i, s in enumerate(slaytlar, 1)
            ),
        ),
    ]
    for s in slaytlar:
        ad = s["dosya"]
        gizli = ' show="0"' if s.get("gizli") else ""
        sekiller, bag = list(s["sekiller"]), []
        parcalar.append((f"/ppt/slides/{ad}", "presentationml.slide"))
        if "not" in s:
            bag.append(("rId1", "notesSlide", f"../notesSlides/{ad}"))
            parcalar.append((f"/ppt/notesSlides/{ad}", "presentationml.notesSlide"))
            no = sekil("").replace("<a:p><a:r><a:t></a:t></a:r></a:p>", SLAYT_NO)
            dosyalar.append(
                (
                    f"ppt/notesSlides/{ad}",
                    f"{XML}<p:notes {ns}>{agac([sekil(s['not']), no])}</p:notes>",
                )
            )
        if "smartart" in s:
            bag.append(("rId2", "diagramData", f"../diagrams/{ad}"))
            parcalar.append((f"/ppt/diagrams/{ad}", "drawingml.diagramData"))
            sekiller.append(cerceve("diagram", '<dgm:relIds r:dm="rId2"/>'))
            noktalar = "".join(
                f'<dgm:pt modelId="{i}"><dgm:t><a:bodyPr/>{slayt_paragrafi(m)}</dgm:t></dgm:pt>'
                for i, m in enumerate(s["smartart"], 1)
            )
            dosyalar.append(
                (
                    f"ppt/diagrams/{ad}",
                    f"{XML}<dgm:dataModel {ns}><dgm:ptLst>{noktalar}</dgm:ptLst></dgm:dataModel>",
                )
            )
        dosyalar.append((f"ppt/slides/{ad}", f"{XML}<p:sld {ns}{gizli}>{agac(sekiller)}</p:sld>"))
        if bag:
            dosyalar.append((f"ppt/slides/_rels/{ad}.rels", baglar(bag)))
    turler = "".join(
        f'<Override PartName="{yol}" ContentType="{icerik_turu}.{t}+xml"/>' for yol, t in parcalar
    )
    dosyalar.insert(
        0,
        (
            "[Content_Types].xml",
            f'{XML}<Types xmlns="{OOXML}/package/2006/content-types">'
            '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
            f"{turler}</Types>",
        ),
    )
    return zip_yap(dosyalar)


# --- .xlsx ---


def xlsx():
    """İki sayfa. Sekme sırası dosya adlarından farklı, ikinci sayfa gizli."""
    tur = f"{OOXML}/officeDocument/2006/relationships"
    icerik = "application/vnd.openxmlformats-officedocument.spreadsheetml"
    ana = f'xmlns="{OOXML}/spreadsheetml/2006/main"'
    # Hücreler metin yerine bu listedeki sırayı yazar. "Sözleşmesi" iki biçimli parçadır.
    metinler = (
        "<si><t>Borçlu</t></si><si><t>Tutar</t></si><si><t>Açıklama</t></si>"
        "<si><t>Örnek Ticaret</t></si>"
        '<si><r><t>Kira Sözleş</t></r><r><rPr><b/></rPr><t>mesi</t></r></si>'
    )

    def sayfa(satirlar):
        return f"{XML}<worksheet {ana}><sheetData>{satirlar}</sheetData></worksheet>"

    return zip_yap(
        [
            (
                "[Content_Types].xml",
                f'{XML}<Types xmlns="{OOXML}/package/2006/content-types">'
                '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
                f'<Override PartName="/xl/workbook.xml" ContentType="{icerik}.sheet.main+xml"/>'
                f'<Override PartName="/xl/worksheets/sheet1.xml" ContentType="{icerik}.worksheet+xml"/>'
                f'<Override PartName="/xl/worksheets/sheet2.xml" ContentType="{icerik}.worksheet+xml"/>'
                f'<Override PartName="/xl/sharedStrings.xml" ContentType="{icerik}.sharedStrings+xml"/>'
                "</Types>",
            ),
            (
                "_rels/.rels",
                f'{XML}<Relationships xmlns="{OOXML}/package/2006/relationships">'
                f'<Relationship Id="rId1" Type="{tur}/officeDocument" Target="xl/workbook.xml"/>'
                "</Relationships>",
            ),
            (
                "xl/workbook.xml",
                f'{XML}<workbook {ana} xmlns:r="{tur}"><sheets>'
                '<sheet name="Ödemeler" sheetId="2" r:id="rId2"/>'
                '<sheet name="Arşiv &amp; Eski" sheetId="1" state="hidden" r:id="rId1"/>'
                "</sheets></workbook>",
            ),
            (
                "xl/_rels/workbook.xml.rels",
                f'{XML}<Relationships xmlns="{OOXML}/package/2006/relationships">'
                f'<Relationship Id="rId1" Type="{tur}/worksheet" Target="worksheets/sheet1.xml"/>'
                f'<Relationship Id="rId2" Type="{tur}/worksheet" Target="worksheets/sheet2.xml"/>'
                f'<Relationship Id="rId3" Type="{tur}/sharedStrings" Target="sharedStrings.xml"/>'
                "</Relationships>",
            ),
            (
                "xl/sharedStrings.xml",
                f'{XML}<sst {ana} count="5" uniqueCount="5">{metinler}</sst>',
            ),
            (
                "xl/worksheets/sheet1.xml",
                sayfa(
                    '<row r="1"><c r="A1" t="inlineStr"><is><t>Esas no</t></is></c>'
                    '<c r="B1"><v>2026114</v></c></row>'
                ),
            ),
            (
                "xl/worksheets/sheet2.xml",
                sayfa(
                    '<row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c>'
                    '<c r="C1" t="s"><v>2</v></c></row>'
                    '<row r="2"><c r="A2" t="s"><v>3</v></c><c r="B2"><v>1500.5</v></c>'
                    '<c r="C2" t="s"><v>4</v></c><c r="D2" t="b"><v>1</v></c></row>'
                    '<row r="3"><c r="A3" t="e"><v>#N/A</v></c></row>'
                    '<row r="42"><c r="A42" t="inlineStr"><is><t>Toplam</t></is></c>'
                    '<c r="B42"><f>2.3*2</f><v>4.5999999999999996</v></c>'
                    '<c r="C42" t="str"><f>"gecikmiş "&amp;"alacak"</f><v>gecikmiş alacak</v></c></row>'
                ),
            ),
        ]
    )


# --- PDF ---

# Standart PDF yazı tipinde bu harflerin kodu yok; 128'den başlayan kodlara atanır.
TURKCE = {
    "Ğ": "Gbreve", "ğ": "gbreve", "İ": "Idotaccent", "ı": "dotlessi",
    "Ş": "Scedilla", "ş": "scedilla", "Ç": "Ccedilla", "ç": "ccedilla",
    "Ö": "Odieresis", "ö": "odieresis", "Ü": "Udieresis", "ü": "udieresis",
}  # fmt: skip
KODLAR = {harf: 128 + i for i, harf in enumerate(TURKCE)}


def pdf_metni(metin):
    """Metni, yukarıdaki kodlarla onaltılık PDF dizgisine çevirir."""
    return bytes(KODLAR.get(h) or h.encode("ascii")[0] for h in metin).hex().encode()


def akis(sozluk, veri):
    """(sözlük, veri) çifti: sıkıştırılmış akış nesnesi."""
    return (sozluk + b" /Filter /FlateDecode", zlib.compress(veri, 9))


def rc4(anahtar, veri):
    s = list(range(256))
    j = 0
    for i in range(256):
        j = (j + s[i] + anahtar[i % len(anahtar)]) % 256
        s[i], s[j] = s[j], s[i]
    cikti = bytearray()
    i = j = 0
    for bayt in veri:
        i = (i + 1) % 256
        j = (j + s[i]) % 256
        s[i], s[j] = s[j], s[i]
        cikti.append(bayt ^ s[(s[i] + s[j]) % 256])
    return bytes(cikti)


def sifreleme(parola, kimlik):
    """PDF standart şifrelemesi (128 bit RC4, V2/R3). Anahtarı ve /Encrypt sözlüğünü döner.

    RC4 güvenli değildir; burada yalnızca parola isteyen bir dosya üretmek için var.
    """
    dolgu = bytes.fromhex("28BF4E5E4E758A4164004E56FFFA01082E2E00B6D0683E802F0CA9FE6453697A")
    dolgulu = (parola + dolgu)[:32]
    izin = -4

    def md5_50(veri):
        for _ in range(51):
            veri = hashlib.md5(veri).digest()
        return veri

    def rc4_20(anahtar, veri):
        for i in range(20):
            veri = rc4(bytes(b ^ i for b in anahtar), veri)
        return veri

    o = rc4_20(md5_50(dolgulu), dolgulu)
    anahtar = md5_50(dolgulu + o + izin.to_bytes(4, "little", signed=True) + kimlik)
    u = rc4_20(anahtar, hashlib.md5(dolgu + kimlik).digest()) + bytes(16)
    sozluk = (
        f"<< /Filter /Standard /V 2 /R 3 /Length 128 /P {izin} "
        f"/O <{o.hex()}> /U <{u.hex()}> >>"
    ).encode()
    return anahtar, sozluk


def pdf_yaz(nesneler, parola=None):
    """Numaraları 1'den başlayan nesneleri PDF dosyasına dizer. 1. nesne kök olmalı."""
    kimlik = hashlib.md5(repr(nesneler).encode()).digest()
    ek = f"/ID [<{kimlik.hex()}> <{kimlik.hex()}>]".encode()
    anahtar = None
    nesneler = list(nesneler)
    if parola:
        anahtar, sozluk = sifreleme(parola, kimlik)
        nesneler.append(sozluk)
        ek += b" /Encrypt %d 0 R" % len(nesneler)

    cikti = bytearray(b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n")
    konumlar = []
    for no, nesne in enumerate(nesneler, 1):
        konumlar.append(len(cikti))
        if isinstance(nesne, tuple):
            sozluk, veri = nesne
            if anahtar:
                tuz = no.to_bytes(3, "little") + bytes(2)
                veri = rc4(hashlib.md5(anahtar + tuz).digest(), veri)
            nesne = b"<< %s /Length %d >>\nstream\n%s\nendstream" % (sozluk, len(veri), veri)
        cikti += b"%d 0 obj\n%s\nendobj\n" % (no, nesne)

    xref = len(cikti)
    cikti += b"xref\n0 %d\n0000000000 65535 f \n" % (len(nesneler) + 1)
    for konum in konumlar:
        cikti += b"%010d 00000 n \n" % konum
    cikti += b"trailer\n<< /Size %d /Root 1 0 R %s >>\nstartxref\n%d\n%%%%EOF\n" % (
        len(nesneler) + 1, ek, xref,
    )  # fmt: skip
    return bytes(cikti)


def metinli_pdf(sayfalar, parola=None, kutu="0 0 595 842"):
    """Her sayfa bir satır listesidir. Kutu, sayfanın köşeleridir: sol, alt, sağ, üst."""
    # ToUnicode, harf kodlarının hangi karaktere karşılık geldiğini okuyucuya söyler.
    eslemeler = [(k, chr(k)) for k in range(32, 127)] + [(k, h) for h, k in KODLAR.items()]
    cmap = (
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n"
        "/CMapName /Fosfor def\n/CMapType 2 def\n"
        "1 begincodespacerange\n<00> <FF>\nendcodespacerange\n"
    )
    for bas in range(0, len(eslemeler), 100):  # bir blokta en çok 100 satır olabilir
        blok = eslemeler[bas : bas + 100]
        cmap += f"{len(blok)} beginbfchar\n"
        cmap += "".join(f"<{k:02X}> <{ord(h):04X}>\n" for k, h in blok)
        cmap += "endbfchar\n"
    cmap += "endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n"

    farklar = " ".join("/" + ad for ad in TURKCE.values())
    sayfa_nolari = [5 + 2 * i for i in range(len(sayfalar))]
    nesneler = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Count %d /Kids [%s] >>"
        % (len(sayfalar), b" ".join(b"%d 0 R" % n for n in sayfa_nolari)),
        (
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /ToUnicode 4 0 R "
            "/Encoding << /Type /Encoding /BaseEncoding /WinAnsiEncoding "
            f"/Differences [128 {farklar}] >> >>"
        ).encode(),
        akis(b"", cmap.encode()),
    ]
    for no, satirlar in zip(sayfa_nolari, sayfalar):
        icerik = b"BT\n/F1 12 Tf\n20 TL\n72 770 Td\n"
        icerik += b"".join(b"<%s> Tj\nT*\n" % pdf_metni(s) for s in satirlar)
        icerik += b"ET\n"
        nesneler.append(
            b"<< /Type /Page /Parent 2 0 R /MediaBox [%s] "
            b"/Resources << /Font << /F1 3 0 R >> >> /Contents %d 0 R >>" % (kutu.encode(), no + 1)
        )
        nesneler.append(akis(b"", icerik))
    return pdf_yaz(nesneler, parola)


# Taranmış sayfadaki yazı için 5x7 noktalık harfler.
NOKTA_HARFLER = {
    "T": "##### ..#.. ..#.. ..#.. ..#.. ..#.. ..#..",
    "A": ".###. #...# #...# ##### #...# #...# #...#",
    "R": "####. #...# #...# ####. #.#.. #..#. #...#",
    "M": "#...# ##.## #.#.# #.#.# #...# #...# #...#",
    "E": "##### #.... #.... ####. #.... #.... #####",
}


def taranmis_pdf(yazi):
    """Yazıyı görüntü olarak koyar; PDF'te hiç metin işlemi ve yazı tipi yoktur."""
    satirlar = [
        ".".join(NOKTA_HARFLER[h].split()[y] for h in yazi) for y in range(7)
    ]
    genislik = len(satirlar[0])
    # Her nokta bir bayt: 0 siyah, 255 beyaz.
    pikseller = bytes(0 if n == "#" else 255 for satir in satirlar for n in satir)
    return pdf_yaz(
        [
            b"<< /Type /Catalog /Pages 2 0 R >>",
            b"<< /Type /Pages /Count 1 /Kids [3 0 R] >>",
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] "
            b"/Resources << /XObject << /Im1 4 0 R >> >> /Contents 5 0 R >>",
            akis(
                b"/Type /XObject /Subtype /Image /Width %d /Height 7 "
                b"/ColorSpace /DeviceGray /BitsPerComponent 8" % genislik,
                pikseller,
            ),
            akis(b"", b"q\n%d 0 0 70 72 700 cm\n/Im1 Do\nQ\n" % (genislik * 10)),
        ]
    )


# --- UDF ---


def udf(paragraflar):
    """Metnin tamamı CDATA içindedir; paragraflar ona başlangıç ve uzunlukla bakar."""
    metin = ""
    ogeler = ""
    for p in paragraflar:
        p += "\n"
        ogeler += (
            f'<paragraph Alignment="0"><content startOffset="{len(metin)}" '
            f'length="{len(p)}" /></paragraph>\n'
        )
        metin += p
    return zip_yap(
        [
            (
                "content.xml",
                '<?xml version="1.0" encoding="UTF-8" ?>\n'
                '<template format_id="1.8">\n'
                f"<content><![CDATA[{metin}]]></content>\n"
                '<elements resolver="hvl-default">\n'
                f"{ogeler}</elements>\n"
                '<styles><style name="hvl-default" family="Times New Roman" size="12" /></styles>\n'
                "</template>\n",
            )
        ]
    )


def main():
    sozlesme = docx(
        paragraf("ÖRNEK KİRA SÖZLEŞMESİ"),
        # "Sözleşmesi" bilerek iki parçaya bölündü.
        paragraf("Kira Sözleş", "mesi uyarınca kiraya verenin alacağı her ayın başında ödenir."),
        paragraf("Iğdır'daki ılık bahçe için güvence bedeli & şartlar ayrıca düzenlenmiştir."),
    )
    # Dosya adlarındaki numaralar bilerek sunumdaki sıradan farklı.
    sunum = pptx(
        [
            {
                "dosya": "slide3.xml",
                "sekiller": [
                    sekil("ÖRNEK DAVA SUNUMU"),
                    sekil(("Kira Sözleş", "mesi uyarınca alacak doğmuştur.")),
                ],
                "not": "Duruşmada önce bilirkişi raporunu göster.",
            },
            {
                "dosya": "slide1.xml",
                "sekiller": [
                    slayt_tablosu([["Kalem", "Tutar"], ["Kira & aidat", "1.500 TL"]]),
                    grup(grup(sekil("Gruplanmış kutuda tahliye tarihi"))),
                ],
                "smartart": ["Arabuluculuk", "İstinaf"],
            },
            {
                "dosya": "slide2.xml",
                "sekiller": [sekil("Gizli slaytta uzlaşma teklifi")],
                "gizli": True,
            },
        ]
    )
    belgeler = {
        "sozlesme.docx": sozlesme,
        "tablo.docx": docx(
            paragraf("Ödeme planı aşağıdaki tablodadır."),
            tablo([["Açıklama", "Tutar"], ["Birinci taksit", "1.500 TL"], ["İkinci taksit", "2.750 TL"]]),
            paragraf("Gecikme hâlinde borçluya ihtar gönderilir."),
            paragraf("Taraflar bu planı kabul etmiştir."),
        ),
        # Yarıda kesilmiş zip: dosya dizini sonda olduğu için açılamaz.
        "bozuk.docx": sozlesme[: len(sozlesme) // 2],
        "sunum.pptx": sunum,
        "bozuk.pptx": sunum[: len(sunum) // 2],
        "odemeler.xlsx": xlsx(),
        "bozuk.xlsx": xlsx()[:1000],
        "iki-sayfa.pdf": metinli_pdf(
            [
                ["ÖRNEK BİLİRKİŞİ RAPORU", "Birinci sayfada kiracının borcu incelenmiştir."],
                ["SONUÇ", "İkinci sayfada işçilik alacağı hesaplanmıştır.", "Ağaç, çığ, ölçü ve IŞIK."],
            ]
        ),
        # Tireyle bölünmüş kelime, boş sayfa ve sol alt köşesi (0, 0) olmayan sayfalar.
        "zor-duzen.pdf": metinli_pdf(
            [["Kiracının alaca-", "ğı ödenir."], [], ["Üçüncü sayfa."]], kutu="0 700 595 800"
        ),
        "taranmis.pdf": taranmis_pdf("TARAMA"),
        "parolali.pdf": metinli_pdf([["Bu metin parola olmadan okunamaz."]], PAROLA),
        # Eski Windows programlarının kodlaması.
        "notlar.txt": (
            "GÖRÜŞME NOTLARI\r\n\r\n"
            "Karşı taraf uzlaşmaya yakın; bilirkişi raporu\r\n"
            "dosyaya girince yeniden görüşülecek.\r\n"
            "Işık Hanım'a ulaşılacak.\r\n"
        ).encode("cp1254"),
        # Türkçe Excel'in kaydettiği CSV: noktalı virgül, ondalık virgül.
        "giderler.csv": (
            "Kalem;Tutar;Açıklama\r\n"
            "Kira;1.500,00;Kira sözleşmesi uyarınca\r\n"
            'Kırtasiye;320,50;"Şubat; iki klasör"\r\n'
        ).encode("cp1254"),
        "dilekce.udf": udf(
            [
                "ÖRNEK DİLEKÇE",
                "Davacının alacağı, taraflar arasındaki hizmet sözleşmesinden doğmuştur.",
                "Faiz < %10 & masraflar dâhil değildir.",
            ]
        ),
    }
    for ad, veri in belgeler.items():
        (KLASOR / ad).write_bytes(veri)
        print(f"{ad}: {len(veri)} bayt")


if __name__ == "__main__":
    main()
