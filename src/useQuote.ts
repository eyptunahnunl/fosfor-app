import { PointerEvent, MouseEvent, useEffect, useRef, useState } from "react";
import { copyText, SearchHit, Snippet } from "./api";
import { quoteText } from "./text";
import type { Search } from "./useSearch";

type Unit = "sentence" | "paragraph";

const DONE: Record<Unit, string> = { sentence: "Cümle kopyalandı", paragraph: "Paragraf kopyalandı" };
const SCANNED = ". Taramadan okundu, aslıyla karşılaştırın";

export const COPY_KEY = typeof navigator !== "undefined" && /Mac/.test(navigator.platform) ? "⌘C" : "Ctrl+C";

interface Note {
  index: number;
  message: string;
}

// Açık belgede alıntı kopyalama. Aynı anda tek cümle "üzerinde durulan"dır: düğmeleri yalnızca
// onda görünür, Ctrl+C onu kopyalar. Fare veya Tab odağı başka cümleye geçince değişir.
export function useQuote(hit: SearchHit, snippets: Snippet[], search: Search) {
  const [current, setCurrent] = useState(0);
  // turn: aynı cümle yeniden kopyalanınca onay yeniden görünsün ve duyurulsun.
  const [done, setDone] = useState<(Note & { turn: number }) | null>(null);
  const [error, setError] = useState<Note | null>(null);
  const turn = useRef(0);
  const currentRow = useRef<HTMLLIElement>(null);
  const shown = Math.min(current, snippets.length - 1);

  // Yeni sorguda baştan başlanır.
  useEffect(() => {
    setCurrent(0);
    setDone(null);
    setError(null);
  }, [search.state.query]);

  useEffect(() => {
    if (!done) return;
    const timer = setTimeout(() => setDone(null), done.message.endsWith(SCANNED) ? 6000 : 2500);
    return () => clearTimeout(timer);
  }, [done]);

  function copy(index: number, unit: Unit) {
    const { sentence, paragraphText, place, scanned } = snippets[index];
    const text = unit === "paragraph" ? (paragraphText ?? sentence) : sentence;
    const mine = ++turn.current;
    search.remember();
    setCurrent(index);
    setDone(null);
    setError(null);
    copyText(quoteText(text, hit.name, place)).then(
      () => mine === turn.current && setDone({ index, turn: mine, message: DONE[unit] + (scanned ? SCANNED : "") }),
      (reason) => mine === turn.current && setError({ index, message: String(reason) }),
    );
  }

  // Seçili metin varken Ctrl+C her zamanki işini yapar.
  useEffect(() => {
    if (!search.active || shown < 0) return;
    const onKey = (event: KeyboardEvent) => {
      const combo = (event.ctrlKey || event.metaKey) && !event.shiftKey && !event.altKey;
      if (!combo || event.repeat || event.key.toLowerCase() !== "c" || hasSelection()) return;
      event.preventDefault();
      copy(shown, "sentence");
      currentRow.current?.scrollIntoView({ block: "nearest" });
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  return {
    done,
    error,
    sentence: (index: number) => ({
      "data-current": index === shown || undefined,
      ref: index === shown ? currentRow : undefined,
      onFocus: () => setCurrent(index),
      // Liste klavyeyle kayarken duran farenin altına gelen cümle seçilmesin.
      onPointerMove: (event: PointerEvent) => (event.movementX || event.movementY) && setCurrent(index),
    }),
    button: (index: number, unit: Unit) => ({
      onClick: (event: MouseEvent) => {
        event.stopPropagation();
        copy(index, unit);
      },
      // Çift tıklama belgeyi açar; düğmede açmasın.
      onDoubleClick: (event: MouseEvent) => event.stopPropagation(),
      // Odak arama kutusunda kalır, ok tuşları çalışmaya devam eder.
      onMouseDown: (event: MouseEvent) => event.preventDefault(),
    }),
  };
}

function hasSelection(): boolean {
  const field = document.activeElement;
  if (field instanceof HTMLInputElement && field.selectionStart !== field.selectionEnd) return true;
  return !!window.getSelection()?.toString();
}
