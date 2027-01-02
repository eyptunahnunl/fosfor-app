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
- [ ] Yeni tasarım: Sade Sayfa (#67)
- [ ] Son aramalar, son açılan belgeler, dizin özeti komutları (#68)

OCR
- [ ] Tesseract'ı üç platformda paketle, taranmış PDF sayfasını oku (#66)
- [ ] Taranmış belgeleri arka planda oku ve dizine yaz (#70)
- [ ] Arayüzde OCR ilerlemesi ve "taramadan okundu" işareti (#71)

Belge biçimleri
- [ ] Desteklenmeyen dosyaları uzantıya göre say (#54)
- [ ] Eşleşme konumunu genelleştir (#55)
- [ ] PowerPoint (#56)
- [ ] Excel (#57)
- [ ] Düz metin ve CSV (#58)
- [ ] RTF (#59)
- [ ] OpenDocument (#60)

Yayın
- [ ] 1.0.0'ı yayımla (#72)

Bitti: ilk kullanıcı 0.1.1'den güncelleyip taranmış belgelerinde de arama yapabiliyor.

## 8. 1.0.0 sonrası
- Eski Office biçimleri (#61), e-posta (#62), e-Yazışma Paketi (#63), resim dosyaları (#64)
- PDF'i ayrı süreçte okuma (#37), CSP (#38)
