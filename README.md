# Fosfor

[![CI](https://github.com/eyptunahnunl/fosfor-app/actions/workflows/ci.yml/badge.svg)](https://github.com/eyptunahnunl/fosfor-app/actions/workflows/ci.yml)
[![Lisans: MIT](https://img.shields.io/badge/lisans-MIT-blue.svg)](LICENSE)

[English](#english)

Bilgisayarındaki Word (.docx), metinli PDF ve UDF belgelerinin içinde kelime arayan, açık kaynaklı masaüstü programı. Windows, macOS ve Linux için geliştiriliyor.

> **Durum:** Geliştirmenin başındayız. Arama henüz çalışmıyor ve indirilebilir bir sürüm yok. Sıradaki işler [yol haritasında](docs/ROADMAP.md).

## Hedeflenen özellikler

- Seçilen klasörlerdeki belgelerin içinde arama, tırnakla tam ifade
- Türkçe harf ve ek eşleştirme: `sozlesme` yazınca `Sözleşmesi` bulunur
- Eşleşen cümlelerin önizlemesi
- Okunamayan dosyaların ayrı listesi

Taranmış PDF'lerin içinde arama (OCR) ilk sürümün kapsamında değil.

## Gizlilik

- Belge içeriği, dosya adı ve yolu bilgisayardan çıkmaz. Telemetri yoktur.
- İnternet yalnızca program güncellemesi için kullanılır.
- Belgeler yalnızca okunur; değiştirilmez, taşınmaz, silinmez.

## Geliştirme

Gerekenler: Node.js 24 veya üstü, güncel kararlı Rust ve [Tauri 2 sistem gereksinimleri](https://v2.tauri.app/start/prerequisites/).

```sh
git clone https://github.com/eyptunahnunl/fosfor-app.git
cd fosfor-app
npm install
npm run tauri dev
```

Katkı vermek için [CONTRIBUTING.md](CONTRIBUTING.md), teknik plan için [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) dosyasına bak. Güvenlik açıklarını [SECURITY.md](SECURITY.md) üzerinden bildir.

## Lisans

[MIT](LICENSE)

---

## English

Fosfor is an open source desktop app that searches inside the Word (.docx), text-based PDF and UDF (the Turkish judiciary's document format) files on your computer. It targets Windows, macOS and Linux, and its interface is in Turkish.

**Status:** early development. Search does not work yet and there is no release to download. See the [roadmap](docs/ROADMAP.md) (in Turkish).

**Privacy:** document contents, file names and paths never leave your computer. There is no telemetry; the network is used only for app updates. Documents are only ever read, never modified.

**Development:** install Node.js 24+, stable Rust and the [Tauri 2 prerequisites](https://v2.tauri.app/start/prerequisites/), then run `npm install` and `npm run tauri dev`.

Issues and pull requests in English are welcome. Never attach real documents. Licensed under [MIT](LICENSE).
