# Mimari

Akış: seçilen klasörler → tarayıcı → okuyucular → Türkçe sadeleştirme → SQLite FTS5 dizini → arayüz. Okunamayan dosyalar ayrı listeye yazılır.

Bu bir plandır; henüz yalnızca Tauri şablonu var.

| Parça | Seçim |
| --- | --- |
| .docx | `zip` + `quick-xml` |
| PDF | `pdfium-render`; her platformun pdfium kütüphanesi pakete eklenir |
| UDF | zip içindeki XML (örnek dosyayla doğrulanacak) |
| Dizin | `rusqlite` (bundled) + FTS5, WAL |
| Tarama | `walkdir` ile boyut ve tarih karşılaştırma, `notify` ile izleme |

## Okuyucular

```rust
trait Extractor {
    fn extract(&self, path: &Path) -> Result<Vec<Page>>;
}
```

Uzantıya göre seçilir. Yeni dosya türü yeni bir modüldür. Her okuyucunun sürüm numarası vardır; değişince yalnızca o tür yeniden dizinlenir. PDF için sayfa, .docx ve UDF için paragraf numarası saklanır.

## Türkçe arama

- Dizine yazarken ve sorguda aynı sadeleştirme: İ, I, ı → i; ş → s; ğ → g; ü → u; ö → o; ç → c; â, î, û → a, i, u.
- Dikkat: Rust'ta `'İ'.to_lowercase()` iki karakter üretir. İ ve I küçültmeden önce elle eşlenir.
- Sadeleştirme karakter sayısını korur; vurgulama konumları özgün metne uyar. Önizleme özgün metinden gösterilir.
- Sorgu ön ek aramasıdır ve yumuşamayı kapsar (k→g, t→d, p→b): `alacak* OR alacag*`.
- Tırnak içindeki sorgu tam ifade aramasıdır.
- `"sozlesme"` yazınca `Sözleşmesi` bulunmalı.

## Dizin ve tarama

- Şema sürümü `user_version` ile tutulur.
- Açılışta boyut ve değiştirilme tarihi karşılaştırılır; yalnızca yeni ve değişen dosyalar okunur.
- Erişilemeyen kök klasörün (örneğin çıkarılmış USB) kayıtları silinmez.
- Dizin uygulamanın yerel veri klasöründe durur.

## Güncelleme

- `tauri-plugin-updater`; paketler ve `latest.json` GitHub Releases'te.
- Sürüm etiketi (`v0.2.0`) gönderilince GitHub Actions üç platformu derler, imzalar, yayımlar.
- Anahtar `npm run tauri signer generate` ile üretilir; derlemede `TAURI_SIGNING_PRIVATE_KEY` secret olarak verilir. Anahtar kaybolursa kurulu programlar güncellenemez.
- `endpoints` listesinde yalnızca GitHub adresi olur.
