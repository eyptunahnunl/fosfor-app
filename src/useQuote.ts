import { PointerEvent, MouseEvent, useEffect, useRef, useState } from "react";
import { copyText, PreviewSnippet, SearchHit } from "./api";
import { copiedMessage, quoteText, QuoteUnit } from "./text";
import type { Search } from "./useSearch";

export const COPY_KEY = typeof navigator !== "undefined" && /Mac/.test(navigator.platform) ? "⌘C" : "Ctrl+C";

interface Note {
  index: number;
  message: string;
}

// Açık belgede alıntı kopyalama. Aynı anda tek cümle "üzerinde durulan"dır: düğmeleri yalnızca
// onda görünür, Ctrl+C onu kopyalar. Fare veya Tab odağı başka cümleye geçince değişir.
// Kopyalanacak metinler `preview` yanıtıyla gelir; gelene kadar (null) kopyalanamaz.
export function useQuote(hit: SearchHit, snippets: PreviewSnippet[] | null, search: Search) {
  const [current, setCurrent] = useState(0);
  // turn: aynı cümle yeniden kopyalanınca onay yeniden görünsün ve duyurulsun.
  const [done, setDone] = useState<(Note & { turn: number; scanned: boolean }) | null>(null);
  const [error, setError] = useState<Note | null>(null);
  const turn = useRef(0);
  const currentRow = useRef<HTMLLIElement>(null);
  const shown = Math.min(current, (snippets?.length ?? 0) - 1);

  // Yeni sorguda baştan başlanır.
  useEffect(() => {
    setCurrent(0);
    setDone(null);
    setError(null);
  }, [search.state.query]);

  useEffect(() => {
    if (!done) return;
    const timer = setTimeout(() => setDone(null), done.scanned ? 6000 : 2500);
    return () => clearTimeout(timer);
  }, [done]);

  function copy(index: number, unit: QuoteUnit) {
    const snippet = snippets?.[index];
    if (!snippet) return;
    const { scanned } = snippet;
    const mine = ++turn.current;
    search.remember();
    setCurrent(index);
    setDone(null);
    setError(null);
    copyText(quoteText(snippet, unit, hit.name)).then(
      () => mine === turn.current && setDone({ index, turn: mine, scanned, message: copiedMessage(unit, scanned) }),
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
    button: (index: number, unit: QuoteUnit) => ({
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
