#!/usr/bin/env python3
"""metin.txt içeriğini basılıp taranmış gibi görünen PDF'lere çevirir.

Kullanım: pip install pillow
          python3 src-tauri/tests/fixtures/ocr/tara.py
          python3 src-tauri/tests/fixtures/ocr/tara.py --olcum KLASOR
          python3 src-tauri/tests/fixtures/ocr/tara.py --kuyruk KLASOR

`--olcum` ve `--kuyruk`, repoya girmeyen daha geniş ölçüm kümeleri üretir. Ölçüm testleri:
src/ocr.rs (doğruluk) ve src/ocr_queue.rs (200 belgelik klasör).
Yazı tipi (Liberation, SIL OFL 1.1) geçici indirilir, repoya konmaz.
"""

import hashlib
import io
import random
import sys
import tarfile
import urllib.request
import zlib
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw, ImageFilter, ImageFont

KLASOR = Path(__file__).resolve().parent
sys.path.insert(0, str(KLASOR.parent))
sys.dont_write_bytecode = True
from uret import pdf_yaz  # noqa: E402

YAZI_TIPI_ADRES = (
    "https://github.com/liberationfonts/liberation-fonts/files/7261482/"
    "liberation-fonts-ttf-2.1.5.tar.gz"
)
YAZI_TIPI_TOPLAM = "7191c669bf38899f73a2094ed00f7b800553364f90e2637010a69c0e268f25d0"
A4_INC = (8.27, 11.69)


def yazi_tipleri():
    veri = urllib.request.urlopen(YAZI_TIPI_ADRES).read()
    if hashlib.sha256(veri).hexdigest() != YAZI_TIPI_TOPLAM:
        raise SystemExit("Yazı tipinin sağlama toplamı tutmuyor.")
    with tarfile.open(fileobj=io.BytesIO(veri)) as arsiv:
        return {
            uye.name.rsplit("/", 1)[1]: arsiv.extractfile(uye).read()
            for uye in arsiv
            if uye.name.endswith(".ttf")
        }


def sayfa_ciz(metin, yazi_tipi, punto=12, dpi=600):
    """Metni A4 sayfaya satırlara bölerek basar. Sonra küçültmek için büyük çizilir."""
    sayfa = Image.new("L", [round(k * dpi) for k in A4_INC], 255)
    cizim = ImageDraw.Draw(sayfa)
    tip = ImageFont.truetype(io.BytesIO(yazi_tipi), round(punto * dpi / 72))
    kenar, y = dpi, dpi
    for paragraf in metin.split("\n"):
        satir = ""
        for kelime in paragraf.split():
            deneme = f"{satir} {kelime}".strip()
            if tip.getlength(deneme) > sayfa.width - 2 * kenar:
                cizim.text((kenar, y), satir, font=tip, fill=0)
                y += round(punto * 1.35 * dpi / 72)
                satir = kelime
            else:
                satir = deneme
        cizim.text((kenar, y), satir, font=tip, fill=0)
        y += round(punto * 1.35 * dpi / 72)
    return sayfa


def tablo_ciz(metin, yazi_tipi, dpi=600):
    """Çizgili tablo: dikey çizgiler sayfayı yan yatmış gösterebilir."""
    sayfa = Image.new("L", [round(k * dpi) for k in A4_INC], 255)
    cizim = ImageDraw.Draw(sayfa)
    tip = ImageFont.truetype(io.BytesIO(yazi_tipi), round(11 * dpi / 72))
    kelimeler = [k for k in metin.split() if len(k) < 14]
    sutun, satir = (sayfa.width - 2 * dpi) // 4, round(0.3 * dpi)
    for i, kelime in enumerate(kelimeler[:120]):
        x, y = dpi + i % 4 * sutun, dpi + i // 4 * satir
        cizim.rectangle((x, y, x + sutun, y + satir), outline=0, width=dpi // 75)
        cizim.text((x + dpi // 12, y + dpi // 20), kelime, font=tip, fill=0)
    return sayfa, " ".join(kelimeler[:120])


def resim_ciz(dpi=150):
    """Yazı içermeyen, fotoğrafa benzeyen sayfa."""
    rastgele = random.Random(70)
    kucuk = Image.frombytes("L", (60, 85), rastgele.randbytes(60 * 85))
    kucuk = kucuk.filter(ImageFilter.GaussianBlur(1.5))
    return kucuk.resize([round(k * dpi) for k in A4_INC], Image.BICUBIC)


def tara(sayfa, dpi, aci=0.0, bulanik=0.0, gurultu=0, kagit=255, murekkep=0):
    """Basılı sayfayı tarayıcıdan geçmiş gibi bozar. Rastgelelik sabittir."""
    if aci:
        # Önce sayfanın tarayıcıya konuluş yönü (en ve boy yer değiştirebilir), sonra eğiklik.
        ceyrek = round(aci / 90) * 90
        sayfa = sayfa.rotate(ceyrek, expand=True)
        sayfa = sayfa.rotate(aci - ceyrek, resample=Image.BICUBIC, fillcolor=255)
    en, boy = A4_INC if sayfa.width < sayfa.height else A4_INC[::-1]
    sayfa = sayfa.resize([round(en * dpi), round(boy * dpi)], Image.LANCZOS)
    if bulanik:
        sayfa = sayfa.filter(ImageFilter.GaussianBlur(bulanik))
    # Kâğıt tam beyaz, mürekkep tam siyah değildir.
    sayfa = sayfa.point([murekkep + (kagit - murekkep) * i // 255 for i in range(256)])
    if gurultu:
        rastgele = random.Random(66)
        ek = bytes(
            min(255, max(0, round(rastgele.gauss(128, gurultu))))
            for _ in range(sayfa.width * sayfa.height)
        )
        ek = Image.frombytes("L", sayfa.size, ek)
        sayfa = ImageChops.add(sayfa, ek, scale=1, offset=-128)
    return sayfa


def pdf(sayfa, jpeg=None):
    """Tek görüntülük PDF. `jpeg` kalite verilmezse görüntü siyah beyaz saklanır."""
    if jpeg:
        tampon = io.BytesIO()
        sayfa.save(tampon, "JPEG", quality=jpeg)
        goruntu, bit, suzgec = tampon.getvalue(), 8, b"/DCTDecode"
    else:
        goruntu = zlib.compress(sayfa.point(lambda p: 255 * (p > 128)).convert("1").tobytes(), 9)
        bit, suzgec = 1, b"/FlateDecode"
    en, boy = (595, 842) if sayfa.width < sayfa.height else (842, 595)
    icerik = b"q %d 0 0 %d 0 0 cm /Im1 Do Q" % (en, boy)
    return pdf_yaz(
        [
            b"<< /Type /Catalog /Pages 2 0 R >>",
            b"<< /Type /Pages /Count 1 /Kids [3 0 R] >>",
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 %d %d] " % (en, boy)
            + b"/Resources << /XObject << /Im1 4 0 R >> >> /Contents 5 0 R >>",
            (
                b"/Type /XObject /Subtype /Image /Width %d /Height %d /ColorSpace /DeviceGray "
                b"/BitsPerComponent %d /Filter %s" % (*sayfa.size, bit, suzgec),
                goruntu,
            ),
            (b"", icerik),
        ]
    )


def karma_pdf(tip):
    """1. sayfa 4 derece eğik tarama, 2. metin, 3. boş, 4. yan yatmış tarama."""
    def tarama(metin, aci):
        sayfa = tara(sayfa_ciz(metin, tip, 14), 150, aci=aci).convert("1", dither=Image.NONE)
        sozluk = b"/Type /XObject /Subtype /Image /Width %d /Height %d" % sayfa.size
        sozluk += b" /ColorSpace /DeviceGray /BitsPerComponent 1 /Filter /FlateDecode"
        return sozluk, zlib.compress(sayfa.tobytes(), 9)

    def sayfa(icerik, en=595, boy=842):
        return (
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 %d %d] /Resources << /Font << /F1 "
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> >> "
            b"/XObject << /Im1 7 0 R /Im2 8 0 R >> >> /Contents %d 0 R >>" % (en, boy, icerik)
        )

    return pdf_yaz(
        [
            b"<< /Type /Catalog /Pages 2 0 R >>",
            b"<< /Type /Pages /Count 4 /Kids [3 0 R 4 0 R 5 0 R 6 0 R] >>",
            sayfa(9),
            sayfa(10),
            sayfa(11),
            sayfa(12, 842, 595),
            tarama("Davacının kıdem tazminatı alacağı hesaplanmıştır.\n" * 8, 4),
            tarama("Bilirkişi raporu sulh hukuk mahkemesine sunulmuştur.\n" * 8, 90),
            (b"", b"q 595 0 0 842 0 0 cm /Im1 Do Q"),
            (b"", b"BT /F1 12 Tf 72 700 Td (Ek metin sayfasi) Tj ET"),
            (b"", b""),
            (b"", b"q 842 0 0 595 0 0 cm /Im2 Do Q"),
        ]
    )


def kuyruk(hedef, metin, tipler, belge_sayisi=200):
    """Kuyruk ölçümü: toplam 1000 sayfa. 40 farklı tarama belgelere karışık dağıtılır."""
    rastgele = random.Random(70)
    paragraflar = metin.split("\n")
    gorseller = []
    for i in range(40):
        rastgele.shuffle(paragraflar)
        tip = tipler[rastgele.choice(["LiberationSerif-Regular.ttf", "LiberationSans-Regular.ttf"])]
        aci = rastgele.uniform(-3, 3) + rastgele.choices([0, 90, 180], [18, 1, 1])[0]
        sayfa = sayfa_ciz("\n".join(paragraflar), tip, rastgele.choice([10, 11, 12]), 300)
        ayar = dict(dpi=rastgele.choice([150, 200, 300]), aci=aci, kagit=235, murekkep=40)
        tampon = io.BytesIO()
        sayfa = tara(sayfa, bulanik=0.5, **ayar)
        sayfa.save(tampon, "JPEG", quality=60)
        gorseller.append((sayfa.size, tampon.getvalue()))
    for belge in range(belge_sayisi):
        nesneler, kimlikler = [b"<< /Type /Catalog /Pages 2 0 R >>", b""], []
        for _ in range(belge % 9 + 1 if belge < 198 else 5):
            (en, boy), veri = rastgele.choice(gorseller)
            no = len(nesneler) + 1
            kimlikler.append(no)
            kutu = (595, 842) if en < boy else (842, 595)
            nesneler += [
                b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 %d %d] /Resources << /XObject "
                b"<< /Im1 %d 0 R >> >> /Contents %d 0 R >>" % (*kutu, no + 1, no + 2),
                (
                    b"/Type /XObject /Subtype /Image /Width %d /Height %d /ColorSpace "
                    b"/DeviceGray /BitsPerComponent 8 /Filter /DCTDecode" % (en, boy),
                    veri,
                ),
                (b"", b"q %d 0 0 %d 0 0 cm /Im1 Do Q" % kutu),
            ]
        nesneler[1] = b"<< /Type /Pages /Count %d /Kids [%s] >>" % (
            len(kimlikler),
            b" ".join(b"%d 0 R" % no for no in kimlikler),
        )
        (hedef / f"belge-{belge:03}.pdf").write_bytes(pdf_yaz(nesneler))


# ad: (tarama ayarları, JPEG kalitesi)
BOZMALAR = {
    "temiz": (dict(dpi=300), None),
    "egik": (dict(dpi=200, aci=1.5, bulanik=0.5, gurultu=8, kagit=235, murekkep=40), 60),
    "dusuk": (dict(dpi=110, bulanik=0.3, gurultu=5, kagit=240, murekkep=30), 60),
}
OLCUM_BOZMALARI = BOZMALAR | {
    "fotokopi": (dict(dpi=200, bulanik=1.2), None),
    "soluk": (dict(dpi=150, gurultu=12, kagit=220, murekkep=120), 50),
}
EGIK = dict(dpi=200, bulanik=0.5, gurultu=8, kagit=235, murekkep=40)
for _aci in (-8, -6, -4, -3, -2, 2, 3, 4, 6, 8, 90, 180, 270, 94, 183):
    OLCUM_BOZMALARI[f"aci{_aci:+04d}"] = (EGIK | dict(aci=_aci), 60)


def main():
    metin = (KLASOR / "metin.txt").read_text("utf-8")
    tipler = yazi_tipleri()
    if sys.argv[1:2] == ["--kuyruk"]:
        kuyruk(Path(sys.argv[2]), metin, tipler)
        return
    if sys.argv[1:2] == ["--olcum"]:
        hedef, bozmalar = Path(sys.argv[2]), OLCUM_BOZMALARI
        secilen = {
            "serif12": ("LiberationSerif-Regular.ttf", 12),
            "serif10": ("LiberationSerif-Regular.ttf", 10),
            "sans11": ("LiberationSans-Regular.ttf", 11),
        }
    else:
        hedef, bozmalar = KLASOR, BOZMALAR
        secilen = {"": ("LiberationSerif-Regular.ttf", 12)}
        (KLASOR / "karma.pdf").write_bytes(karma_pdf(tipler["LiberationSans-Regular.ttf"]))
        (KLASOR / "resim.pdf").write_bytes(pdf(resim_ciz(40), 60))
    for tip_adi, (dosya, punto) in secilen.items():
        sayfa = sayfa_ciz(metin, tipler[dosya], punto)
        for ad, (ayar, jpeg) in bozmalar.items():
            veri = pdf(tara(sayfa, **ayar), jpeg)
            yol = hedef / f"{f'{tip_adi}-' if tip_adi else ''}{ad}.pdf"
            yol.write_bytes(veri)
            print(f"{yol.name}: {len(veri)} bayt")
    if hedef != KLASOR:
        tablo, beklenen = tablo_ciz(metin, tipler["LiberationSans-Regular.ttf"])
        for ad, aci in {"tablo": 0, "tablo-egik": 3, "tablo-yan": 90}.items():
            (hedef / f"{ad}.pdf").write_bytes(pdf(tara(tablo, **(EGIK | dict(aci=aci))), 60))
            (hedef / f"{ad}.txt").write_text(beklenen, "utf-8")
        (hedef / "resim.pdf").write_bytes(pdf(resim_ciz(), 60))


if __name__ == "__main__":
    main()
