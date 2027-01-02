import { KeyboardEvent, useEffect, useLayoutEffect, useRef, useState } from "react";
import { addRecentSearch, openFile, revealFile, ScanStatus, search, SearchResult } from "./api";
import { createSearchSession, EMPTY, SearchState, shownHit } from "./searchSession";
import { moveSelection } from "./text";
import { useIndexVersion } from "./useIndex";

const LIMIT = 200;
const REMEMBER_MS = 1500; // bu kadar ekranda kalan sorgu "son aramalar"a yazılır

export const rowId = (fileId: number) => `result-${fileId}`;

// Arama ekranının görünümden bağımsız davranışı. Liste satırları `data-row` ve rowId taşır.
export function useSearch(active: boolean, scan: ScanStatus | null) {
  const [query, setQuery] = useState("");
  const [state, setState] = useState<SearchState>(EMPTY);
  const [selectedId, setSelectedId] = useState<number | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const input = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const indexVersion = useIndexVersion();

  // Yanıt geldiğinde kullanıcının o anki seçimine bakılır.
  const selection = useRef(selectedId);
  selection.current = selectedId;
  // Liste yenilenirken en üstte görünen satır; yenilemeden sonra aynı yerde tutulur.
  const anchor = useRef<{ id: string; top: number } | null>(null);

  const [session] = useState(() =>
    createSearchSession({
      search: (query, kind) => search(query, kind, LIMIT),
      selectedId: () => selection.current,
      emit: (next) => {
        anchor.current = topRow(list.current);
        setState(next);
      },
    }),
  );

  useEffect(() => {
    if (active) input.current?.focus();
  }, [active]);

  // Ctrl+F veya ⌘F nerede olunursa olsun arama kutusuna götürür.
  useEffect(() => {
    if (!active) return;
    const onKey = (event: globalThis.KeyboardEvent) => {
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "f") {
        event.preventDefault();
        input.current?.focus();
        input.current?.select();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [active]);

  useEffect(() => setActionError(null), [query, active]);

  // Tarama bitince, dizin değişince veya başka ekrandan dönünce açık sorgu yenilenir.
  // Gizliyken aranmaz; dönünce `active` değiştiği için yenilenir.
  useEffect(() => {
    if (!active) return;
    session.request(query, null);
    return session.cancel;
  }, [session, query, active, scan?.state, indexVersion]);

  useLayoutEffect(() => {
    const saved = anchor.current;
    const row = saved && document.getElementById(saved.id);
    if (saved && row && list.current) {
      list.current.scrollTop += row.getBoundingClientRect().top - saved.top;
    }
    anchor.current = null;
  }, [state]);

  const total = state.result?.total ?? 0;
  useEffect(() => {
    if (total === 0) return;
    const timer = setTimeout(() => remember(state.query, total), REMEMBER_MS);
    return () => clearTimeout(timer);
  }, [state.query, total]);

  const hits = state.result?.hits ?? [];
  const selected = shownHit(hits, selectedId, state.pinned);

  function run(action: Promise<void>) {
    setActionError(null);
    action.catch((error) => setActionError(String(error)));
  }

  function open(fileId: number) {
    if (total > 0) remember(state.query, total);
    run(openFile(fileId));
  }

  function clear() {
    setQuery("");
    input.current?.focus();
  }

  function searchFor(text: string) {
    setQuery(text);
    input.current?.focus();
  }

  function handleKeys(event: KeyboardEvent) {
    if (event.nativeEvent.isComposing || !selected) return;
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const delta = event.key === "ArrowDown" ? 1 : -1;
      setSelectedId(hits[moveSelection(hits.indexOf(selected), delta, hits.length)].fileId);
    } else if (event.key === "Enter") {
      event.preventDefault();
      open(selected.fileId);
    }
  }

  return {
    input,
    list,
    query,
    setQuery,
    state,
    hits,
    selected,
    select: setSelectedId,
    actionError,
    run,
    open,
    reveal: (path: string) => run(revealFile(path)),
    clear,
    searchFor,
    handleKeys,
    home: !query.trim(), // sorgu yazılmamış: başlangıç görünümü
  };
}

export type Search = ReturnType<typeof useSearch>;

const remember = (query: string, total: number) => void addRecentSearch(query.trim(), total).catch(() => {});

// Liste en üstteyse null döner: yeni sonuçlar görünsün.
function topRow(pane: HTMLElement | null) {
  if (!pane || pane.scrollTop === 0) return null;
  const limit = pane.getBoundingClientRect().top;
  const row = [...pane.querySelectorAll("[data-row]")].find((r) => r.getBoundingClientRect().bottom > limit);
  return row ? { id: row.id, top: row.getBoundingClientRect().top } : null;
}

export function summary({ hits, total }: SearchResult): string {
  const count = (n: number) => n.toLocaleString("tr-TR");
  const shown = total > hits.length ? `, ilk ${count(hits.length)} tanesi gösteriliyor` : "";
  return `${count(total)} belgede bulundu${shown}`;
}
