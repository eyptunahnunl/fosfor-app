# Mimari

Akış: seçilen klasörler → tarayıcı → okuyucular → Türkçe sadeleştirme → SQLite FTS5 dizini → arayüz. Okunamayan dosyalar ayrı listeye yazılır.

Bu bir plandır; henüz yalnızca Tauri şablonu var.

| Parça | Seçim |
| --- | --- |
| .docx, .pptx, .xlsx | `zip` + `quick-xml` |
| PDF | `pdfium-render`; her platformun pdfium kütüphanesi pakete eklenir |
| UDF | zip içindeki XML (örnek dosyayla doğrulanacak) |
| .txt, .csv | kendi kodumuz; kitaplık yok |
| Taranmış sayfa | Tesseract 5 ve Türkçe dil verisi, ayrı süreç olarak; pakete eklenir |
| Dizin | `rusqlite` (bundled) + FTS5, WAL |
| Tarama | `walkdir` ile boyut ve tarih karşılaştırma, `notify` ile izleme |

## Okuyucular

```rust
trait Extractor {
    fn version(&self) -> u32;
    fn extract(&self, path: &Path) -> Result<Vec<Page>, ExtractError>;
}
```

Uzantıya göre seçilir. Yeni dosya türü yeni bir modüldür. Her okuyucunun sürüm numarası vardır; değişince yalnızca o tür yeniden dizinlenir. Okuyucu metni parçalara böler; her parça belgedeki yerini (`Place`) taşır: PDF'te sayfa, .docx ve UDF'de paragraf, .pptx'te slayt, .xlsx, .csv ve .txt'de satır; adlı bölüm yeni biçimler için hazırdır. Parçalar belge sırasıyla döner, aynı yer birden çok parçada geçebilir. Numaralar 1'den başlar; tablo hücrelerindeki paragraflar belge sırasıyla sayılır, boş paragraflar sayılmaz. Boş PDF sayfası atlanır ama numarası korunur.

Sunumda slayt numarası `presentation.xml` içindeki sıradır, dosya adındaki numara değildir; gizli slaytlar da okunur ve sayılır. Her paragraf ayrı parçadır. Konuşmacı notu `slideNotes` türüyle ayrılır ("Slayt 4, notlar"), çünkü eşleşme slaytta görünmez. Tablo, grup ve SmartArt metni okunur; grafik, yorum, alternatif metin, gömülü belge ve ana slayt okunmaz.

Tabloda (.xlsx, .xlsm) bir satır tek parçadır, hücreler ` | ` ile ayrılır: aynı satırdaki kelimeler birlikte görünür ve dizin hücre başına kayıt tutmaz. Sayfa adı ve sırası `workbook.xml`'den gelir; gizli sayfalar da okunur. Sayılar saklandığı gibi, Excel'in 15 basamağına yuvarlanarak yazılır; tarihler Excel'de sayı olduğu için tarih olarak aranamaz. Formül hesaplanmaz, saklı sonucu okunur. Yorum, metin kutusu, grafik, üst ve alt bilgi okunmaz. `.xltx` ve `.xlsb` desteklenmez.

Düz metin ve CSV (`plain.rs` ortak kısım):

- Kodlama: BOM varsa UTF-8 veya UTF-16; yoksa geçerli UTF-8, değilse Windows-1254. BOM'suz UTF-16 ve DOS kod sayfaları tanınmaz.
- NUL içeren veya karakterlerinin yirmide birinden fazlası denetim karakteri olan dosya metin değildir, `corrupt` olur. Boş dosya hata değildir, adıyla bulunur.
- .txt'de her dolu satır bir parçadır. En az 40 karakterlik satırdan sonra küçük harfle başlayan satır öncekinin devamı sayılır ve birleşir; parça ilk satırın numarasını taşır.
- CSV'de ayırıcı (sekme, noktalı virgül, virgül) ilk 64 KB'a bakılarak seçilir, `sep=;` satırı tanınır. Bir satırın alanları ` | ` ile tek parça olur. Numara Excel'deki satırdır: tırnak içindeki satır sonu sayılmaz.
- 8 KB'tan uzun satır, aynı numarayla birden çok parçaya bölünür.

pdfium iş parçacığı güvenli değildir: aynı anda tek PDF okunur. Kütüphane açılışta paketteki `pdfium/` klasöründen yüklenir; yüklenemezse PDF'ler `io` nedeniyle okunamayanlara düşer.

## OCR

Taranmış PDF sayfaları arka planda Tesseract ile okunur ve metinleri dizine normal sayfa gibi yazılır.

Kuyruk (`ocr_queue.rs`)

- Aday, metni çıkmayan ama boş da olmayan her PDF sayfasıdır; metinli belgenin içindeki taranmış ekler de okunur. Adaylar normal taramadan sonra ayrıca aranır; okuyucular OCR'ı bilmez.
- Kuyruk dizindedir (`ocr_files`, `ocr_pages`): program kapanınca kaldığı yerden sürer. Okunan belge, değişmedikçe yeniden okunmaz. `OCR_VERSION` artınca bütün taranmış belgeler yeniden okunur; eski metin yenisi gelene kadar aranır.
- OCR, tarama kuyruğunun en sonundaki iştir. Tarama veya klasör izleme işi gelince hemen bırakılır, o iş bitince sürer; yarım kalan sayfa yeniden okunur. Arama ayrı bağlantı kullandığı için beklemez.
- pdfium yalnızca tarama iş parçacığında çalışır. Tesseract süreçleri yan yanadır: çekirdek sayısının yarısı, en çok 2, düşük öncelikle.
- En yeni belge önce okunur. Diskte olmayan, değişmiş veya yalnızca bulutta duran dosya atlanır, sonraki taramadan sonra yeniden denenir.
- Sayfa çökerse veya 60 saniyede bitmezse atlanır, belge kalan sayfalarıyla dizine girer. Hiç sayfası okunmadan 5 hata veren belgeden vazgeçilir. Program bir belgeyi pdfium ile açarken iki kez üst üste kapandıysa belge bir daha denenmez.
- Hiç metin çıkmayan belge `ocr_failed` nedeniyle okunamayanlarda kalır. `no_text`, "taranmış, OCR sırası gelmedi" demektir.
- Tesseract pakette bulunamazsa program OCR'sız çalışır.

Sayfa okuma (`ocr.rs`, `straighten.rs`)

- pdfium sayfayı 300 dpi görüntüye çevirir; en çok 20 milyon nokta, büyük sayfada çözünürlük düşer. Görüntü ve metin boruyla aktarılır, diske yazılmaz.
- Eğiklik (±10 derece) ve sayfanın yan durduğu, satır toplamlarından bulunup düzeltilir. Tesseract'ın güveni düşükse öbür yönler (90, 180, 270 derece) denenir, en güvenilir sonuç alınır. Hiçbiri güvenilir değilse sayfada yazı yok sayılır: fotoğraftan çıkan anlamsız harfler dizine girmez.
- Tesseract'ın kendi yön bulma kipleri (OSD) kullanılmaz: eski motoru ve 10,6 MB ek veri ister.
- `scripts/tesseract-hazirla.mjs`, sürümü ve sağlama toplamı sabit kaynaktan `src-tauri/tesseract/` içine derler: tek dosya, ek kütüphane gerekmez, macOS'ta universal. `tauri dev`, `tauri build` ve `build.rs` betiği kendisi çalıştırır; ilk derleme birkaç dakika sürebilir.
- Dil verisi `tessdata_fast` deposundaki `tur` modelidir. Ağ erişimi yoktur, çalışırken bir şey indirilmez.

## Türkçe arama

- Dizine yazarken ve sorguda aynı sadeleştirme: İ, I, ı → i; ş → s; ğ → g; ü → u; ö → o; ç → c; â, î, û → a, i, u.
- Dikkat: Rust'ta `'İ'.to_lowercase()` iki karakter üretir. İ ve I küçültmeden önce elle eşlenir.
- Sadeleştirme karakter sayısını korur; vurgulama konumları özgün metne uyar. Önizleme özgün metinden gösterilir.
- Sorgu ön ek aramasıdır ve yumuşamayı kapsar (k→g, t→d, p→b): `alacak* OR alacag*`.
- Tırnak içindeki sorgu tam ifade aramasıdır.
- `"sozlesme"` yazınca `Sözleşmesi` bulunmalı.
- Terimlerin hepsi aynı dosyada geçmelidir, aynı sayfada olmaları gerekmez. Dosya adı da sayılır: bir terim metinde, öbürü adda olabilir.
- Sıra: önce metni eşleşenler (bm25 toplamı), sonra yalnızca adı eşleşenler; eşitlikte yeni değiştirilen önce.
- Kelimenin tamamı vurgulanır. Parça, eşleşmenin geçtiği cümledir; 300 karakterden uzunsa eşleşmenin çevresi alınır.

## Dizin ve tarama

- Şema sürümü `user_version` ile tutulur. Değişiklik, `index.rs` içindeki göç listesinin sonuna yeni adım olarak eklenir; yayımlanmış adım değiştirilmez. Dizin daha yeni bir sürümle yazılmışsa dokunulmaz, hata verilir.
- Tablolar: `folders`, `files`, `pages` (özgün metin ve yeri; `position` belge sırası, PDF'te sayfa numarası, `kind`, `number` ve `name` gösterilen yerdir); `pages_fts` ve `names_fts` (sadeleştirilmiş metin ve dosya adının kelime dizini); `recent_searches`, `recent_files`, `last_scan` (başlangıç ekranı); `ocr_files`, `ocr_pages`, `ocr_settings` (OCR kuyruğu); `unsupported` (okunmayan belgelerin klasör ve uzantı başına sayısı). FTS satırlarını silme tetikleyicileri temizler.
- Okunan dosya `reading` tablosunda işaretlenir, okuma bitince işaret silinir. Tarama başlarken işareti kalmış dosya, program onu okurken çökmüş demektir: `corrupt` olur ve değişmedikçe yeniden okunmaz. Normal kapanış işareti siler.
- Yeniden okunan dosyanın kimliği (`fileId`) değişmez. Okunamayan dosya da `files` içinde durur ve adıyla bulunur.
- Açılışta boyut ve değiştirilme tarihi karşılaştırılır; yalnızca yeni ve değişen dosyalar okunur.
- Erişilemeyen kök klasörün (örneğin çıkarılmış USB) kayıtları silinmez.
- Yalnızca bulutta duran dosya (Windows'ta `OFFLINE` veya `RECALL_ON_DATA_ACCESS` özniteliği, macOS'ta `SF_DATALESS` bayrağı) açılmaz, `online_only` diye kaydedilir; indirilince sonraki taramada okunur. Daha önce okunmuş ve değişmemiş dosyanın metni dizinde kalır.
- Dizin uygulamanın yerel veri klasöründe durur. Klasör macOS ve Linux'ta yalnızca kullanıcının kendisine açıktır (`0700`). Silinen metnin üstüne yazılır (`secure_delete`).
- Son aramalar (en çok 8) ve son açılan belgeler (en çok 8) yalnızca bu dizinde durur; günlüğe ve hata metnine yazılmaz. Aynı arama sadeleştirilmiş hâliyle bir kez tutulur; aranacak kelimesi olmayan veya 200 karakterden uzun sorgu yazılmaz. `clear_recent_searches` WAL dosyasını da boşaltır. Dizinden düşen belge son açılanlardan da düşer.
- Okunmayan belge türleri (`scan.rs` içindeki `UNSUPPORTED` listesi: `.doc`, `.xls`, `.msg`, resimler gibi) yalnızca uzantı ve adet olarak sayılır; dosya adı ve yolu saklanmaz. Taramanın atladıkları sayılmaz. Sayım tam taramada (görünür veya 15 dakikalık yedek) klasör başına yeniden hesaplanır; klasör izlemenin tek tek yol işleri onu değiştirmez. Erişilemeyen klasörün sayımı kalır, kaldırılan klasörünki silinir.
- Okuyucuların sınırı: açılmış XML en çok 100 MiB (sunumda bütün parçaların toplamı), PDF metni en çok 50 milyon karakter. Aşan dosya `corrupt` olur. Tablo farklıdır: akış hâlinde okunur ve sınırda (200.000 dolu satır, 5 milyon dolu hücre, 50 MB metin, 500 MiB açılmış XML) durur; o ana kadarki satırlar aranır, belge ayrıca işaretlenmez. Düz metnin ilk 5 MB'ı, CSV'nin ilk 10 MB'ı okunur; aynı şekilde kalanı aranmaz.

### Klasör izleme

- Ekli klasörler `notify` ile izlenir. Bildirimden yalnızca "bu yola bak" sonucu çıkarılır; dosyanın eklendiğine, değiştiğine veya silindiğine tarama diske bakarak karar verir. Taşıma, eski yolun silinmesi ve yeni yolun okunmasıdır.
- Bir yol, son bildiriminden 2 saniye sonra işlenir; art arda kayıtlar tek okumaya iner. İçine kopyalama süren klasör, kopyalama bitene kadar bekler.
- İzlemeden gelen işler taramayla aynı kuyruğa ve aynı iş parçacığına girer, aynı kurallarla işlenir. Kullanıcının başlattığı tarama öne geçer: süren sessiz iş bırakılır, tam tarama onu da kapsar.
- Yedek: 15 dakikada bir sessiz tam tarama yapılır. İşletim sisteminin bildirim kuyruğu taşarsa veya 10.000'den çok yol birikirse hemen yapılır.
- Klasörlerin erişilebilirliği 30 saniyede bir denetlenir; geri gelen klasör yeniden izlenir ve taranır. İzleme kurulamayan klasör (izin, ağ sürücüsü, Linux'ta inotify sınırı) yalnızca yedek taramayla güncellenir.

## Güncelleme

- `tauri-plugin-updater`; paketler ve `latest.json` GitHub Releases'te.
- Sürüm etiketi (`v0.2.0`) gönderilince GitHub Actions üç platformu derler, imzalar, yayımlar.
- Anahtar `npm run tauri signer generate` ile üretilir; derlemede `TAURI_SIGNING_PRIVATE_KEY` secret olarak verilir. Anahtar kaybolursa kurulu programlar güncellenemez.
- `endpoints` listesinde yalnızca GitHub adresi olur.

## Rust modülleri

| Modül | İş |
| --- | --- |
| `extract/` | `Extractor` arayüzü; `docx.rs`, `pptx.rs`, `xlsx.rs`, `pdf.rs`, `udf.rs`, `txt.rs`, `csv.rs`; `office.rs` docx, pptx ve xlsx'in ortak zip ve XML kodu; `plain.rs` .txt ve .csv'nin kodlama ve okuma kısmı |
| `ocr.rs` | Sayfa görüntüsünü Tesseract ile okuma |
| `ocr_queue.rs` | Taranmış sayfaları bulma, sırayla okuma, ilerleme |
| `straighten.rs` | Taranmış sayfanın yönünü ve eğikliğini düzeltme |
| `normalize.rs` | Türkçe sadeleştirme ve sorgu üretimi |
| `index.rs` | SQLite şeması, yazma, arama |
| `snippet.rs` | Eşleşen kelimelerin ve cümlelerin özgün metinde bulunması |
| `scan.rs` | Klasör tarama ve değişiklik karşılaştırma |
| `scanner.rs` | Tek iş kuyruğu: görünür tarama, sessiz işler, en sonda OCR, iptal, kapanış |
| `watcher.rs` | Klasör izleme: bildirimleri biriktirir, kuyruğa verir, yedek taramayı başlatır |
| `commands.rs` | Arayüze açılan Tauri komutları |

Uydurma test belgeleri `src-tauri/tests/fixtures/` içinde durur.

## Komut sözleşmesi

Arayüz Rust tarafını yalnızca bu komutlarla çağırır. Alan adları JSON'da camelCase'tir (`#[serde(rename_all = "camelCase")]`). Komutlar `Result<T, String>` döner; hata metni kullanıcıya gösterilebilir Türkçe bir cümledir.

Arayüz bu tipleri `src/api.ts` içinde tutar ve `invoke` çağrılarını yalnızca oradan yapar. Backend hazır olmayan komutlar için aynı dosyada uydurma veri dönen bir sahte katman kullanılır.

```ts
type DocKind = "docx" | "pdf" | "udf" | "pptx" | "xlsx" | "txt" | "csv"; // xlsx, .xlsm'i de kapsar

// start ve end, text içinde UTF-16 birimi cinsindendir; JS'te text.slice(start, end) eşleşmeyi verir.
interface Highlight { start: number; end: number }

// Cümlenin belgedeki yeri. Türkçe etiketi arayüz üretir ("Slayt 4", "Sayfa1, satır 42").
type Place =
  | { kind: "page" | "paragraph"; number: number }   // PDF | docx ve UDF
  | { kind: "slide" | "slideNotes"; number: number } // sunum: slayt | konuşmacı notu
  | { kind: "row"; sheet: string | null; number: number }    // tablo; CSV ve .txt'de sheet null'dır
  | { kind: "section"; name: string }                        // numarasıyla değil adıyla gösterilen bölüm
  | { kind: "none" };                                        // gösterilecek yer yok

interface Snippet {
  text: string;            // özgün metinden cümle
  highlights: Highlight[];
  place: Place;
  scanned: boolean;         // metin taramadan (OCR) okundu, harf hatası olabilir
}

interface SearchHit {
  fileId: number;
  path: string;
  name: string;
  kind: DocKind;
  modifiedMs: number;   // Unix zamanı, milisaniye
  matchCount: number;
  snippets: Snippet[];  // en fazla 3
  nameOnly: boolean;    // yalnızca dosya adı eşleşti (örneğin okunamayan dosya)
  scanned: boolean;     // en az bir sayfası taramadan (OCR) okundu
}

interface SearchResult {
  hits: SearchHit[];
  total: number;   // limit uygulanmadan önceki eşleşen dosya sayısı
  indexed: number; // dizindeki toplam dosya sayısı
}

interface Folder { id: number; path: string; available: boolean; fileCount: number }

interface ScanStatus {
  state: "idle" | "scanning";
  done: number;
  total: number;
  unreadable: number;
}

interface UnreadableFile {
  fileId: number; // open_file ile açılır
  path: string;
  name: string;
  reason: "encrypted" | "corrupt" | "no_text" | "io" | "online_only" | "ocr_failed";
}

interface OcrStatus {
  // reading: sayfalar okunuyor. idle: okunacak sayfa yok ya da sıra henüz gelmedi.
  // unavailable: Tesseract bulunamadı.
  state: "idle" | "reading" | "paused" | "unavailable";
  filesDone: number;    // taranmış sayfası olan ve bütün sayfaları denenmiş belgeler
  filesWaiting: number;
  pagesDone: number;
  pagesWaiting: number;
}

interface RecentSearch {
  query: string;
  total: number; // arandığında bulunan belge sayısı
}

interface RecentFile {
  fileId: number; // open_file ile açılır
  path: string;
  name: string;
  kind: DocKind;
  openedMs: number;
}

interface IndexSummary {
  indexed: number;    // okunamayanlar dahil bütün dosyalar
  unreadable: number;
  lastScanMs: number | null;
}

interface UnsupportedCount {
  extension: string; // noktasız, küçük harf: "doc"
  count: number;
}
```

| Komut | Parametre | Dönüş |
| --- | --- | --- |
| `search` | `query: string, kind: DocKind \| null, limit: number` | `SearchResult` |
| `preview` | `fileId: number, query: string` | `Snippet[]` (belgedeki tüm eşleşmeler, en fazla 500 parça) |
| `open_file` | `fileId: number` | `void` |
| `list_folders` | | `Folder[]` |
| `add_folder` | `path: string` | `Folder` |
| `remove_folder` | `id: number` | `void` |
| `scan_start` | | `void` |
| `scan_status` | | `ScanStatus` |
| `list_unreadable` | | `UnreadableFile[]` |
| `ocr_status` | | `OcrStatus` |
| `ocr_pause` | | `void` |
| `ocr_resume` | | `void` |
| `recent_searches` | | `RecentSearch[]` (en yeni başta) |
| `add_recent_search` | `query: string, total: number` | `void` |
| `clear_recent_searches` | | `void` |
| `recent_files` | | `RecentFile[]` (en son açılan başta) |
| `index_summary` | | `IndexSummary` |
| `unsupported_summary` | | `UnsupportedCount[]` (çoktan aza) |

`kind` doluysa yalnızca o türde aranır; süzme `limit` uygulanmadan önce yapılır. `hits` en iyi eşleşme başta olacak şekilde sıralı gelir; arayüz sırayı değiştirmez. Boş sorgu arayüzden gönderilmez.

`open_file` başarılı açılışı "son açılanlar"a yazar. `lastScanMs` son tamamlanan **tam** taramanın (görünür tarama veya 15 dakikalık yedek) bitiş zamanıdır; klasör izlemenin tek tek yollara bakan sessiz işleri ve yarıda kesilen taramalar onu değiştirmez. Arayüz bir sorguyu, sonuçlara 3 saniye bakılınca veya bir sonuçla ilgilenilince (seçme, açma, klasörde gösterme) `add_recent_search` ile kaydeder.

"Klasörde göster" bir Rust komutu değildir; arayüz `tauri-plugin-opener` eklentisinin `revealItemInDir` çağrısını `src/api.ts` üzerinden kullanır.

Tarama sürerken Rust `scan-progress` olayını `ScanStatus` yüküyle yayar. Klasör seçme penceresi `tauri-plugin-dialog`, güncelleme `tauri-plugin-updater`, yeniden başlatma `tauri-plugin-process` ile arayüzden çağrılır.

Dizindeki dosyalar değişince (ekleme, güncelleme, silme, klasör kaldırma) Rust yüksüz `index-changed` olayını yayar. Sık değişimde en çok saniyede bir yayılır; son değişiklik her zaman bildirilir. Tarama sürerken de gelir. Arayüz bu olayda açık aramayı ve listeleri yenileyebilir.

Klasör izlemeden gelen işler ve 15 dakikalık yedek tarama sessizdir: durum `idle` kalır, ilerleme yayılmaz. Bu işler okunamayan dosya sayısını değiştirirse `idle` yüklü tek bir `scan-progress` yayılır. `scanning` yalnızca açılıştaki ve `scan_start` ile başlatılan taramada görülür.

OCR ilerledikçe Rust `ocr-progress` olayını `OcrStatus` yüküyle yayar: başlarken, sürerken en çok saniyede bir, biterken ve duraklatma ile sürdürmede. Sayılar dizindeki bütün taranmış belgeleri kapsar, program yeniden açılınca sıfırlanmaz. OCR sürerken `ScanStatus.state` `idle` kalır; okunan belge okunamayanlardan çıkınca `idle` yüklü `scan-progress` yayılır. `index-changed` sayfa başına değil, belge bitince yayılır.

`ocr_pause` süren sayfaları yarıda bırakır ve program yeniden açılınca da geçerli kalır; `ocr_resume` kaldığı yerden sürdürür.

`scan_start` hemen döner ve tarama arka planda sürer; dönmeden önce durum `scanning` olur, tarama bitince `idle` yüklü bir `scan-progress` yayılır. Tarama sürerken yeniden çağrılırsa hata vermez; bu sırada eklenen klasör de taranır. Arayüz klasör ekledikten sonra `scan_start` çağırır. Ekli klasör varsa program açılışında tarama kendiliğinden başlar.

`add_folder` var olmayan yolu, zaten ekli klasörü ve ekli bir klasörün içindeki veya onu kapsayan klasörü Türkçe hatayla reddeder. `remove_folder` süren taramayı durdurur, kayıtları siler, sonra taramayı yeniden başlatır; tarama yoksa güncel `unreadable` sayısını `idle` yüklü bir `scan-progress` ile bildirir. `ScanStatus.unreadable` dizindeki okunamayan dosyaların sayısıdır; kesin değer tarama bitince gelir.
