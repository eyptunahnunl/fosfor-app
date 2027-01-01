// Arayüzden bağımsız küçük yardımcılar; birim testleri text.test.ts içinde.
import type { Highlight, Snippet } from "./api";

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

export function whereLabel({ page, paragraph }: Pick<Snippet, "page" | "paragraph">): string {
  if (page !== null) return `Sayfa ${page}`;
  if (paragraph !== null) return `Paragraf ${paragraph}`;
  return "";
}

const dateFormat = new Intl.DateTimeFormat("tr-TR", { day: "2-digit", month: "2-digit", year: "numeric" });

export const dateLabel = (ms: number) => dateFormat.format(ms);

// Yukarı/aşağı tuşlarıyla seçim; listenin uçlarında durur.
export function moveSelection(index: number, delta: number, length: number): number {
  return Math.max(0, Math.min(length - 1, index + delta));
}
