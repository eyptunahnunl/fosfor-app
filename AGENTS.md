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
- OCR tamamen bilgisayarda çalışır (Tesseract); belge veya görüntü hiçbir yere gönderilmez.
- 1.0.0 çıkana kadar ara sürüm yayımlanmaz; işler `main` dalında birikir.

## Çalışma şekli

- Proje açık kaynak geliştirilir; `CONTRIBUTING.md` bizim için de geçerli. `main` dalına doğrudan commit atma: dal aç, PR gönder, CI geçsin.
- Commit, issue ve PR'lar herkese açıktır. Commit başlıkları Conventional Commits biçimindedir.
- Kullanıcıyı etkileyen değişikliği `CHANGELOG.md` içine yaz. Kopyalanan kodu `THIRD_PARTY.md` içine yaz.
- Proje sahibi yazılımcı, Rust öğreniyor. Rust kodunu sade tut, alışılmadık yapıları kısaca açıkla.
- Bir iş bitince `docs/ROADMAP.md` içindeki kutuyu işaretle. Bir karar değişirse `docs/PROJECT.md` güncellenir.

## Ekip düzeni

Üç oturum birlikte çalışır: mimar, backend agent'ı, frontend agent'ı. Mimar işi dağıtır, PR'ları inceler ve birleştirir.

| Rol | Sahip olduğu yer |
| --- | --- |
| Backend | `src-tauri/` |
| Frontend | `src/`, `index.html`, `public/`, arayüz bağımlılıkları |
| Mimar | `docs/`, `.github/`, `AGENTS.md`, sürüm ve yayın işleri |

Agent kuralları:

- Ana klasörde çalışma. Kendi worktree'ni kullan: backend `.claude/worktrees/backend`, frontend `.claude/worktrees/frontend`. Yoksa `git worktree add .claude/worktrees/<rol> -b <dal> origin/main` ile oluştur.
- Her issue için `origin/main` üzerinden yeni dal aç: `feat/7-docx-okuyucu`. Başlamadan önce `git fetch` yap.
- Yalnızca sana verilen issue'yu çöz. Başka rolün alanına dokunma; orada değişiklik gerekiyorsa PR açıklamasına yaz.
- Backend ile frontend arasındaki sözleşme `docs/ARCHITECTURE.md` içindeki "Komut sözleşmesi" bölümüdür. Değişmesi gerekiyorsa aynı PR'da o bölümü de güncelle ve açıklamada belirt.
- Bitince `CONTRIBUTING.md` içindeki denetimleri çalıştır, PR aç, açıklamaya `Closes #N` yaz. `docs/ROADMAP.md` kutusunu aynı PR'da işaretle.
- PR'ı kendin birleştirme. CI kırmızıysa düzelt. İnceleme yorumu gelirse aynı dala commit at.
- Proje sahibine soru sorma. Belirsizlikte en sade seçeneği uygula ve PR açıklamasında "Varsayımlar" başlığı altına yaz. Gerçekten ilerleyemiyorsan durumu son mesajında `ENGEL:` ile başlayarak yaz ve dur.
- İş bitince son mesajın `BİTTİ: <PR adresi>` ile başlasın.
