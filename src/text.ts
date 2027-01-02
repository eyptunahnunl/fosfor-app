// Arayüzden bağımsız küçük yardımcılar; birim testleri text.test.ts içinde.
import type {
  DefaultFolder,
  DocKind,
  Highlight,
  Place,
  PreviewSnippet,
  ScanStatus,
  UnreadableReason,
  UnsupportedCount,
} from "./api";

export interface Segment {
  text: string;
  hit: boolean;
}

// Metni vurgulu ve vurgusuz parçalara böler. Sırasız, çakışan veya taşan aralıklara dayanıklıdır.
export function splitHighlights(text: string, highlights: Highlight[]): Segment[] {
  const segments: Segment[] = [];
  let last = 0;
  for (const { start, end } of [...highlights].sort((a, b) => a.start - b.start)) {
    const from = Math.max(start, last);
    const to = Math.min(end, text.length);
    if (to <= from) continue;
    if (from > last) segments.push({ text: text.slice(last, from), hit: false });
    segments.push({ text: text.slice(from, to), hit: true });
    last = to;
  }
  if (last < text.length) segments.push({ text: text.slice(last), hit: false });
  return segments;
}

// Dosyanın klasörünü "Masaüstü / Davalar" biçiminde verir; kullanıcı klasörünün kendisini atar.
export function folderLabel(path: string): string {
  const folders = path.split(/[/\\]/).filter(Boolean).slice(0, -1);
  const drive = /^[A-Za-z]:$/.test(folders[0] ?? "") ? 1 : 0;
  const inHome = ["Users", "home"].includes(folders[drive]) && folders.length > drive + 2;
  return folders.slice(inHome ? drive + 2 : 0).join(" / ");
}

// Cümlenin belgedeki yeri; gösterilecek yer yoksa boş metin.
export function placeLabel(place: Place): string {
  switch (place.kind) {
    case "page":
      return `Sayfa ${place.number}`;
    case "paragraph":
      return `Paragraf ${place.number}`;
    case "slide":
      return `Slayt ${place.number}`;
    case "slideNotes":
      return `Slayt ${place.number}, notlar`;
    case "row":
      return place.sheet === null ? `Satır ${place.number}` : `${place.sheet}, satır ${place.number}`;
    case "section":
      return place.name;
    case "none":
      return "";
  }
}

// Alıntının kaynak parantezindeki yer. Paragraf numarası programın kendi sayımıdır,
// Word'de görünmediği için yazılmaz.
function quotePlace(place: Place): string {
  switch (place.kind) {
    case "page":
      return `s. ${place.number}`;
    case "slide":
      return `slayt ${place.number}`;
    case "slideNotes":
      return `slayt ${place.number}, notlar`;
    case "row":
      return place.sheet === null ? `satır ${place.number}` : `${place.sheet}, satır ${place.number}`;
    case "section":
      return place.name;
    case "paragraph":
    case "none":
      return "";
  }
}

export type QuoteUnit = "sentence" | "paragraph";

// Panoya yazılan alıntı: “Cümle.” (Dosya adı.pdf, s. 3)
// Boşluklar dışında belgenin metnine dokunulmaz; içindeki tırnaklar da olduğu gibi kalır.
export function quoteText(snippet: PreviewSnippet, unit: QuoteUnit, name: string): string {
  const text = unit === "paragraph" ? (snippet.paragraphText ?? snippet.sentence) : snippet.sentence;
  const source = [name, quotePlace(snippet.place)].filter(Boolean).join(", ");
  return `“${text.replace(/\s+/g, " ").trim()}” (${source})`;
}

// Paragraf tek cümleyse ikinci düğme aynı metni kopyalardı.
export const hasParagraph = ({ sentence, paragraphText }: PreviewSnippet): boolean =>
  paragraphText !== null && paragraphText !== sentence;

// Kopyalama onayı. Taramadan okunmuş metin uyarısı yalnızca ekrandadır, panoya girmez.
export function copiedMessage(unit: QuoteUnit, scanned: boolean): string {
  const done = unit === "paragraph" ? "Paragraf kopyalandı" : "Cümle kopyalandı";
  return scanned ? `${done}. Taramadan okundu, aslıyla karşılaştırın` : done;
}

// Yukarı/aşağı tuşlarıyla seçim; listenin uçlarında durur.
export function moveSelection(index: number, delta: number, length: number): number {
  return Math.max(0, Math.min(length - 1, index + delta));
}

// Toplam bilinmiyorsa null döner.
export function percentOf(done: number, total: number): number | null {
  return total > 0 ? Math.min(100, Math.floor((done / total) * 100)) : null;
}

export function scanMessage({ state, done, total }: ScanStatus): string {
  if (state === "idle") return "Tarama bitti.";
  const percent = percentOf(done, total);
  return percent === null ? "Dosyalar sayılıyor…" : `%${percent} hazır.`;
}

export const REASONS: Record<UnreadableReason, string> = {
  encrypted: "Parola korumalı",
  corrupt: "Bozuk",
  no_text: "Taranmış, içinde metin yok",
  io: "Dosyaya erişilemedi",
  online_only: "Yalnızca bulutta duruyor",
};

// Varsayılan klasörler Türkçe adıyla, ötekiler yoluna göre yazılır.
export function folderName(path: string, known: DefaultFolder[]): string {
  const clean = (p: string) => p.replace(/[/\\]+$/, "");
  const match = known.find((f) => clean(f.path) === clean(path));
  return match ? match.name : folderLabel(`${clean(path)}/_`) || path;
}

export interface FolderChoice extends DefaultFolder {
  on: boolean;
}

// Seçilen klasörü listeye işaretli ekler; zaten listedeyse yalnızca işaretler.
export function addChoice(choices: FolderChoice[], path: string): FolderChoice[] {
  return choices.some((c) => c.path === path)
    ? choices.map((c) => (c.path === path ? { ...c, on: true } : c))
    : [...choices, { path, name: folderName(path, []), on: true }];
}

export type UpdateState =
  | { step: "checking" }
  | { step: "current" }
  | { step: "available"; version: string }
  | { step: "downloading"; percent: number | null }
  | { step: "error"; message: string };

export function updateMessage(update: UpdateState): string {
  switch (update.step) {
    case "checking":
      return "Güncelleme denetleniyor…";
    case "current":
      return "Fosfor güncel.";
    case "available":
      return `Yeni sürüm hazır: ${update.version}`;
    case "downloading": {
      const percent = update.percent === null ? "" : ` (%${update.percent})`;
      return `Güncelleme indiriliyor${percent}. Bitince Fosfor yeniden açılacak.`;
    }
    case "error":
      return `Güncelleme yapılamadı: ${update.message}`;
  }
}

export const KIND_NAMES: Record<DocKind, string> = { docx: "Word", pdf: "PDF", udf: "UDF", pptx: "PowerPoint" };

const sameYear = new Intl.DateTimeFormat("tr-TR", { day: "numeric", month: "long" });
const otherYear = new Intl.DateTimeFormat("tr-TR", { day: "numeric", month: "long", year: "numeric" });

// "bugün", "dün", "18 Aralık" veya başka yıldaysa "18 Aralık 2026".
export function dayLabel(ms: number, now: number = Date.now()): string {
  const midnight = (t: number) => new Date(t).setHours(0, 0, 0, 0);
  const days = Math.round((midnight(now) - midnight(ms)) / 86_400_000);
  if (days === 0) return "bugün";
  if (days === 1) return "dün";
  const thisYear = new Date(ms).getFullYear() === new Date(now).getFullYear();
  return (thisYear ? sameYear : otherYear).format(ms);
}

// Okunamayan belge için kullanıcının yapabileceği şey.
export const REASON_HELP: Record<UnreadableReason, string> = {
  encrypted: "Parolasız bir kopyasını kaydederseniz içi de aranır.",
  corrupt: "Kendi programında açılıyorsa yeniden kaydetmek çoğu zaman yeter.",
  no_text: "Yazılar görüntü olarak duruyor, bu yüzden içinde arama yapılamıyor.",
  io: "Belge başka bir programda açık olabilir. Kapatıp yeniden tarayın.",
  online_only: "Bilgisayara indirince kendiliğinden okunur.",
};

// Uzantıdan belge türü; okunamayanlar listesinde tür ayrıca gelmez.
export function kindOf(name: string): DocKind {
  const extension = name.slice(name.lastIndexOf(".") + 1).toLowerCase();
  return extension === "pdf" || extension === "udf" || extension === "pptx" ? extension : "docx";
}

// "Bu klasörlerde 340 .doc, 120 .xlsx ve 45 .msg dosyası var; bunlar henüz aranmıyor."
export function unsupportedMessage(counts: UnsupportedCount[]): string {
  const parts = counts.map(({ extension, count }) => `${count.toLocaleString("tr-TR")} .${extension}`);
  const last = parts.pop();
  const list = parts.length === 0 ? last : `${parts.join(", ")} ve ${last}`;
  return `Bu klasörlerde ${list} dosyası var; bunlar henüz aranmıyor.`;
}
