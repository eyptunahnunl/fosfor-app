import { KeyboardEvent, useEffect, useLayoutEffect, useRef, useState } from "react";
import { openFile, revealFile, ScanStatus, search, SearchResult } from "./api";
import { rememberSearch } from "./homeData";
import { createSearchSession, EMPTY, SearchState, shownHit } from "./searchSession";
import { moveSelection } from "./text";
import { useIndexVersion } from "./useIndex";

const LIMIT = 200;
// Yazmayı bırakıp sonuçlara bu kadar bakılan sorgu "son aramalar"a yazılır. Bir sonuçla
// ilgilenmek (seçmek, açmak, kopyalamak, klasörde göstermek) beklemeden yazar.
const REMEMBER_MS = 3000;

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
  const anchor = useRef<{ id: string; top: number; query: string } | null>(null);
  const shownQuery = useRef(state.query);
  shownQuery.current = state.query;

  const [session] = useState(() =>
    createSearchSession({
      search: (query) => search(query, null, LIMIT),
      selectedId: () => selection.current,
      emit: (next) => {
        const row = topRow(list.current);
        anchor.current = row && { ...row, query: shownQuery.current };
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
    session.request(query);
    return session.cancel;
  }, [session, query, active, scan?.state, indexVersion]);

  useLayoutEffect(() => {
    const saved = anchor.current;
    const row = saved && document.getElementById(saved.id);
    // Yalnızca aynı sorgunun yenilenmesinde; yeni sorgunun listesi serbest kalır.
    if (saved && saved.query === state.query && row && list.current) {
      list.current.scrollTop += row.getBoundingClientRect().top - saved.top;
    }
    anchor.current = null;
  }, [state]);

  const total = state.result?.total ?? 0;
  const remember = () => {
    if (total > 0) rememberSearch(state.query, total);
  };
  // Her tuş vuruşu süreyi baştan başlatır; yarım kalan kelime yazılmaz.
  useEffect(() => {
    if (!active || state.query !== query) return;
    const timer = setTimeout(remember, REMEMBER_MS);
    return () => clearTimeout(timer);
  }, [active, query, state.query, total]);

  const hits = state.result?.hits ?? [];
  const selected = shownHit(hits, selectedId, state.pinned);

  function run(action: Promise<void>) {
    setActionError(null);
    action.catch((error) => setActionError(String(error)));
  }

  // Açılış bitince "son açtığınız belgeler" yenilenir.
  const [opened, setOpened] = useState(0);
  function open(fileId: number) {
    remember();
    run(openFile(fileId).then(() => setOpened((n) => n + 1)));
  }

  function select(fileId: number) {
    remember();
    setSelectedId(fileId);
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
      select(hits[moveSelection(hits.indexOf(selected), delta, hits.length)].fileId);
    } else if (event.key === "Enter") {
      event.preventDefault();
      open(selected.fileId);
    }
  }

  return {
    active,
    remember,
    input,
    list,
    query,
    setQuery,
    state,
    hits,
    selected,
    select,
    actionError,
    run,
    open,
    opened,
    reveal: (path: string) => {
      remember();
      run(revealFile(path));
    },
    clear,
    searchFor,
    handleKeys,
    home: !query.trim(), // sorgu yazılmamış: başlangıç görünümü
    // Kaydırılmış liste yenileniyor: satırlar olduğu yerde kalacak.
    holding: () => anchor.current?.query === state.query,
  };
}

export type Search = ReturnType<typeof useSearch>;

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
