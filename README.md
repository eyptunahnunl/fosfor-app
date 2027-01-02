# Fosfor

[![CI](https://github.com/eyptunahnunl/fosfor-app/actions/workflows/ci.yml/badge.svg)](https://github.com/eyptunahnunl/fosfor-app/actions/workflows/ci.yml)
[![Lisans: MIT](https://img.shields.io/badge/lisans-MIT-blue.svg)](LICENSE)

[English](#english)

Bilgisayarınızdaki Word (.docx), Excel (.xlsx), PowerPoint (.pptx), metinli PDF, UDF, düz metin (.txt) ve CSV belgelerinin içinde kelime arayan, ücretsiz ve açık kaynaklı bir program. Windows, macOS ve Linux'ta çalışır.

## İndir ve kur

[**Son sürümü indirin**](https://github.com/eyptunahnunl/fosfor-app/releases/latest). Sayfadaki listeden bilgisayarınıza uyan dosyayı seçin:

| Bilgisayarınız | İndireceğiniz dosya |
| --- | --- |
| Windows | Adı `x64-setup.exe` ile biten dosya |
| macOS (13 veya üstü) | Adı `.dmg` ile biten dosya |
| Linux | Adı `.AppImage` veya `.deb` ile biten dosya |

İlk açılışta bilgisayarınız sizi uyarır. Bunun nedeni, paketlerin henüz Microsoft ve Apple'ın ücretli sertifikalarıyla imzalanmamış olmasıdır.

- **Windows:** Mavi uyarı penceresinde **Ek bilgi**'ye, sonra **Yine de çalıştır**'a basın.
- **macOS:** Programı bir kez açmayı deneyin ve uyarıyı kapatın. Sonra **Sistem Ayarları → Gizlilik ve Güvenlik** bölümünde **Yine de Aç**'a basın.

## Nasıl kullanılır

1. **Klasörlerinizi seçin.** İlk açılışta Masaüstü, Belgeler ve İndirilenler işaretli gelir. Başka klasör de ekleyebilirsiniz. Alt klasörler de taranır.
2. **Taramayı başlatın.** Program belgeleri bir kez okur. Belge sayısı çoksa bu biraz sürebilir.
3. **Kelimeyi yazın.** Listeden belgeyi seçin; kelimenin geçtiği cümleler altında açılır. Belgeyi açmak için **Belgeyi aç**'a basın.

Aramada bilmeniz gerekenler:

- Türkçe harf yazmanız gerekmez: `sozlesme` yazınca `Sözleşmesi` bulunur.
- Kelimenin başını yazmanız yeter: `alacak` yazınca `alacağı` da bulunur.
- Birden çok kelime yazarsanız, hepsinin geçtiği belgeler gelir.
- Bir ifadeyi aynen aramak için tırnak kullanın: `"kira bedeli"`. Tırnak içinde ek almış hâller bulunmaz.
- Klavyeyle de kullanabilirsiniz: yukarı ve aşağı oklarla seçin, Enter ile açın.

Düz metin ve CSV dosyalarında sonuç, satır numarasıyla gösterilir. Çok büyük dosyanın yalnızca başı aranır: `.txt` için ilk 5 MB, CSV için ilk 10 MB.

Program açıkken eklediğiniz, değiştirdiğiniz veya sildiğiniz belgeler birkaç saniye içinde aramaya yansır; her açılışta da klasörler yeniden denetlenir. Ağ sürücüsü gibi değişikliği bildirmeyen yerlerde bu en çok 15 dakika sürebilir; beklemek istemezseniz **Ayarlar → Yeniden tara**'ya basın. Ayarlar, sağ üstteki simgedir; görünümü (açık veya koyu) de oradan seçebilirsiniz.

### Excel tabloları

- Sayıları hücrede göründüğü gibi değil, noktasız yazın: `1.500,50 TL` görünen tutar için `1500,5`.
- Tarih hücreleri tarihle bulunmaz; Excel onları sayı olarak saklar.
- Çok büyük tablonun ilk 200.000 dolu satırı aranır.

### Taranmış belgeler ve okunamayan dosyalar

Taranmış bir PDF aslında sayfanın fotoğrafıdır. Fosfor içindeki yazıyı okuyamaz. Bu belgeleri yalnızca **dosya adıyla** bulur.

Yalnızca bulutta duran OneDrive veya iCloud dosyaları da böyledir. Fosfor bunları indirmez. Dosyayı bilgisayarınıza indirdiğinizde kendiliğinden okunur; okunmazsa **Ayarlar → Yeniden tara**'ya basın.

İçi okunamayan dosyalar ayrı bir listede durur. **Ayarlar** içindeki **Nedenlerini gör** bağlantısına basın. Dosyalar nedenine göre gruplanır: parola korumalı, bozuk, taranmış, erişilemiyor veya yalnızca bulutta.

## Gizlilik

- Belge içeriği, dosya adı ve yolu bilgisayarınızdan çıkmaz. Kullanım bilgisi toplanmaz.
- İnternete yalnızca güncelleme için bağlanılır. Program açılırken yeni sürüm olup olmadığına bakar.
- Belgeleriniz yalnızca okunur. Değiştirilmez, taşınmaz, silinmez.
- Son aramalarınız ve son açtığınız belgeler başlangıç ekranında görünür. Bunlar da yalnızca arama dizininde durur; aramaları **Son aramaları sil** ile silebilirsiniz.
- Hızlı arayabilmek için Fosfor bir **arama dizini** tutar. Bu dizin **belgelerinizin metnini içerir**. Bilgisayarınızda, programın veri klasöründe durur:
  - Windows: `%LOCALAPPDATA%\com.tunadev.fosfor`
  - macOS: `~/Library/Application Support/com.tunadev.fosfor`
  - Linux: `~/.local/share/com.tunadev.fosfor`
- Bilgisayar kaybolursa veya çalınırsa dizin de okunabilir. Bu yüzden **disk şifrelemesini açmanızı öneririz** (Windows'ta BitLocker, macOS'ta FileVault).
- Programı kaldırsanız bile bu klasör bilgisayarda kalabilir. İstemiyorsanız klasörü de silin.

## Sorun bildirme

Bir sorun görürseniz [buradan bildirin](https://github.com/eyptunahnunl/fosfor-app/issues). **Gerçek belge, kişi adı veya dosya adı eklemeyin**; bu sayfa herkese açıktır.

## Geliştirme

Gerekenler: Node.js 24 veya üstü, güncel kararlı Rust ve [Tauri 2 sistem gereksinimleri](https://v2.tauri.app/start/prerequisites/).

```sh
git clone https://github.com/eyptunahnunl/fosfor-app.git
cd fosfor-app
npm install
npm run tauri dev
```

Katkı vermek için [CONTRIBUTING.md](CONTRIBUTING.md), teknik plan için [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) dosyasına bakın. Güvenlik açıklarını [SECURITY.md](SECURITY.md) üzerinden bildirin. Sıradaki işler [yol haritasında](docs/ROADMAP.md).

## Lisans

[MIT](LICENSE)

---

## English

Fosfor is a free, open source desktop app that searches inside the Word (.docx), Excel (.xlsx), PowerPoint (.pptx), text-based PDF, UDF (the Turkish judiciary's document format), plain text and CSV files on your computer. It runs on Windows, macOS and Linux, and its interface is in Turkish.

**Download:** get the [latest release](https://github.com/eyptunahnunl/fosfor-app/releases/latest): `x64-setup.exe` for Windows, `.dmg` for macOS 13 or later, `.AppImage` or `.deb` for Linux. The packages are not yet signed with Microsoft or Apple certificates, so you will see a warning on first launch. On Windows choose "More info", then "Run anyway". On macOS try to open the app once, then choose "Open Anyway" under System Settings → Privacy & Security.

**Usage:** pick your folders, start the scan, type a word. You don't need Turkish letters (`sozlesme` finds `Sözleşmesi`), words match from their beginning, and quotes search for an exact phrase. Documents you add, change or delete while the program is open show up in search within a few seconds; **Yeniden tara** (rescan) in the settings forces a check.

**Privacy:** document contents, file names and paths never leave your computer. There is no telemetry; the network is used only for updates. Documents are only ever read. The search index **contains the text of your documents** and is stored in the app's local data folder (`com.tunadev.fosfor`). We recommend disk encryption (BitLocker, FileVault). Uninstalling the app may leave that folder behind.

**Development:** install Node.js 24+, stable Rust and the [Tauri 2 prerequisites](https://v2.tauri.app/start/prerequisites/), then run `npm install` and `npm run tauri dev`.

Issues and pull requests in English are welcome. Never attach real documents. Licensed under [MIT](LICENSE).
