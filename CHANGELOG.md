# Değişiklik günlüğü

Biçim [Keep a Changelog](https://keepachangelog.com/tr-TR/1.1.0/), sürümler [Semantic Versioning](https://semver.org/lang/tr/) düzenini izler.

## [Yayımlanmadı]

### Eklendi

- Excel (.xlsx, .xlsm) tablolarında arama: metinler, sayılar, formül sonuçları ve gizli sayfalar; sonuçta sayfa adı ve satır numarası görünür. Tarih hücreleri tarihle aranamaz; çok büyük tablonun ilk 200.000 dolu satırı aranır
- PowerPoint (.pptx) sunumlarında arama: slaytlar, tablolar, SmartArt, gizli slaytlar ve konuşmacı notları; sonuçta slayt numarası görünür
- Taranmış PDF belgeleri artık aranabiliyor: program yazıları arka planda, bu bilgisayarda okur; hiçbir belge internete gönderilmez. Okuma siz programı kullanırken yavaş yavaş ilerler, programı kapatıp açınca kaldığı yerden sürer. Eğik, yan veya ters taranmış sayfalar da okunur
- Düz metin (.txt) ve CSV dosyalarında arama; sonuçta satır numarası görünür. Eski Windows programlarının kaydettiği Türkçe harfler de doğru okunur. Çok büyük dosyanın yalnızca başı aranır (.txt için ilk 5 MB, CSV için ilk 10 MB)
- Ayarlar'da, klasörlerinizde olup henüz içinde arama yapılamayan dosyaların (.doc, .xls, .msg gibi) türüne göre sayısı gösterilir
- Başlangıç ekranında son aramalar, son açtığınız belgeler ve kaç belgenin aramaya hazır olduğu görünür; son aramalar yalnızca bu bilgisayarda durur ve tek düğmeyle silinir
- Program açıkken eklenen, değişen, silinen ve taşınan belgeler birkaç saniye içinde aramaya kendiliğinden yansır; yeniden taramak gerekmez

### Değişti

- Yeni, sade görünüm: ortada büyük bir arama kutusu; seçtiğiniz belge listede olduğu yerde açılır ve kelimenin geçtiği cümleleri gösterir
- Açık, koyu veya sistemle aynı görünüm Ayarlar'dan seçilebilir
- Dosya türü süzgeci kaldırıldı; okunamayan belgeler artık Ayarlar'dan ve sonuçsuz aramanın altından açılıyor, nedenine göre gruplanmış olarak ve ne yapabileceğinizle birlikte gösteriliyor
- Belgeler değişince açık arama, okunamayan dosyalar ve klasör sayıları kendiliğinden yenilenir; seçili sonuç ve kaydırma konumu korunur
- Pencere yeniden öne gelince klasörler yeniden taranır (en çok dakikada bir)

## [0.1.1] - 2027-01-02

### Düzeltildi

- Uygulama ve kurulum dosyası simgesi olarak Tauri şablon simgesi yerine Fosfor logosu kullanılıyor

## [0.1.0] - 2027-01-01

İlk sürüm.

### Eklendi

- Word (.docx), metinli PDF ve UDF belgelerinin içinde ve dosya adlarında arama
- Türkçe harf yazmadan arama (`sozlesme` → `Sözleşmesi`), kelimenin başından eşleştirme, tırnakla aynen ifade arama
- Kelimenin geçtiği cümleleri işaretleyerek gösteren önizleme; PDF'te sayfa, Word ve UDF'de paragraf numarası
- Belgeyi açma ve klasöründe gösterme, dosya türüne göre süzme, klavyeyle kullanım
- İlk açılışta klasör seçimi, tarama ilerlemesi ve sonradan yeniden tarama
- Okunamayan dosyaların nedeniyle birlikte ayrı listesi
- Program içinden güncelleme
- Windows, macOS ve Linux paketleri
- Her açılışta yalnızca yeni ve değişen dosyaların okunması
- Yalnızca bulutta duran OneDrive ve iCloud dosyaları indirilmez; okunamayanlar listesinde gösterilir

### Güvenlik

- Kaldırılan klasördeki belgelerin metni arama dizini dosyasından da temizlenir; dizin klasörü macOS ve Linux'ta öbür kullanıcılara kapalıdır
- Programın kapanmasına yol açan belge sonraki açılışta atlanır ve okunamayanlar listesine girer; program aynı belgede yeniden kapanmaz
- Aşırı miktarda metin üreten PDF'ler okunmaz; beklenmeyen hatalarda günlüğe belge içeriği yazılmaz

### Bilinen sınırlar

- Taranmış belgelerdeki yazı okunmaz (OCR yok); bu dosyalar yalnızca adıyla bulunur.
- Eski Word biçimi (.doc) desteklenmez.
- Yalnızca bulutta duran OneDrive ve iCloud dosyaları indirilmez; bilgisayara indirilene kadar yalnızca adıyla bulunur.
- Word belgelerinde üst bilgi, alt bilgi ve dipnotlar aranmaz.
- UDF okuma gerçek bir UYAP dosyasıyla doğrulanmadı.
- Paketler Microsoft ve Apple sertifikasıyla imzalı değil; ilk açılışta uyarı çıkar.
