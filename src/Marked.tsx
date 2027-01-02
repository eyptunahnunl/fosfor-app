import type { Snippet } from "./api";
import { splitHighlights } from "./text";

// Belge metni her zaman düz metin olarak basılır.
function Marked({ text, highlights }: Pick<Snippet, "text" | "highlights">) {
  return splitHighlights(text, highlights).map((segment, i) =>
    segment.hit ? <mark key={i}>{segment.text}</mark> : segment.text,
  );
}

export default Marked;
