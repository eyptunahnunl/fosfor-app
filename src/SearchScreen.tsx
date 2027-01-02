import { KeyboardEvent, ReactNode, useEffect, useLayoutEffect, useRef, useState } from "react";
import { DocKind, openFile, revealFile, ScanStatus, search, SearchResult } from "./api";
import { moveSelection, scanMessage } from "./text";
import { createSearchSession, EMPTY, SearchState, shownHit } from "./searchSession";
import { useIndexVersion } from "./useIndex";
import Preview from "./Preview";
import ResultList, { optionId } from "./ResultList";

const LIMIT = 200;
const KINDS: [DocKind | null, string][] = [
  [null, "Tümü"],
  ["docx", "Word"],
  ["pdf", "PDF"],
  ["udf", "UDF"],
];

interface Props {
  active: boolean; // ekran görünürken true
  scan: ScanStatus | null;
  banner: ReactNode;
  onSettings: () => void;
  onUnreadable: () => void;
}

function SearchScreen({ active, scan, banner, onSettings, onUnreadable }: Props) {
  const [query, setQuery] = useState("");
  const [kind, setKind] = useState<DocKind | null>(null);
  const [state, setState] = useState<SearchState>(EMPTY);
  const [selectedId, setSelectedId] = useState<number | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const input = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLElement>(null);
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

  useEffect(() => setActionError(null), [query, kind, active]);

  // Tarama bitince, dizin değişince veya başka ekrandan dönünce açık sorgu yenilenir.
  // Gizliyken aranmaz; dönünce `active` değiştiği için yenilenir.
  useEffect(() => {
    if (!active) return;
    session.request(query, kind);
    return session.cancel;
  }, [session, query, kind, active, scan?.state, indexVersion]);

  useLayoutEffect(() => {
    const saved = anchor.current;
    const row = saved && document.getElementById(saved.id);
    if (saved && row && list.current) {
      list.current.scrollTop += row.getBoundingClientRect().top - saved.top;
    }
    anchor.current = null;
  }, [state]);

  const hits = state.result?.hits ?? [];
  const selected = shownHit(hits, selectedId, state.pinned);

  function run(action: Promise<void>) {
    setActionError(null);
    action.catch((error) => setActionError(String(error)));
  }

  function handleKeys(event: KeyboardEvent) {
    if (event.nativeEvent.isComposing || !selected) return;
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const delta = event.key === "ArrowDown" ? 1 : -1;
      const next = hits[moveSelection(hits.indexOf(selected), delta, hits.length)];
      setSelectedId(next.fileId);
      document.getElementById(optionId(next.fileId))?.scrollIntoView({ block: "nearest" });
    } else if (event.key === "Enter") {
      event.preventDefault();
      run(openFile(selected.fileId));
    }
  }

  function clear() {
    setQuery("");
    input.current?.focus();
  }

  return (
    <div className="app">
      <header className="toolbar">
        <div className="searchbox">
          <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" aria-hidden="true">
            <path d="M10.5 4a6.5 6.5 0 1 0 0 13 6.5 6.5 0 0 0 0-13ZM15.5 15.5 20 20" />
          </svg>
          <input
            ref={input}
            type="text"
            role="combobox"
            aria-label="Belgelerde ara"
            aria-controls="results"
            aria-expanded={hits.length > 0}
            aria-activedescendant={selected ? optionId(selected.fileId) : undefined}
            autoComplete="off"
            spellCheck={false}
            placeholder="Belgelerin içinde ara"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => (e.key === "Escape" ? clear() : handleKeys(e))}
          />
          {query && (
            <button type="button" className="clear" aria-label="Aramayı temizle" onClick={clear}>
              <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" aria-hidden="true">
                <path d="M6 6l12 12M18 6 6 18" />
              </svg>
            </button>
          )}
        </div>
        <div className="kinds" role="group" aria-label="Dosya türü">
          {KINDS.map(([value, label]) => (
            <button key={label} type="button" aria-pressed={kind === value} onClick={() => setKind(value)}>
              {label}
            </button>
          ))}
        </div>
        <button type="button" className="settings" onClick={onSettings}>Ayarlar</button>
      </header>
      {banner}

      <main className="panes">
        <section ref={list} className="pane" aria-label="Sonuçlar">
          <h1 className="hidden">Fosfor belge arama</h1>
          {state.error ? (
            <p className="message error" role="alert">{state.error}</p>
          ) : !state.result ? (
            <p className="message">{query.trim() ? "Aranıyor…" : "Aramak istediğiniz kelimeyi yazın."}</p>
          ) : hits.length === 0 ? (
            <p className="message" role="status">
              {kind ? "Bu türde eşleşen belge yok." : "Bu kelime hiçbir belgede geçmiyor. Eksiz yazmayı deneyin."}
            </p>
          ) : (
            <ResultList
              hits={hits}
              selectedId={selected?.fileId ?? null}
              onSelect={setSelectedId}
              onOpen={(id) => run(openFile(id))}
              onKeyDown={handleKeys}
            />
          )}
        </section>
        <section className="pane preview" aria-label="Önizleme">
          {selected && (
            <Preview
              key={selected.fileId}
              hit={selected}
              query={state.query}
              error={actionError}
              onOpen={() => run(openFile(selected.fileId))}
              onReveal={() => run(revealFile(selected.path))}
            />
          )}
        </section>
      </main>

      <footer>
        <span>
          <span role="status">{state.result && summary(state.result)}</span>
          {scan?.state === "scanning" && ` · Taranıyor: ${scanMessage(scan)}`}
        </span>
        {scan && scan.unreadable > 0 && (
          <button type="button" className="link" onClick={onUnreadable}>
            {scan.unreadable.toLocaleString("tr-TR")} dosya okunamadı
          </button>
        )}
      </footer>
    </div>
  );
}

// Liste en üstteyse null döner: yeni sonuçlar görünsün.
function topRow(pane: HTMLElement | null) {
  if (!pane || pane.scrollTop === 0) return null;
  const limit = pane.getBoundingClientRect().top;
  const row = [...pane.querySelectorAll('[role="option"]')].find(
    (r) => r.getBoundingClientRect().bottom > limit,
  );
  return row ? { id: row.id, top: row.getBoundingClientRect().top } : null;
}

function summary({ hits, total, indexed }: SearchResult): string {
  const count = (n: number) => n.toLocaleString("tr-TR");
  const shown = total > hits.length ? `, ilk ${count(hits.length)} tanesi gösteriliyor` : "";
  return `${count(total)} öğe, ${count(indexed)} belge içinde${shown}`;
}

export default SearchScreen;
