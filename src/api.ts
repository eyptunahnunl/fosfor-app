// Rust tarafıyla tek temas noktası. Tipler docs/ARCHITECTURE.md "Komut sözleşmesi" ile aynıdır.
import { getVersion } from "@tauri-apps/api/app";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { desktopDir, documentDir, downloadDir } from "@tauri-apps/api/path";
import { open } from "@tauri-apps/plugin-dialog";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { relaunch } from "@tauri-apps/plugin-process";
import { check } from "@tauri-apps/plugin-updater";
import { percentOf } from "./text";

export type DocKind = "docx" | "pdf" | "udf" | "pptx";

// start ve end, text içinde UTF-16 birimi cinsindendir.
export interface Highlight {
  start: number;
  end: number;
}

// Cümlenin belgedeki yeri. Ekrandaki karşılığını text.ts içindeki placeLabel yazar.
export type Place =
  | { kind: "page" | "paragraph" | "slide" | "slideNotes"; number: number }
  | { kind: "row"; sheet: string | null; number: number } // CSV'de sheet null'dır
  | { kind: "section"; name: string }
  | { kind: "none" };

export interface Snippet {
  text: string;
  highlights: Highlight[];
  place: Place;
  scanned: boolean; // metin taramadan (OCR) okundu, harf hatası olabilir
}

// Yalnızca `preview` döndürür: kopyalanacak metinler. İkisi de tek satırdır.
export interface PreviewSnippet extends Snippet {
  sentence: string; // kesilmemiş cümle
  paragraphText: string | null; // yalnızca docx ve udf
}

export interface SearchHit {
  fileId: number;
  path: string;
  name: string;
  kind: DocKind;
  modifiedMs: number;
  matchCount: number;
  snippets: Snippet[];
  nameOnly: boolean;
}

export interface SearchResult {
  hits: SearchHit[];
  total: number; // limit uygulanmadan önceki eşleşen dosya sayısı
  indexed: number; // dizindeki toplam dosya sayısı
}

export interface Folder {
  id: number;
  path: string;
  available: boolean;
  fileCount: number;
}

export interface ScanStatus {
  state: "idle" | "scanning";
  done: number;
  total: number;
  unreadable: number;
}

export type UnreadableReason = "encrypted" | "corrupt" | "no_text" | "io" | "online_only";

export interface UnreadableFile {
  fileId: number;
  path: string;
  name: string;
  reason: UnreadableReason;
}

export interface DefaultFolder {
  name: string; // ekranda görünen Türkçe ad
  path: string;
}

export interface AvailableUpdate {
  version: string;
  // İndirir, kurar ve programı yeniden başlatır. percent boyut bilinmiyorsa null'dır.
  install(onProgress: (percent: number | null) => void): Promise<void>;
}

// Başlangıç görünümünün tipleri

export interface RecentSearch {
  query: string;
  total: number; // son aramada bulunan belge sayısı
}

export interface RecentFile {
  fileId: number;
  path: string;
  name: string;
  kind: DocKind;
  openedMs: number;
}

export interface IndexSummary {
  indexed: number; // adı veya içi aranabilen belge sayısı
  unreadable: number;
  lastScanMs: number | null;
}

export interface UnsupportedCount {
  extension: string; // noktasız, küçük harf
  count: number;
}

interface Commands {
  search(args: { query: string; kind: DocKind | null; limit: number }): Promise<SearchResult>;
  preview(args: { fileId: number; query: string }): Promise<PreviewSnippet[]>;
  open_file(args: { fileId: number }): Promise<void>;
  list_folders(): Promise<Folder[]>;
  add_folder(args: { path: string }): Promise<Folder>;
  remove_folder(args: { id: number }): Promise<void>;
  scan_start(): Promise<void>;
  scan_status(): Promise<ScanStatus>;
  list_unreadable(): Promise<UnreadableFile[]>;
  // Başlangıç ekranı; hataları homeData.ts yutar.
  recent_searches(): Promise<RecentSearch[]>;
  add_recent_search(args: RecentSearch): Promise<void>;
  clear_recent_searches(): Promise<void>;
  recent_files(): Promise<RecentFile[]>;
  index_summary(): Promise<IndexSummary>;
  unsupported_summary(): Promise<UnsupportedCount[]>;
}

// --- Sahte katman: uydurma veri. Gerçek dosya, kişi veya yol içermez. ---

interface FakeDoc {
  fileId: number;
  path: string;
  kind: DocKind;
  modifiedMs: number;
  parts: [number, string, string?][]; // [sayfa, paragraf veya slayt numarası, cümle, cümleden uzunsa paragraf]
  scanned?: boolean;
}

const day = (month: number, date: number) => Date.UTC(2026, month - 1, date, 9);

const FAKE_DOCS: FakeDoc[] = [
  {
    fileId: 1,
    path: "/home/ornek/Masaüstü/Davalar/2026-114/Dava dilekçesi, kıdem tazminatı.docx",
    kind: "docx",
    modifiedMs: day(12, 18),
    parts: [
      [4, "Müvekkilin iş sözleşmesi haklı bir neden gösterilmeden feshedilmiş, kıdem tazminatı ve ihbar tazminatı ödenmemiştir.", "Müvekkil, davalı işyerinde depo sorumlusu olarak çalışmıştır. Müvekkilin iş sözleşmesi haklı bir neden gösterilmeden feshedilmiş, kıdem tazminatı ve ihbar tazminatı ödenmemiştir. Son aya ait ücreti de eksik yatırılmıştır."],
      [9, "Hizmet süresi sekiz yılı aştığından hesaplanacak tazminatın son giydirilmiş brüt ücret üzerinden belirlenmesi gerekir."],
      [15, "Açıklanan nedenlerle tazminat alacağının fesih tarihinden itibaren işleyecek faiziyle birlikte tahsiline karar verilmesini talep ederiz."],
    ],
  },
  {
    fileId: 2,
    path: "/home/ornek/Masaüstü/Davalar/2026-114/Duruşma zaptı.udf",
    kind: "udf",
    modifiedMs: day(12, 11),
    parts: [[3, "Davacı vekili, kıdem tazminatı ve fazla mesai alacağı yönünden taleplerini tekrar ettiğini beyan etti."]],
  },
  {
    fileId: 3,
    path: "/home/ornek/Masaüstü/Davalar/2026-114/Bilirkişi raporu.pdf",
    kind: "pdf",
    modifiedMs: day(12, 2),
    parts: [
      [3, "Dosyaya sunulan ücret bordroları incelenmiş, tazminata esas ücret iki ayrı seçenek üzerinden hesaplanmıştır."],
      [5, "Davacının son brüt ücretine, süreklilik gösterdiği anlaşılan yemek ve yol yardımları ile yılda iki kez ödenen ikramiyenin bir aya düşen tutarı eklenmiş, böylece bulunan giydirilmiş brüt ücret tazminat hesabına esas alınmış, işyerinde geçen sürenin belirlenmesinde ise işe giriş bildirgesi, hizmet dökümü ve tarafların imzasını taşıyan izin formları birlikte değerlendirilmiştir."],
      [7, "Fazla mesai alacağı, tanık beyanları ve işyeri giriş kayıtları birlikte değerlendirilerek belirlenmiştir."],
    ],
  },
  {
    fileId: 4,
    path: "/home/ornek/Belgeler/Sözleşmeler/Kira sözleşmesi taslağı.docx",
    kind: "docx",
    modifiedMs: day(11, 24),
    parts: [
      [6, "Kiracı, sözleşmenin süresinden önce sona ermesi hâlinde kiralananı aldığı gibi teslim etmekle yükümlüdür."],
      [11, "Kiralananda oluşan zararlar için ödenecek tazminat depozitodan mahsup edilir."],
    ],
  },
  {
    fileId: 5,
    path: "/home/ornek/İndirilenler/Cevap dilekçesi.pdf",
    kind: "pdf",
    modifiedMs: day(10, 30),
    parts: [
      [2, "Davacının tazminat talebi zamanaşımına uğramıştır, öncelikle bu yönden reddi gerekir."],
      [4, "Taraflar arasındaki iş sözleşmesi karşılıklı anlaşma ile sona ermiştir."],
    ],
  },
  {
    fileId: 6,
    path: "/home/ornek/Masaüstü/Taramalar/Tazminat ödeme dekontu.pdf",
    kind: "pdf",
    modifiedMs: day(10, 21),
    parts: [], // taranmış PDF: yalnızca adı aranır
  },
  {
    fileId: 20,
    path: "/home/ornek/Masaüstü/Davalar/2026-121/Islah dilekçesi.docx",
    kind: "docx",
    modifiedMs: day(12, 28),
    parts: [
      [2, "Bilirkişi raporu doğrultusunda kıdem tazminatı talebimizi artırıyor, eksik harcı süresinde tamamlıyoruz.", "Bilirkişi raporu doğrultusunda kıdem tazminatı talebimizi artırıyor, eksik harcı süresinde tamamlıyoruz. Dava dilekçemizdeki öteki taleplerimiz aynen geçerlidir."],
      [5, "Artırılan tazminat miktarına fesih tarihinden itibaren en yüksek mevduat faizi uygulanmalıdır."],
    ],
  },
  {
    fileId: 21,
    path: "/home/ornek/Masaüstü/Davalar/2026-121/Gerekçeli karar.pdf",
    kind: "pdf",
    modifiedMs: day(12, 22),
    parts: [
      [2, "Davacının iş sözleşmesinin haklı neden olmaksızın feshedildiği tanık beyanlarıyla sabittir."],
      [4, "Toplanan delillere göre davacının kıdem ve ihbar tazminatına hak kazandığı sonucuna varılmıştır."],
      [5, "Manevi tazminat talebinin koşulları oluşmadığından bu kalemin reddine karar vermek gerekmiştir."],
      [6, "Hükmedilen tazminatın davalıdan alınarak davacıya verilmesine, fazlaya ilişkin talebin reddine karar verildi."],
      [7, "Kıdem tazminatına fesih tarihinden, ihbar tazminatına dava tarihinden itibaren faiz işletilecektir."],
      [9, "Tazminat hesabına ilişkin bilirkişi raporu denetime elverişli bulunmuştur."],
    ],
  },
  {
    fileId: 22,
    path: "/home/ornek/Masaüstü/Davalar/2026-098/İstinaf dilekçesi.udf",
    kind: "udf",
    modifiedMs: day(12, 15),
    parts: [
      [7, "İlk derece mahkemesi tazminat hesabında giydirilmiş ücreti değil çıplak ücreti esas almıştır.", "İlk derece mahkemesi tazminat hesabında giydirilmiş ücreti değil çıplak ücreti esas almıştır. Oysa yemek ve yol yardımının düzenli ödendiği bordrolarla sabittir."],
      [12, "Zamanaşımı itirazımız gerekçede tartışılmamış, karar bu yönüyle eksik incelemeye dayanmıştır."],
    ],
  },
  {
    fileId: 23,
    path: "/home/ornek/Masaüstü/Davalar/2026-098/Tanık listesi.udf",
    kind: "udf",
    modifiedMs: day(12, 9),
    parts: [
      [1, "Tanıklar, fazla mesai düzeni ve ücret ödemeleri konusunda dinletilecektir."],
    ],
  },
  {
    fileId: 24,
    path: "/home/ornek/Belgeler/Sözleşmeler/Belirsiz süreli iş sözleşmesi.docx",
    kind: "docx",
    modifiedMs: day(12, 4),
    parts: [
      [8, "Taraflardan her biri, kanunda yazılı bildirim sürelerine uyarak iş sözleşmesini feshedebilir."],
      [14, "Gizlilik yükümlülüğünün ihlali hâlinde işçi, doğan zararı tazminat olarak ödemeyi kabul eder."],
    ],
  },
  {
    fileId: 25,
    path: "/home/ornek/Belgeler/Sözleşmeler/Hizmet sözleşmesi ek protokol.docx",
    kind: "docx",
    modifiedMs: day(11, 19),
    parts: [
      [3, "İşbu protokol, asıl sözleşmenin ayrılmaz parçasıdır ve imza tarihinde yürürlüğe girer."],
    ],
  },
  {
    fileId: 26,
    path: "/home/ornek/Belgeler/İhtarnameler/Kira ihtarnamesi.udf",
    kind: "udf",
    modifiedMs: day(11, 12),
    parts: [
      [4, "Ödenmeyen kira bedellerinin otuz gün içinde yatırılmaması hâlinde sözleşme feshedilecek ve tahliye davası açılacaktır."],
      [6, "Gecikmeden doğan tazminat hakkımız saklıdır."],
    ],
  },
  {
    fileId: 27,
    path: "/home/ornek/Belgeler/İhtarnameler/Fesih bildirimi.docx",
    kind: "docx",
    modifiedMs: day(11, 6),
    parts: [
      [2, "İş sözleşmeniz, ekonomik nedenlerle bildirim süresinin sonunda feshedilmiştir."],
      [3, "Kıdem tazminatınız ve kullanılmamış yıllık izin ücretiniz son çalışma gününde ödenecektir."],
    ],
  },
  {
    fileId: 28,
    path: "/home/ornek/İndirilenler/Arabuluculuk son tutanağı.pdf",
    kind: "pdf",
    modifiedMs: day(11, 3),
    scanned: true,
    parts: [
      [1, "Taraflar kıdem tazminatı, ihbar tazminatı ve yıllık izin ücreti konusunda anlaşamamıştır."],
    ],
  },
  {
    fileId: 30,
    path: "/home/ornek/Belgeler/Sunumlar/İş hukuku eğitimi.pptx",
    kind: "pptx",
    modifiedMs: day(10, 20),
    parts: [
      [4, "Kıdem tazminatının koşulları"],
      [9, "Fazla mesai alacağında ispat yükü işçidedir."],
    ],
  },
  {
    fileId: 29,
    path: "/home/ornek/İndirilenler/Emsal karar özeti.pdf",
    kind: "pdf",
    modifiedMs: day(10, 14),
    parts: [
      [1, "İşçinin istifa dilekçesi baskı altında alınmışsa tazminat hakkı ortadan kalkmaz."],
      [2, "Zamanaşımı süresi, alacağın muaccel olduğu tarihten itibaren işlemeye başlar."],
      [3, "Tazminata esas ücretin belirlenmesinde süreklilik gösteren yan ödemeler dikkate alınır."],
    ],
  },
];

const FOLD: Record<string, string> = { ı: "i", ş: "s", ğ: "g", ü: "u", ö: "o", ç: "c", â: "a", î: "i", û: "u" };

// Karakter sayısını korur. Gerçek sadeleştirme Rust tarafındadır; bu yalnızca taklididir.
const fold = (s: string) =>
  s.replace(/[İI]/g, "i").toLowerCase().replace(/[ışğüöçâîû]/g, (c) => FOLD[c]);

const fileName = (path: string) => path.slice(path.lastIndexOf("/") + 1);

function findHighlights(text: string, words: string[]): Highlight[] {
  const found: Highlight[] = [];
  for (const match of fold(text).matchAll(/[a-z0-9]+/g)) {
    if (words.some((w) => match[0].startsWith(w))) {
      found.push({ start: match.index, end: match.index + match[0].length });
    }
  }
  return found;
}

const FAKE_PLACES = { docx: "paragraph", pdf: "page", udf: "paragraph", pptx: "slide" } as const;

// Rust gibi, 300 karakterden uzun cümleyi eşleşmenin çevresinden keser.
function shorten(sentence: string, match: number): string {
  if (sentence.length <= 300) return sentence;
  const start = Math.max(0, Math.min(match - 150, sentence.length - 300));
  const end = start + 300;
  return `${start > 0 ? "…" : ""}${sentence.slice(start, end)}${end < sentence.length ? "…" : ""}`;
}

function fakeSnippets(doc: FakeDoc, words: string[]): PreviewSnippet[] {
  return doc.parts
    .map(([number, sentence, paragraph]): PreviewSnippet => {
      const text = shorten(sentence, findHighlights(sentence, words)[0]?.start ?? 0);
      return {
        text,
        highlights: findHighlights(text, words),
        place: { kind: FAKE_PLACES[doc.kind], number },
        scanned: doc.scanned ?? false,
        sentence,
        paragraphText: FAKE_PLACES[doc.kind] === "paragraph" ? (paragraph ?? sentence) : null,
      };
    })
    .filter((s) => s.highlights.length > 0);
}

const queryWords = (query: string): string[] => fold(query).match(/[a-z0-9]+/g) ?? [];

// Tarayıcıda ilk açılışı görmek için adrese ?ilk, son arama ve belgelerin boş halini
// görmek için ?yeni, kopyalama hatasını görmek için ?panohata ekleyin.
const address = typeof location === "undefined" ? "" : location.search;
const firstRun = address.includes("ilk");
const noHistory = firstRun || address.includes("yeni");

let fakeFolders: Folder[] = firstRun
  ? []
  : [
      { id: 1, path: "/home/ornek/Masaüstü", available: true, fileCount: 9 },
      { id: 2, path: "/home/ornek/Belgeler", available: true, fileCount: 5 },
      { id: 3, path: "/home/ornek/İndirilenler", available: false, fileCount: 3 },
    ];
let nextFolderId = 4;

const fakeUnreadable: UnreadableFile[] = (
  [
    [6, "Masaüstü/Taramalar/Tazminat ödeme dekontu.pdf", "no_text"],
    [7, "Masaüstü/Davalar/2026-114/Vekaletname.pdf", "no_text"],
    [8, "İndirilenler/Banka hesap dökümü.pdf", "encrypted"],
    [9, "Belgeler/Sözleşmeler/Sözleşme eski sürüm.docx", "corrupt"],
    [10, "Belgeler/Arşiv/Eski tutanak.udf", "io"],
    [11, "Belgeler/Arşiv/Bulut dilekçesi.docx", "online_only"],
  ] as const
).map(([fileId, relative, reason]) => {
  const path = `/home/ornek/${relative}`;
  return { fileId, path, name: fileName(path), reason };
});

let fakeScan: ScanStatus = { state: "idle", done: 0, total: 0, unreadable: fakeUnreadable.length };
const scanListeners = new Set<(status: ScanStatus) => void>();

function setFakeScan(status: ScanStatus) {
  fakeScan = status;
  scanListeners.forEach((listener) => listener(status));
}

const HOUR = 3_600_000;

let fakeSearches: RecentSearch[] = noHistory
  ? []
  : [
      { query: "kıdem tazminatı", total: 6 },
      { query: "zamanaşımı", total: 3 },
      { query: '"haklı neden"', total: 2 },
      { query: "fazla mesai", total: 3 },
    ];

// [dosya, kaç saat önce açıldı]
const fakeOpened: [number, number][] = noHistory ? [] : [[21, 2], [1, 5], [26, 26], [22, 70]];
let fakeOpenedMs = fakeOpened.map(([fileId, hours]) => ({ fileId, openedMs: Date.now() - hours * HOUR }));

const indexListeners = new Set<() => void>();

// Sahte dizin değişikliği: listenin başına uydurma bir belge ekler ve olayı yayar.
// Tarayıcı konsolundan `fakeIndexChanged()` diye çağrılır.
export function fakeIndexChanged() {
  const fileId = 100 + FAKE_DOCS.length;
  FAKE_DOCS.unshift({
    fileId,
    path: `/home/ornek/Masaüstü/Yeni belge ${fileId}.docx`,
    kind: "docx",
    modifiedMs: day(12, 30),
    parts: [[1, "Yeni eklenen belgede de tazminat talebi yer alıyor."]],
  });
  indexListeners.forEach((listener) => listener());
}
if (typeof window !== "undefined" && !isTauri()) Object.assign(window, { fakeIndexChanged });

// Hata durumunu denemek için arama kutusuna "hata" yazın.
const fakeCommands: Commands = {
  async search({ query, kind, limit }) {
    const words = queryWords(query);
    if (words.includes("hata")) throw "Dizin okunamadı. Fosfor'u kapatıp yeniden açın.";
    const hits: SearchHit[] = [];
    for (const doc of FAKE_DOCS) {
      if (words.length === 0 || (kind !== null && doc.kind !== kind)) continue;
      const name = fileName(doc.path);
      const everything = [name, ...doc.parts.map(([, text]) => text)].join(" ");
      if (!words.every((w) => findHighlights(everything, [w]).length > 0)) continue;
      const snippets = fakeSnippets(doc, words);
      hits.push({
        fileId: doc.fileId,
        path: doc.path,
        name,
        kind: doc.kind,
        modifiedMs: doc.modifiedMs,
        matchCount: snippets.reduce((sum, s) => sum + s.highlights.length, 0),
        snippets: snippets.slice(0, 3),
        nameOnly: snippets.length === 0,
      });
    }
    return { hits: hits.slice(0, limit), total: hits.length, indexed: FAKE_DOCS.length };
  },
  async preview({ fileId, query }) {
    const doc = FAKE_DOCS.find((d) => d.fileId === fileId);
    return doc ? fakeSnippets(doc, queryWords(query)) : [];
  },
  async open_file({ fileId }) {
    fakeOpenedMs = [{ fileId, openedMs: Date.now() }, ...fakeOpenedMs.filter((f) => f.fileId !== fileId)];
  },
  async list_folders() {
    return [...fakeFolders];
  },
  async add_folder({ path }) {
    if (fakeFolders.some((f) => f.path === path)) throw "Bu klasör zaten listede.";
    const folder = { id: nextFolderId++, path, available: true, fileCount: 0 };
    fakeFolders = [...fakeFolders, folder];
    return folder;
  },
  async remove_folder({ id }) {
    fakeFolders = fakeFolders.filter((f) => f.id !== id);
  },
  async scan_start() {
    if (fakeScan.state === "scanning") return;
    const total = 200;
    setFakeScan({ ...fakeScan, state: "scanning", done: 0, total });
    const timer = setInterval(() => {
      const done = Math.min(total, fakeScan.done + 10);
      if (done === total) clearInterval(timer);
      setFakeScan({ ...fakeScan, state: done === total ? "idle" : "scanning", done });
    }, 150);
  },
  async scan_status() {
    return fakeScan;
  },
  async list_unreadable() {
    return fakeUnreadable;
  },
  async recent_searches() {
    return fakeSearches;
  },
  async add_recent_search(entry) {
    fakeSearches = [entry, ...fakeSearches.filter((s) => s.query !== entry.query)].slice(0, 6);
  },
  async clear_recent_searches() {
    fakeSearches = [];
  },
  async recent_files() {
    return fakeOpenedMs.slice(0, 6).flatMap(({ fileId, openedMs }) => {
      const doc = FAKE_DOCS.find((d) => d.fileId === fileId);
      return doc ? [{ fileId, path: doc.path, name: fileName(doc.path), kind: doc.kind, openedMs }] : [];
    });
  },
  async unsupported_summary() {
    // Uydurma sayılar; klasör kalmayınca sayım da kalmaz.
    return fakeFolders.length === 0
      ? []
      : [
          { extension: "doc", count: 340 },
          { extension: "xlsx", count: 120 },
          { extension: "msg", count: 45 },
          { extension: "jpg", count: 12 },
        ];
  },
  async index_summary() {
    return {
      indexed: FAKE_DOCS.length,
      unreadable: fakeUnreadable.length,
      lastScanMs: Date.now() - HOUR / 3,
    };
  },
};

// --- Sahte katmanın sonu ---

// Tauri penceresinde gerçek komutlar, tarayıcıda (npm run dev) sahte katman kullanılır.
const USE_FAKE = !isTauri();

const realCommands: Commands = {
  search: (args) => invoke("search", args),
  preview: (args) => invoke("preview", args),
  open_file: (args) => invoke("open_file", args),
  list_folders: () => invoke("list_folders"),
  add_folder: (args) => invoke("add_folder", args),
  remove_folder: (args) => invoke("remove_folder", args),
  scan_start: () => invoke("scan_start"),
  scan_status: () => invoke("scan_status"),
  list_unreadable: () => invoke("list_unreadable"),
  recent_searches: () => invoke("recent_searches"),
  add_recent_search: (args) => invoke("add_recent_search", { ...args }),
  clear_recent_searches: () => invoke("clear_recent_searches"),
  recent_files: () => invoke("recent_files"),
  index_summary: () => invoke("index_summary"),
  unsupported_summary: () => invoke("unsupported_summary"),
};

const commands: Commands = USE_FAKE ? fakeCommands : realCommands;

export const search = (query: string, kind: DocKind | null, limit: number) =>
  commands.search({ query, kind, limit });
export const preview = (fileId: number, query: string) => commands.preview({ fileId, query });
export const openFile = (fileId: number) => commands.open_file({ fileId });
export const listFolders = () => commands.list_folders();
export const addFolder = (path: string) => commands.add_folder({ path });
export const removeFolder = (id: number) => commands.remove_folder({ id });
export const scanStart = () => commands.scan_start();
export const scanStatus = () => commands.scan_status();
export const listUnreadable = () => commands.list_unreadable();
export const recentSearches = () => commands.recent_searches();
export const addRecentSearch = (query: string, total: number) => commands.add_recent_search({ query, total });
export const clearRecentSearches = () => commands.clear_recent_searches();
export const recentFiles = () => commands.recent_files();
export const indexSummary = () => commands.index_summary();
export const unsupportedSummary = () => commands.unsupported_summary();

// Dinlemeyi bırakan işlevi döner.
export async function onScanProgress(listener: (status: ScanStatus) => void): Promise<() => void> {
  if (USE_FAKE) {
    scanListeners.add(listener);
    return () => void scanListeners.delete(listener);
  }
  return listen<ScanStatus>("scan-progress", (event) => listener(event.payload));
}

// Dizindeki belgeler değişince (klasör izleme) yüksüz gelir. Dinlemeyi bırakan işlevi döner.
export async function onIndexChanged(listener: () => void): Promise<() => void> {
  if (USE_FAKE) {
    indexListeners.add(listener);
    return () => void indexListeners.delete(listener);
  }
  return listen("index-changed", () => listener());
}

// Aşağıdakiler Rust komutu değil, Tauri ve eklenti çağrılarıdır.

// Dosyayı klasöründe gösterir.
export async function revealFile(path: string): Promise<void> {
  if (USE_FAKE) return;
  try {
    await revealItemInDir(path);
  } catch {
    // Eklentinin hata metni İngilizcedir.
    throw "Dosya klasöründe gösterilemedi. Taşınmış veya silinmiş olabilir.";
  }
}

// Panoya düz metin yazar. Pano hiçbir zaman okunmaz.
export async function copyText(text: string): Promise<void> {
  try {
    if (USE_FAKE && address.includes("panohata")) throw new Error();
    await navigator.clipboard.writeText(text);
  } catch {
    // Tarayıcının hata metni İngilizcedir.
    throw "Kopyalanamadı. Metni fareyle seçip kopyalayabilirsiniz.";
  }
}

// Kullanıcı vazgeçerse null döner.
export const pickFolder = (): Promise<string | null> =>
  USE_FAKE ? Promise.resolve("/home/ornek/Arşiv") : open({ directory: true, title: "Klasör seçin" });

export async function defaultFolders(): Promise<DefaultFolder[]> {
  const known: [string, () => Promise<string>, string][] = [
    ["Masaüstü", desktopDir, "/home/ornek/Masaüstü"],
    ["Belgeler", documentDir, "/home/ornek/Belgeler"],
    ["İndirilenler", downloadDir, "/home/ornek/İndirilenler"],
  ];
  // Bu sistemde bulunmayan klasör listeye girmez.
  const found = await Promise.allSettled(
    known.map(async ([name, dir, fake]) => ({ name, path: USE_FAKE ? fake : await dir() })),
  );
  return found.flatMap((r) => (r.status === "fulfilled" ? [r.value] : []));
}

export const appVersion = (): Promise<string> => (USE_FAKE ? Promise.resolve("0.1.0") : getVersion());

// Güncel sürümdeyse null döner.
export async function checkUpdate(): Promise<AvailableUpdate | null> {
  if (USE_FAKE) {
    return {
      version: "0.2.0",
      async install(onProgress) {
        for (const percent of [0, 35, 70, 100]) {
          onProgress(percent);
          await new Promise((resolve) => setTimeout(resolve, 400));
        }
        throw "Tarayıcıda güncelleme kurulamaz.";
      },
    };
  }
  const update = await check();
  if (!update) return null;
  return {
    version: update.version,
    async install(onProgress) {
      let total = 0;
      let received = 0;
      await update.downloadAndInstall((event) => {
        if (event.event === "Started") total = event.data.contentLength ?? 0;
        if (event.event === "Progress") received += event.data.chunkLength;
        onProgress(percentOf(received, total));
      });
      await relaunch();
    },
  };
}
