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

export type DocKind = "docx" | "pdf" | "udf";

// start ve end, text içinde UTF-16 birimi cinsindendir.
export interface Highlight {
  start: number;
  end: number;
}

export interface Snippet {
  text: string;
  highlights: Highlight[];
  page: number | null;
  paragraph: number | null;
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

interface Commands {
  search(args: { query: string; kind: DocKind | null; limit: number }): Promise<SearchResult>;
  preview(args: { fileId: number; query: string }): Promise<Snippet[]>;
  open_file(args: { fileId: number }): Promise<void>;
  list_folders(): Promise<Folder[]>;
  add_folder(args: { path: string }): Promise<Folder>;
  remove_folder(args: { id: number }): Promise<void>;
  scan_start(): Promise<void>;
  scan_status(): Promise<ScanStatus>;
  list_unreadable(): Promise<UnreadableFile[]>;
}

// --- Sahte katman: uydurma veri. Gerçek dosya, kişi veya yol içermez. ---

interface FakeDoc {
  fileId: number;
  path: string;
  kind: DocKind;
  modifiedMs: number;
  parts: [number, string][]; // [sayfa veya paragraf numarası, cümle]
}

const day = (month: number, date: number) => Date.UTC(2026, month - 1, date, 9);

const FAKE_DOCS: FakeDoc[] = [
  {
    fileId: 1,
    path: "/home/ornek/Masaüstü/Davalar/2026-114/Dava dilekçesi, kıdem tazminatı.docx",
    kind: "docx",
    modifiedMs: day(12, 18),
    parts: [
      [4, "Müvekkilin iş sözleşmesi haklı bir neden gösterilmeden feshedilmiş, kıdem tazminatı ve ihbar tazminatı ödenmemiştir."],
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

function fakeSnippets(doc: FakeDoc, words: string[]): Snippet[] {
  return doc.parts
    .map(([n, text]) => ({
      text,
      highlights: findHighlights(text, words),
      page: doc.kind === "pdf" ? n : null,
      paragraph: doc.kind === "pdf" ? null : n,
    }))
    .filter((s) => s.highlights.length > 0);
}

const queryWords = (query: string): string[] => fold(query).match(/[a-z0-9]+/g) ?? [];

// Tarayıcıda ilk açılışı görmek için adrese ?ilk ekleyin.
const firstRun = typeof location !== "undefined" && location.search.includes("ilk");

let fakeFolders: Folder[] = firstRun
  ? []
  : [
      { id: 1, path: "/home/ornek/Masaüstü", available: true, fileCount: 4 },
      { id: 2, path: "/home/ornek/Belgeler", available: true, fileCount: 1 },
      { id: 3, path: "/home/ornek/İndirilenler", available: false, fileCount: 1 },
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
if (typeof window !== "undefined") Object.assign(window, { fakeIndexChanged });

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
  async open_file() {},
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
