# Tasarım: Sade Sayfa

Tasarımın asıl kaynağı koddur: renkler, ölçüler ve geçişler `src/App.css` içindedir. Bu dosya kararları ve kuralları anlatır.

Fikir: ekranda tek iş vardır, aramak. Pencere sakin bir zemin, içerik ortada tek sütun; yalnızca üzerinde çalışılan şey (arama kutusu, açık belge, ayar kartları) beyaz kâğıdın üstünde durur. Çizgi ve çerçeve yerine boşluk kullanılır.

## Renkler

Renkler `:root` değişkenleridir; koyu tema yalnızca bu değerleri değiştirir. Bileşenlerde sabit renk yazılmaz (logo ayrıktır).

| Değişken | Açık | Koyu | Kullanım |
| --- | --- | --- | --- |
| `--mist` | `#e9eff3` | `#151d24` | pencere zemini |
| `--sheet` | `#ffffff` | `#202b35` | kâğıt: kutu, açık belge, kart |
| `--ink` | `#1c2a35` | `#e3eaf0` | metin |
| `--soft` | `#526471` | `#a0b1be` | ikincil metin |
| `--blue` | `#1d5c80` | `#93c7e6` | eylem, bağlantı, odak çerçevesi |
| `--touch` | `#dbe6ed` | `#263440` | üzerine gelinen öğe, tema seçici |
| `--mark` | `#ffe285` | `#6b5616` | aranan kelime |
| `--word`, `--pdf`, `--udf`, `--pptx` | mavi, kiremit, mor, koyu sarı | açık tonları | tür simgesi |

Metin renkleri kendi zemininde en az 4,5:1, simgeler en az 3:1 karşıtlık verir. Yeni renk eklenirken iki temada da denetlenir.

Tema Ayarlar'dan seçilir: Açık (varsayılan), Koyu, Sistemle aynı.

## Yazı

Wix Madefor Text (değişken, 400–800), `src/fonts/` içinde gömülü; internetten yüklenmez. Latin ve Latin Extended alt kümeleri Türkçe harfleri kapsar. Temel boyut 15 px; açılış sorusu ve ekran başlıkları 24–28 px; belgedeki cümleler 16 px.

## Yerleşim

- **Arama, başlangıç:** ortada büyük arama kutusu ve "Hangi kelimeyi arıyorsunuz?". Altında son aramalar, son açılan belgeler ve dizin özeti; hiç geçmiş yoksa üç arama ipucu. Verisi olmayan bölüm gösterilmez.
- **Arama, sonuçlar:** kutu yukarı kayar. Sonuçlar tek sütundur; seçilen belge listede olduğu yerde açılır, cümleler ve eylemler orada görünür. Ayrı önizleme paneli ve tür süzgeci yoktur.
- **Alıntı kopyalama:** **Kopyala** ve **Paragrafı kopyala** cümlenin konum satırında durur ve yalnızca üzerinde durulan cümlede görünür: önce ilk cümle, sonra farenin veya Tab odağının geldiği cümle. Paragraf tek cümleyse ve PDF'te ikinci düğme yoktur. Onay ve hata aynı satırda yazar; onay 2,5 saniye kalır, taramadan okunan belgede "aslıyla karşılaştırın" uyarısıyla 6 saniye. Kopyalanan metin düz ve tek satırdır: `“Cümle.” (Cevap dilekçesi.pdf, s. 2)`. Paragraf numarası ve dosya yolu yazılmaz.
- **Ayarlar** sağ üstteki tek simgedir. **Okunamayanlar**'a dizin özetinden, sonuçsuz aramadan veya Ayarlar'dan gidilir; dosyalar nedenine göre, ne yapılabileceğiyle birlikte gruplanır.
- En küçük pencere 900 × 560'tır. İçerik sütunu en çok 720 px'tir.
- Yeni sürüm, sonuçların üstünü örtmemek için yalnızca başlangıç görünümünde duyurulur.

## Geçişler

- Kısa ve hafiftir: 160–300 ms, `--ease`. Yalnızca `opacity` ve `transform` canlandırılır.
- Geçiş, ne olduğunu anlatmak içindir: kutunun yukarı kayması, açılan belge, yer değiştiren satırlar.
- Arka planda yenilenen liste zıplamaz ve yanıp sönmez; kaydırılmışsa görünen satır yerinde kalır.
- `prefers-reduced-motion` açıkken hiçbir şey hareket etmez.

## Erişilebilirlik

- Her şey klavyeyle yapılır: ↑ ↓ ve Enter sonuçlarda, Esc aramayı temizler veya geri döner, Ctrl+F / ⌘F arama kutusuna gider, metin seçili değilken Ctrl+C / ⌘C üzerinde durulan cümleyi kopyalar.
- Odak her zaman görünür (`:focus-visible`).
- Yalnızca simge taşıyan düğmenin adı vardır (`aria-label`). Simgeler süslemedir.
- Belge metni her zaman düz metin olarak basılır (`Marked.tsx`).

`design/logo.svg` uygulama simgesi üretmek içindir.
