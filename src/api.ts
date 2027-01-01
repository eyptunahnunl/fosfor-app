// Rust tarafıyla tek temas noktası. Tipler docs/ARCHITECTURE.md "Komut sözleşmesi" ile aynıdır.
import { invoke } from "@tauri-apps/api/core";
import { revealItemInDir } from "@tauri-apps/plugin-opener";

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

interface Commands {
  search(args: { query: string; kind: DocKind | null; limit: number }): Promise<SearchResult>;
  preview(args: { fileId: number; query: string }): Promise<Snippet[]>;
  open_file(args: { fileId: number }): Promise<void>;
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
};

// --- Sahte katmanın sonu ---

// Backend hazır olunca false yapılır; sahte katman o zaman silinebilir.
const USE_FAKE = true;

const realCommands: Commands = {
  search: (args) => invoke("search", args),
  preview: (args) => invoke("preview", args),
  open_file: (args) => invoke("open_file", args),
};

const commands: Commands = USE_FAKE ? fakeCommands : realCommands;

export const search = (query: string, kind: DocKind | null, limit: number) =>
  commands.search({ query, kind, limit });

export const preview = (fileId: number, query: string) => commands.preview({ fileId, query });

export const openFile = (fileId: number) => commands.open_file({ fileId });

// Rust komutu değil: opener eklentisiyle dosyayı klasöründe gösterir.
export const revealFile = (path: string): Promise<void> =>
  USE_FAKE ? Promise.resolve() : revealItemInDir(path);
