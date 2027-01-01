# Değişiklik günlüğü

Biçim [Keep a Changelog](https://keepachangelog.com/tr-TR/1.1.0/), sürümler [Semantic Versioning](https://semver.org/lang/tr/) düzenini izler.

## [Yayımlanmadı]

### Eklendi

- Tauri 2, React ve TypeScript ile uygulama iskeleti
- Arama ekranı: sonuç listesi, dosya türü süzgeci, eşleşen cümleleri vurgulayan önizleme ve klavye ile kullanım
- İlk açılışta klasör seçimi ve tarama ilerlemesi, Ayarlar ekranı, okunamayan dosyalar listesi ve uygulama içinden güncelleme
- Belgelerin içinde ve adında Türkçe arama: ek almış kelimeleri bulur (`sozlesme` → `Sözleşmesi`), tırnak içindeki ifadeyi aynen arar, eşleşen cümleleri gösterir
- Seçilen klasörlerdeki Word, PDF ve UDF belgeleri arka planda taranır; program her açılışta yalnızca yeni ve değişen dosyaları okur
- Yalnızca bulutta duran OneDrive ve iCloud dosyaları indirilmez; okunamayanlar listesinde gösterilir

### Güvenlik

- Kaldırılan klasördeki belgelerin metni arama dizini dosyasından da temizlenir; dizin klasörü macOS ve Linux'ta öbür kullanıcılara kapalıdır
- Programın kapanmasına yol açan belge sonraki açılışta atlanır ve okunamayanlar listesine girer; program aynı belgede yeniden kapanmaz
- Aşırı miktarda metin üreten PDF'ler okunmaz; beklenmeyen hatalarda günlüğe belge içeriği yazılmaz
