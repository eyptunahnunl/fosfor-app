# Test belgeleri

Buradaki bütün içerik uydurmadır; gerçek kişi, kurum veya dava bilgisi yoktur. Gerçek belge eklemeyin.

Belgeler `uret.py` ile üretilir (yalnızca Python 3 gerekir):

```sh
python3 src-tauri/tests/fixtures/uret.py
```

Belgeleri elle değiştirmeyin. Betiği değiştirirseniz aşağıdaki beklenen metinleri de güncelleyin.

| Dosya | İçerik | Beklenen sonuç |
| --- | --- | --- |
| `sozlesme.docx` | Türkçe harfler, ekli kelimeler | 3 paragraf |
| `tablo.docx` | Paragraflar ve 3×2 tablo | 9 paragraf |
| `bozuk.docx` | `sozlesme.docx` dosyasının ilk yarısı; zip olarak açılamaz | Okunamaz: `corrupt` |
| `sunum.pptx` | Üç slayt: not, tablo, iç içe grup, SmartArt, gizli slayt; dosya adları sunum sırasından farklı | 11 parça |
| `bozuk.pptx` | `sunum.pptx` dosyasının ilk yarısı | Okunamaz: `corrupt` |
| `odemeler.xlsx` | İki sayfa (ikincisi gizli): ortak, zengin ve satır içi metin, sayı, formül, hata değeri | 4 satır |
| `bozuk.xlsx` | `odemeler.xlsx` dosyasının ilk 1000 baytı | Okunamaz: `corrupt` |
| `iki-sayfa.pdf` | Metinli, iki sayfa | 2 sayfa |
| `zor-duzen.pdf` | Satır sonunda tireyle bölünmüş kelime, boş 2. sayfa, sol alt köşesi (0, 0) olmayan sayfalar | Metinli 2 sayfa: 1 ve 3 |
| `taranmis.pdf` | Tek sayfa, yalnızca görüntü; görüntüde "TARAMA" yazar | Okunamaz: `no_text` |
| `parolali.pdf` | Açılış parolası `fosfor-test` (128 bit RC4) | Parolasız açılamaz: `encrypted` |
| `notlar.txt` | Windows-1254, CRLF; iki satıra bölünmüş cümle | 3 parça |
| `giderler.csv` | Windows-1254, noktalı virgül, ondalık virgül, tırnaklı alan | 3 satır |
| `dilekce.udf` | Zip içinde `content.xml` | 3 paragraf |

Nedenler `docs/ARCHITECTURE.md` içindeki `UnreadableFile.reason` değerleridir.

## Taranmış belgeler (`ocr/`)

`ocr/metin.txt` içindeki uydurma metnin, basılıp taranmış gibi bozulmuş hâlleri. Yalnızca görüntü içerirler. `ocr/tara.py` ile üretilir (Pillow gerekir).

| Dosya | İçerik |
| --- | --- |
| `temiz.pdf` | 300 dpi, siyah beyaz |
| `egik.pdf` | 200 dpi, 1,5 derece eğik, bulanık, gürültülü, JPEG |
| `dusuk.pdf` | 110 dpi, gürültülü, JPEG |
| `karma.pdf` | 1. sayfa 4 derece eğik tarama, 2. metin, 3. boş, 4. yan yatmış tarama |
| `resim.pdf` | Yazı içermeyen, fotoğrafa benzeyen sayfa |

## Beklenen metinler

Paragraf ve sayfa numaraları 1'den başlar.

### `sozlesme.docx`

1. `ÖRNEK KİRA SÖZLEŞMESİ`
2. `Kira Sözleşmesi uyarınca kiraya verenin alacağı her ayın başında ödenir.`
3. `Iğdır'daki ılık bahçe için güvence bedeli & şartlar ayrıca düzenlenmiştir.`

2. paragraftaki "Sözleşmesi" dosyada iki ayrı `<w:r>` içindedir (`Sözleş` + `mesi`); Word de kelimeleri böyle bölebilir. Okuyucu araya boşluk koymamalıdır. 3. paragraftaki `&` XML'de `&amp;` olarak durur.

### `tablo.docx`

Tablo hücrelerindeki paragraflar da belge sırasıyla sayılır.

1. `Ödeme planı aşağıdaki tablodadır.`
2. `Açıklama`
3. `Tutar`
4. `Birinci taksit`
5. `1.500 TL`
6. `İkinci taksit`
7. `2.750 TL`
8. `Gecikme hâlinde borçluya ihtar gönderilir.`
9. `Taraflar bu planı kabul etmiştir.`

### `sunum.pptx`

- Slayt 1 (`slide3.xml`): `ÖRNEK DAVA SUNUMU`, `Kira Sözleşmesi uyarınca alacak doğmuştur.` Notu: `Duruşmada önce bilirkişi raporunu göster.`
- Slayt 2 (`slide1.xml`): tablo `Kalem`, `Tutar`, `Kira & aidat`, `1.500 TL`; grup içinde `Gruplanmış kutuda tahliye tarihi`; SmartArt `Arabuluculuk`, `İstinaf`
- Slayt 3 (`slide2.xml`, gizli): `Gizli slaytta uzlaşma teklifi`

Not sayfasındaki slayt numarası alanı (`9`) sonuçta yer almaz. Dosya en küçük yapıdadır; ana slayt ve tema içermediği için PowerPoint'te açılması beklenmez.

### `odemeler.xlsx`

- `Ödemeler` (`sheet2.xml`), satır 1: `Borçlu | Tutar | Açıklama`
- Satır 2: `Örnek Ticaret | 1500.5 | Kira Sözleşmesi`; "Sözleşmesi" iki biçimli parçadır, sondaki DOĞRU değeri alınmaz
- Satır 3: yalnızca `#N/A`; sonuçta yer almaz
- Satır 42: `Toplam | 4.6 | gecikmiş alacak`; sayı dosyada `4.5999999999999996`, son iki hücre formüldür
- `Arşiv & Eski` (`sheet1.xml`, gizli), satır 1: `Esas no | 2026114`

### `iki-sayfa.pdf`

Sayfa 1:

```text
ÖRNEK BİLİRKİŞİ RAPORU
Birinci sayfada kiracının borcu incelenmiştir.
```

Sayfa 2:

```text
SONUÇ
İkinci sayfada işçilik alacağı hesaplanmıştır.
Ağaç, çığ, ölçü ve IŞIK.
```

PDF kütüphanesi satır sonunu `\r\n` verebilir; testte satır satır karşılaştırın.

### `zor-duzen.pdf`

- Sayfa 1: `Kiracının alacağı ödenir.` (dosyada `alaca-` ve `ğı` ayrı satırlardadır)
- Sayfa 2: boş; sonuçta yer almaz
- Sayfa 3: `Üçüncü sayfa.`

### `parolali.pdf`

Parolayla açılırsa: `Bu metin parola olmadan okunamaz.`

### `notlar.txt`

- Satır 1: `GÖRÜŞME NOTLARI`
- Satır 3: `Karşı taraf uzlaşmaya yakın; bilirkişi raporu dosyaya girince yeniden görüşülecek.` (3. ve 4. satır)
- Satır 5: `Işık Hanım'a ulaşılacak.`

### `giderler.csv`

- Satır 1: `Kalem | Tutar | Açıklama`
- Satır 2: `Kira | 1.500,00 | Kira sözleşmesi uyarınca`
- Satır 3: `Kırtasiye | 320,50 | Şubat; iki klasör`

### `dilekce.udf`

1. `ÖRNEK DİLEKÇE`
2. `Davacının alacağı, taraflar arasındaki hizmet sözleşmesinden doğmuştur.`
3. `Faiz < %10 & masraflar dâhil değildir.`

**Okuyucu gerçek UYAP editörü çıktısıyla denenmedi.** Bu dosya herkese açık bilgiye göre üretildi. Açık kaynak UDF araçları (UDF-Toolkit, udfpdf, udf-tools) şunlarda uyuşuyor: UDF, içinde `content.xml` bulunan bir zip'tir; metnin tamamı tek bir CDATA bloğundadır ve üst bilgi, gövde, tablo ve alt bilgi paragrafları bu metne `startOffset` ve `length` ile bakar. Konumların birimi kesin değil: araçlar karakter (kod noktası) sayıyor, UYAP editörü Java olduğu için okuyucu UTF-16 birimi sayıyor. İkisi yalnızca emoji gibi karakterlerde ayrılır. Gerçek bir örnek bulununca yeniden bakılmalıdır.
