# Fosfor

Bilgisayardaki Word (.docx), metinli PDF ve UDF belgelerinin içinde kelime arayan, açık kaynaklı (MIT) masaüstü programı. İlk kullanıcısı yazılımcı olmayan bir avukat.

Yığın: Tauri 2, arka taraf Rust, arayüz React + TypeScript + Vite.

## Önce oku

| Dosya | Ne zaman |
| --- | --- |
| `docs/PROJECT.md` | Kapsam, kararlar, riskler |
| `docs/ROADMAP.md` | Sıradaki iş |
| `docs/ARCHITECTURE.md` | Rust tarafında bir şey yazmadan önce |
| `docs/DESIGN.md` | Arayüzde bir şey yazmadan önce |

## Komutlar

- `npm install`
- `npm run tauri dev`: geliştirme
- `npm run build`: TypeScript denetimi ve arayüz derlemesi
- `cargo test` (`src-tauri/` içinde)

## Değişmez kurallar

- Belge içeriği, dosya adı ve yolu bilgisayardan çıkmaz. Telemetri yok. İnternet yalnızca güncelleme için kullanılır.
- Gerçek müvekkil belgesi, adı veya yolu repoya, testlere, loglara ve issue'lara girmez. Test verisi uydurmadır.
- İmza anahtarı ve diğer gizli bilgiler repoya girmez.
- Kullanıcının belgeleri yalnızca okunur. Program onları değiştirmez, taşımaz, silmez.
- Bozuk veya şifreli dosya programı çökertmez; "okunamayanlar" listesine düşer.
- Arayüz metinleri Türkçe.
- OCR MVP kapsamında değil.

## Çalışma şekli

- Proje açık kaynak geliştirilir; `CONTRIBUTING.md` bizim için de geçerli. `main` dalına doğrudan commit atma: dal aç, PR gönder, CI geçsin.
- Commit, issue ve PR'lar herkese açıktır. Commit başlıkları Conventional Commits biçimindedir.
- Kullanıcıyı etkileyen değişikliği `CHANGELOG.md` içine yaz. Kopyalanan kodu `THIRD_PARTY.md` içine yaz.
- Proje sahibi yazılımcı, Rust öğreniyor. Rust kodunu sade tut, alışılmadık yapıları kısaca açıkla.
- Bir iş bitince `docs/ROADMAP.md` içindeki kutuyu işaretle. Bir karar değişirse `docs/PROJECT.md` güncellenir.
