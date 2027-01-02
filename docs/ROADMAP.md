# Yol haritası

Güncelleme 1. aşamada kurulur; böylece ilk teslim edilen sürüm sonradan güncellenebilir. Her aşama "Bitti" koşulu sağlanınca kapanır.

## 0. Hazırlık
- [x] Ad kontrolü: GitHub ve marka
- [x] MIT lisansıyla herkese açık repoyu aç
- [x] Uydurma test belgeleri hazırla (docx, metinli PDF, taranmış PDF, UDF)

Bitti: repo açık, test klasörü içinde.

## 1. İskelet ve güncelleme
- [x] Rust ve Node kur, boş Tauri projesi oluştur
- [x] İmza anahtarını üret ve yedekle
- [x] GitHub Actions ile üç platformda derleme
- [x] Güncelleme butonunu boş programda çalıştır

Bitti: kurulu 0.0.1, butonla 0.0.2'ye geçiyor.

## 2. Belge okuma
- [x] `Extractor` arayüzü ve docx okuyucu
- [x] PDF okuyucu, sayfa numarasıyla
- [x] UDF okuyucu

Bitti: test belgelerinin metni doğru çıkıyor.

## 3. Dizin ve arama
- [x] SQLite şeması ve sürüm numarası
- [x] Türkçe sadeleştirme ve birim testleri
- [x] Ön ek araması, tırnakla tam ifade, eşleşen cümle

Bitti: "sozlesme" yazınca "Sözleşmesi" bulunuyor.

## 4. Arayüz
- [x] Arama, liste, önizleme
- [x] İlk açılış, ayarlar, okunamayanlar ekranları

Bitti: tasarımdaki akış gerçek dosyalarla çalışıyor.

## 5. Tarama
- [x] İlk tarama arka planda, ilerleme göstergesiyle
- [x] Yalnızca değişen dosyaları yeniden okuma
- [x] Bozuk ve şifreli dosyada programın çökmemesi

Bitti: gerçek klasörlerde baştan sona taranıyor.

## 6. İlk sürüm
- [x] 0.1.0'ı yayımla, ilk kullanıcının bilgisayarına kur
- [ ] Bir hafta kullansın, istekleri issue olarak yaz

Bitti: ilk geri bildirim listesi çıktı.

## 7. 1.0.0

Karar: 1.0.0 çıkana kadar ara sürüm yayımlanmaz. İşler `main` dalında birikir, hepsi bitince tek sürüm çıkar. GitHub'da `1.0.0` kilometre taşı bu listeyi izler.

Klasör izleme
- [x] Program açıkken değişen belgeler kendiliğinden dizine girer (#47)

Arayüz
- [x] Yeni tasarım: Sade Sayfa (#67)
- [x] Son aramalar, son açılan belgeler, dizin özeti komutları (#68)

OCR
- [x] Tesseract'ı üç platformda paketle, taranmış PDF sayfasını oku (#66)
- [x] Taranmış belgeleri arka planda oku ve dizine yaz (#70)
- [ ] Arayüzde OCR ilerlemesi ve "taramadan okundu" işareti (#71)

Belge biçimleri
- [x] Desteklenmeyen dosyaları uzantıya göre say (#54)
- [x] Eşleşme konumunu genelleştir (#55)
- [x] PowerPoint (#56)
- [x] Excel (#57)
- [ ] Düz metin ve CSV (#58)
- [ ] RTF (#59)
- [ ] OpenDocument (#60)

Alıntı kopyalama
- [ ] Parçaya kesilmemiş cümleyi ve paragrafı ekle (#79)
- [ ] Cümleyi veya paragrafı kaynağıyla panoya kopyala (#80)

Yayın
- [ ] 1.0.0'ı yayımla (#72)

Bitti: ilk kullanıcı 0.1.1'den güncelleyip taranmış belgelerinde de arama yapabiliyor.

## 8. 1.0.0 sonrası

### 1.1.0

GitHub'da `1.1.0` kilometre taşı bu listeyi izler.

Akıllı arama (#89)
- [ ] Esas no, IBAN ve TC kimlik numarasını ayırıcı farkıyla bul (#90)
- [ ] Tarihleri farklı yazılsa da bul (#91)

Tarih ve klasör filtresi (#86)
- [ ] Aramaya klasör ve değiştirilme tarihi süzgeci (#87)
- [ ] Süzgeç arayüzü (#88)

Genel kısayol (#81)
- [ ] Sistem tepsisinde kalma ve tek örnek (#82)
- [ ] Her yerden tuş bileşimiyle arama penceresi (#83)
- [ ] Bilgisayar açılışında başlama (#84)
- [ ] Ayarlar'da arka plan, açılış ve kısayol seçenekleri (#85)

### Sürümü belli olmayanlar

- Eski Office biçimleri (#61), e-posta (#62), e-Yazışma Paketi (#63), resim dosyaları (#64)
- PDF'i ayrı süreçte okuma (#37), CSP (#38)
