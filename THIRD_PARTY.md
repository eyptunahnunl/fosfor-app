# Üçüncü taraf yazılımlar

Bağımlılıkların tam listesi `package-lock.json` ve `src-tauri/Cargo.lock` dosyalarındadır. Her biri kendi lisansına tabidir.

Repoya başka bir projeden kopyalanan kod, kaynak adresi, telif satırı ve lisans metniyle buraya yazılır. Uygulama iskeleti `create-tauri-app` şablonundan üretildi; bunun dışında kopyalanmış kod yok.

## Tesseract

Taranmış sayfaları okuyan program. Repoda durmaz; `src-tauri/scripts/tesseract-hazirla.mjs` sabit sürümlerini indirir, derler ve kurulum paketine ekler.

| | Kaynak | Lisans |
| --- | --- | --- |
| Tesseract 5.5.7 | <https://github.com/tesseract-ocr/tesseract> | Apache-2.0 |
| Türkçe dil verisi (`tur`) | <https://github.com/tesseract-ocr/tessdata_fast> | Apache-2.0 |
| Leptonica 1.87.0 | <https://github.com/DanBloomberg/leptonica> | BSD-2-Clause |

Lisans metinleri programla birlikte `tesseract/LICENSE-tesseract.txt` ve `tesseract/LICENSE-leptonica.txt` olarak dağıtılır. Kaynaklar değiştirilmeden derlenir.

OCR test belgeleri Liberation yazı tipiyle (SIL OFL 1.1) üretilir; yazı tipi dosyası repoda veya pakette yoktur.

## pdfium

PDF okumak için kullanılan hazır derlenmiş kütüphane. Repoda durmaz; `src-tauri/scripts/pdfium-indir.mjs` sabit bir sürümünü indirir ve kurulum paketine ekler.

| | Kaynak | Lisans |
| --- | --- | --- |
| pdfium | <https://pdfium.googlesource.com/pdfium/> | BSD-3-Clause ve Apache-2.0 |
| Derleme (sürüm `chromium/8179`) | <https://github.com/bblanchon/pdfium-binaries> | MIT, Copyright 2014-2025 Benoit Blanchon |

pdfium'un ve içindeki kütüphanelerin (FreeType, ICU, libjpeg-turbo, OpenJPEG, zlib ve diğerleri) lisans metinleri indirilen arşivden alınır ve programla birlikte `pdfium/LICENSE` ve `pdfium/licenses/` içinde dağıtılır.

## Yazı tipleri

Arayüzün yazı tipi dosyaları `src/fonts/` içindedir ve programla birlikte dağıtılır; internetten yüklenmez. Dosyalar Fontsource paketlerinden alındı.

| Yazı tipi | Kaynak | Lisans |
| --- | --- | --- |
| Wix Madefor Text | <https://github.com/wix/wixmadefor> | SIL Open Font License 1.1, Copyright 2023 The Wix Madefor Project Authors; metni `src/fonts/wix-madefor-text-OFL.txt` |
