import { KeyboardEvent, useEffect, useState } from "react";
import { preview, ScanStatus, SearchHit, Snippet } from "./api";
import { moveSelection, scanMessage } from "./text";
import { CloseIcon, SearchIcon, SettingsIcon } from "./icons";
import { summary, useSearch } from "./useSearch";
import { useHome } from "./useHome";
import type { Updater } from "./useUpdater";
import Drawer from "./Drawer";
import Home from "./Home";
import Lines, { lineId } from "./Lines";
import Progress from "./Progress";
import Tray from "./Tray";
import UpdateNotice from "./UpdateNotice";

type Panel = "settings" | "unreadable" | null;

// Ekranın tamamı tek bir dikey eksene dizilir (App.css, --axis): arama kutusuna yazılan
// kelime ile belgelerde geçtiği yerler aynı hizadadır.
function SearchScreen({ scan, updater }: { scan: ScanStatus | null; updater: Updater }) {
  const [panel, setPanel] = useState<Panel>(null);
  const search = useSearch(true, scan);
  const { state, hits, selected, query, home } = search;
  const homeData = useHome(home, scan);
  const scanning = scan?.state === "scanning";

  // Seçim cümle cümle ilerler. Belge listeden düşer veya kısalırsa en yakın satıra inilir.
  const [line, setLine] = useState({ fileId: 0, index: 0 });
  // "Hepsini göster" denen belgelerin bütün cümleleri.
  const [all, setAll] = useState<Record<string, Snippet[]>>({});
  const [allError, setAllError] = useState<string | null>(null);

  const fullKey = (hit: SearchHit) => JSON.stringify([hit.fileId, hit.modifiedMs, state.query]);
  const linesOf = (hit: SearchHit) => all[fullKey(hit)] ?? hit.snippets;
  const count = (hit: SearchHit) => Math.max(1, linesOf(hit).length); // yalnızca adı eşleşen: tek satır
  const index = selected && line.fileId === selected.fileId ? Math.min(line.index, count(selected) - 1) : 0;

  function pick(fileId: number, next: number) {
    search.select(fileId);
    setLine({ fileId, index: next });
  }

  function showAll(hit: SearchHit) {
    const key = fullKey(hit);
    setAllError(null);
    preview(hit.fileId, state.query).then(
      (snippets) => setAll((current) => ({ ...current, [key]: snippets })),
      (reason) => setAllError(String(reason)),
    );
  }

  function keys(event: KeyboardEvent) {
    if (event.nativeEvent.isComposing || !selected) return;
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return search.handleKeys(event);
    event.preventDefault();
    const flat = hits.flatMap((h) => Array.from({ length: count(h) }, (_, i) => [h.fileId, i] as const));
    const at = flat.findIndex(([id, i]) => id === selected.fileId && i === index);
    pick(...flat[moveSelection(at, event.key === "ArrowDown" ? 1 : -1, flat.length)]);
  }

  // Çekmece açıkken dışarısı odak alamaz; odak, çekmece kalktıktan sonra döner.
  useEffect(() => {
    if (panel === null) search.input.current?.focus();
  }, [panel]);

  return (
    <div className="app">
      <h1 className="hidden">Fosfor belge arama</h1>
      <header className="top axis">
        <div className="before" role="status">
          {scanning
            ? `Belgeler okunuyor, ${scanMessage(scan)}`
            : home
              ? "Aradığınız kelime"
              : state.result && hits.length > 0 && summary(state.result)}
        </div>
        <div className="searchbox">
          <SearchIcon />
          <input
            ref={search.input}
            type="text"
            role="combobox"
            aria-label="Belgelerde ara"
            aria-controls="results"
            aria-expanded={hits.length > 0}
            aria-activedescendant={selected ? lineId(selected.fileId, index) : undefined}
            autoComplete="off"
            spellCheck={false}
            placeholder="örneğin tazminat"
            value={query}
            onChange={(e) => search.setQuery(e.target.value)}
            onKeyDown={(e) => (e.key === "Escape" ? search.clear() : keys(e))}
          />
          {query && (
            <button type="button" className="round" aria-label="Aramayı temizle" onClick={search.clear}>
              <CloseIcon />
            </button>
          )}
          <button type="button" className="round" aria-label="Ayarlar" title="Ayarlar" onClick={() => setPanel("settings")}>
            <SettingsIcon />
          </button>
        </div>
        {scanning && <Progress scan={scan} />}
      </header>

      <main ref={search.list} className="list">
        {home ? (
          <Home data={homeData} search={search} onUnreadable={() => setPanel("unreadable")} />
        ) : state.error ? (
          <div className="axis row"><span /><p className="error" role="alert">{state.error}</p></div>
        ) : !state.result ? (
          <div className="axis row wait"><span /><p>Aranıyor…</p></div>
        ) : hits.length === 0 ? (
          <div className="nothing">
            <div className="axis row">
              <span>Hiçbir belgede</span>
              <p role="status"><strong>geçmiyor.</strong> Eki atıp kelimenin kökünü yazmayı deneyin.</p>
            </div>
          </div>
        ) : (
          <Lines
            hits={hits}
            linesOf={linesOf}
            selectedId={selected?.fileId ?? null}
            index={index}
            onPick={pick}
            onOpen={search.open}
            onShowAll={showAll}
            onKeyDown={keys}
          />
        )}
        {!home && state.result && scan !== null && scan.unreadable > 0 && (
          <div className="axis row tail">
            <span>{scan.unreadable.toLocaleString("tr-TR")} belgenin</span>
            <p>
              <button type="button" className="text" onClick={() => setPanel("unreadable")}>yalnızca adına bakılabildi</button>
            </p>
          </div>
        )}
      </main>

      <UpdateNotice updater={updater} hold={!home} />
      {selected && !home && (
        <Tray
          hit={selected}
          snippet={linesOf(selected)[index] ?? null}
          error={search.actionError ?? allError}
          onOpen={() => search.open(selected.fileId)}
          onReveal={() => search.reveal(selected.path)}
        />
      )}
      {panel && <Drawer scan={scan} updater={updater} unreadable={panel === "unreadable"} onClose={() => setPanel(null)} />}
    </div>
  );
}

export default SearchScreen;
