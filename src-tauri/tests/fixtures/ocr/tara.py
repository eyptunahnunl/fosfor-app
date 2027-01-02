#!/usr/bin/env python3
"""metin.txt içeriğini basılıp taranmış gibi görünen PDF'lere çevirir.

Kullanım: pip install pillow
          python3 src-tauri/tests/fixtures/ocr/tara.py
          python3 src-tauri/tests/fixtures/ocr/tara.py --olcum KLASOR

`--olcum`, repoya girmeyen daha geniş bir ölçüm kümesi üretir. Ölçüm testi: src/ocr.rs.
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


def tara(sayfa, dpi, aci=0.0, bulanik=0.0, gurultu=0, kagit=255, murekkep=0):
    """Basılı sayfayı tarayıcıdan geçmiş gibi bozar. Rastgelelik sabittir."""
    if aci:
        sayfa = sayfa.rotate(aci, resample=Image.BICUBIC, fillcolor=255)
    sayfa = sayfa.resize([round(k * dpi) for k in A4_INC], Image.LANCZOS)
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
    icerik = b"q 595 0 0 842 0 0 cm /Im1 Do Q"
    return pdf_yaz(
        [
            b"<< /Type /Catalog /Pages 2 0 R >>",
            b"<< /Type /Pages /Count 1 /Kids [3 0 R] >>",
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] "
            b"/Resources << /XObject << /Im1 4 0 R >> >> /Contents 5 0 R >>",
            (
                b"/Type /XObject /Subtype /Image /Width %d /Height %d /ColorSpace /DeviceGray "
                b"/BitsPerComponent %d /Filter %s" % (*sayfa.size, bit, suzgec),
                goruntu,
            ),
            (b"", icerik),
        ]
    )


# ad: (tarama ayarları, JPEG kalitesi)
BOZMALAR = {
    "temiz": (dict(dpi=300), None),
    "egik": (dict(dpi=200, aci=1.5, bulanik=0.5, gurultu=8, kagit=235, murekkep=40), 60),
    "dusuk": (dict(dpi=110, bulanik=0.3, gurultu=5, kagit=240, murekkep=30), 60),
}
OLCUM_BOZMALARI = BOZMALAR | {
    "fotokopi": (dict(dpi=200, bulanik=1.2), None),
    "soluk": (dict(dpi=150, gurultu=12, kagit=220, murekkep=120), 50),
    "cok-egik": (dict(dpi=200, aci=-4, bulanik=0.5, gurultu=8, kagit=235, murekkep=40), 60),
}


def main():
    metin = (KLASOR / "metin.txt").read_text("utf-8")
    tipler = yazi_tipleri()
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
    for tip_adi, (dosya, punto) in secilen.items():
        sayfa = sayfa_ciz(metin, tipler[dosya], punto)
        for ad, (ayar, jpeg) in bozmalar.items():
            veri = pdf(tara(sayfa, **ayar), jpeg)
            yol = hedef / f"{f'{tip_adi}-' if tip_adi else ''}{ad}.pdf"
            yol.write_bytes(veri)
            print(f"{yol.name}: {len(veri)} bayt")


if __name__ == "__main__":
    main()
