# Katkı rehberi

Katkın için teşekkürler. Issue ve pull request'ler Türkçe veya İngilizce olabilir.

## Gerçek belge paylaşma

Issue'lara, PR'lara, testlere, ekran görüntülerine ve loglara gerçek belge, kişi adı, dosya adı veya dosya yolu ekleme. Hata belirli bir belgede çıkıyorsa aynı hatayı veren, uydurma içerikli küçük bir dosya hazırla.

## Başlamadan önce

- Küçük düzeltmeler için doğrudan PR açabilirsin.
- Yeni özellik veya büyük değişiklik için önce issue aç. Kapsam [docs/PROJECT.md](docs/PROJECT.md), sıradaki işler [docs/ROADMAP.md](docs/ROADMAP.md) içinde.
- Rust tarafı için [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md), arayüz için [docs/DESIGN.md](docs/DESIGN.md) dosyasını oku. Tasarım bağlantıları herkese açık değil; gerekirse issue'da ekran görüntüsü iste.

## Akış

1. Repoyu fork'la ve `main` üzerinden bir dal aç: `feat/docx-okuyucu`, `fix/bozuk-pdf`, `docs/readme`.
2. Değişikliği yap, davranış değişiyorsa test ekle.
3. Aşağıdaki denetimleri çalıştır.
4. Kullanıcıyı etkileyen değişikliği [CHANGELOG.md](CHANGELOG.md) içindeki "Yayımlanmadı" bölümüne yaz.
5. `main` dalına PR aç. CI geçince incelenir ve birleştirilir.

Commit başlıklarında [Conventional Commits](https://www.conventionalcommits.org/) kullanılır: `feat: docx okuyucu ekle`.

## Denetimler

```sh
npm ci
npm run build
node src-tauri/scripts/pdfium-indir.mjs
npm test
cd src-tauri
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
```

`npm run build` önce çalışmalı; Rust derlemesi `dist/` klasörünü kullanır. `pdfium-indir.mjs`, PDF okuyucunun kütüphanesini GitHub'dan indirir; yeniden çalıştırınca hazırsa indirmez. `npm run tauri dev` bunu kendisi yapar.

## Kod kuralları

- Arayüz metinleri Türkçe.
- Kullanıcının belgeleri yalnızca okunur.
- Bozuk veya şifreli dosya programı çökertmez.
- Ağ isteği yapan kod, güncelleme dışında kabul edilmez.
- Yeni bağımlılığın lisansı MIT ile uyumlu olmalı. Kopyalanan kod [THIRD_PARTY.md](THIRD_PARTY.md) dosyasına yazılır.

Katkın, projenin [MIT lisansı](LICENSE) ile yayımlanır.
