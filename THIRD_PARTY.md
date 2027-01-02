# Üçüncü taraf yazılımlar

Bağımlılıkların tam listesi `package-lock.json` ve `src-tauri/Cargo.lock` dosyalarındadır. Her biri kendi lisansına tabidir.

Repoya başka bir projeden kopyalanan kod, kaynak adresi, telif satırı ve lisans metniyle buraya yazılır. Uygulama iskeleti `create-tauri-app` şablonundan üretildi; bunun dışında kopyalanmış kod yok.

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
| Literata | <https://github.com/googlefonts/literata> | SIL Open Font License 1.1, Copyright 2017 The Literata Project Authors; metni `src/fonts/literata-OFL.txt` |
| Public Sans | <https://github.com/uswds/public-sans> | SIL Open Font License 1.1, Copyright 2015 The Public Sans Project Authors; metni `src/fonts/public-sans-OFL.txt` |
