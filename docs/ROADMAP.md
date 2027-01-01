# Yol haritası

Güncelleme 1. aşamada kurulur; böylece ilk teslim edilen sürüm sonradan güncellenebilir. Her aşama "Bitti" koşulu sağlanınca kapanır.

## 0. Hazırlık
- [ ] Ad kontrolü: GitHub ve marka
- [x] MIT lisansıyla herkese açık repoyu aç
- [x] Uydurma test belgeleri hazırla (docx, metinli PDF, taranmış PDF, UDF)

Bitti: repo açık, test klasörü içinde.

## 1. İskelet ve güncelleme
- [x] Rust ve Node kur, boş Tauri projesi oluştur
- [x] İmza anahtarını üret ve yedekle
- [x] GitHub Actions ile üç platformda derleme
- [ ] Güncelleme butonunu boş programda çalıştır

Bitti: kurulu 0.0.1, butonla 0.0.2'ye geçiyor.

## 2. Belge okuma
- [x] `Extractor` arayüzü ve docx okuyucu
- [x] PDF okuyucu, sayfa numarasıyla
- [ ] UDF okuyucu

Bitti: test belgelerinin metni doğru çıkıyor.

## 3. Dizin ve arama
- [ ] SQLite şeması ve sürüm numarası
- [x] Türkçe sadeleştirme ve birim testleri
- [ ] Ön ek araması, tırnakla tam ifade, eşleşen cümle

Bitti: "sozlesme" yazınca "Sözleşmesi" bulunuyor.

## 4. Arayüz
- [x] Arama, liste, önizleme
- [x] İlk açılış, ayarlar, okunamayanlar ekranları

Bitti: tasarımdaki akış gerçek dosyalarla çalışıyor.

## 5. Tarama
- [ ] İlk tarama arka planda, ilerleme göstergesiyle
- [ ] Yalnızca değişen dosyaları yeniden okuma
- [ ] Bozuk ve şifreli dosyada programın çökmemesi

Bitti: gerçek klasörlerde baştan sona taranıyor.

## 6. İlk sürüm
- [ ] 0.1.0'ı yayımla, ilk kullanıcının bilgisayarına kur
- [ ] Bir hafta kullansın, istekleri issue olarak yaz

Bitti: ilk geri bildirim listesi çıktı.
