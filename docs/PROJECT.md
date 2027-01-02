# Proje

Asıl proje dokümanı: https://claude.ai/artifact/WSHZzqxjVdYghqPnqscMNh

Bu dosya onun özetidir. İkisi çelişirse asıl doküman geçerlidir; açamıyorsan kullanıcıya sor.

## Özet

Fosfor, bilgisayardaki Word, PDF ve UDF belgelerinin içinde kelime arar. İlk kullanıcısı, dağınık dosyalarla çalışan bir avukattır.

- **Yerel çalışır:** belgeler ve dizin bilgisayardan çıkmaz.
- **Sade kalır:** arama kutusu, sonuç listesi, önizleme.
- **Çoklu platform:** Windows, macOS, Linux. Arayüz aynıdır, pencere çerçevesi sisteme aittir.

## MVP

- Klasör seçme (Masaüstü, Belgeler, İndirilenler hazır gelir)
- .docx, metinli PDF ve UDF içinde arama, tırnakla tam ifade
- Türkçe harf ve ek eşleştirme
- Eşleşen cümlelerin önizlemesi, dosyayı açma
- Okunamayan dosyalar listesi
- Güncelleme butonu

1.0.0 kapsamı: OCR (Tesseract), yeni arayüz (Sade Sayfa), klasör izleme, kolay belge biçimleri (pptx, xlsx, txt, csv, rtf, OpenDocument), alıntı kopyalama. Ayrıntı `docs/ROADMAP.md` içinde.

1.1.0 kapsamı: genel kısayol, tarih ve klasör filtresi, akıllı arama (numara ve tarihleri farklı yazılsa da bulma).

Sonraya kaldı: eski .doc ve .xls, e-posta dosyaları, e-Yazışma Paketi (.eyp), resim dosyaları, dava klasörüne göre gruplama.

Taranmış PDF'ler yalnızca dosya adıyla bulunur ve program bunu açıkça gösterir.

## Kararlar

| Konu | Karar |
| --- | --- |
| Tam ifade araması | MVP'de |
| Lisans | MIT |
| Ad | Fosfor; repo `fosfor-app`. Marka tescili alınmayacak |
| Sonuç görünümü | Dosya listesi; her belge bir dava klasörüne bağlı değil |
| Uygulama kimliği | `com.tunadev.fosfor` (alan adı alınmaz) |
| Görünüm | Windows yerel uygulaması tarzı |

## Open source

Repo: https://github.com/eyptunahnunl/fosfor-app. Geliştirme herkese açık yürür: iş issue'da tanımlanır, değişiklik PR ile `main` dalına girer, CI üç platformda denetler. Ayrıntı `CONTRIBUTING.md` içinde.

Buzee (github.com/gsidhu/buzee-tauri) yalnızca referanstır. Kod kopyalanırsa MIT telif ve lisans metni eklenir.

## Riskler

| Risk | Önlem |
| --- | --- |
| Belgelerin çoğu taranmışsa arama yetersiz kalır | İlk kullanıcıda yaklaşık 200 belge okunamadı; OCR 1.0.0 kapsamına alındı (Tesseract) |
| UDF yapısı beklenenden farklı | UDF okuyucudan önce uydurma içerikli örnek dosya al |
| pdfium'u üç platforma paketlemek | Derleme hattına erken ekle |
| Dizin dosyası belge metnini içerir | Kullanıcı klasöründe tut, disk şifrelemesi öner |
