import { KeyboardEvent, useState } from "react";
import { ScanStatus } from "./api";
import { scanMessage } from "./text";
import { CloseIcon, SearchIcon, SettingsIcon } from "./icons";
import { rowId, summary, useSearch } from "./useSearch";
import { useHome } from "./useHome";
import type { Updater } from "./useUpdater";
import Progress from "./Progress";
import Reader from "./Reader";
import RecentFiles from "./RecentFiles";
import ResultList from "./ResultList";
import SettingsScreen from "./SettingsScreen";
import UnreadableScreen from "./UnreadableScreen";
import UpdateNotice from "./UpdateNotice";
import Welcome from "./Welcome";

type View = "read" | "settings" | "unreadable";

// Solda arama ve belge listesi, sağda masa. Ayarlar ve okunamayanlar da masada açılır;
// arama kutusu ve liste hep yerinde kalır.
function SearchScreen({ scan, updater }: { scan: ScanStatus | null; updater: Updater }) {
  const [view, setView] = useState<View>("read");
  const search = useSearch(true, scan);
  const { state, hits, selected, query, home } = search;
  const homeData = useHome(home, scan);
  const scanning = scan?.state === "scanning";

  function toReading() {
    setView("read");
    search.input.current?.focus();
  }

  function keys(event: KeyboardEvent) {
    if (view !== "read" && (event.key === "ArrowDown" || event.key === "ArrowUp")) setView("read");
    search.handleKeys(event);
  }

  function onEscape() {
    if (view === "read") search.clear();
    else toReading();
  }

  return (
    <div className="app">
      <div className="rail">
        <div className="searchbox">
          <SearchIcon />
          <input
            ref={search.input}
            type="text"
            role="combobox"
            aria-label="Belgelerde ara"
            aria-controls="results"
            aria-expanded={hits.length > 0}
            aria-activedescendant={selected ? rowId(selected.fileId) : undefined}
            autoComplete="off"
            spellCheck={false}
            placeholder="Belgelerde ara"
            value={query}
            onChange={(e) => {
              setView("read");
              search.setQuery(e.target.value);
            }}
            onKeyDown={(e) => (e.key === "Escape" ? onEscape() : keys(e))}
          />
          {query && (
            <button type="button" className="round" aria-label="Aramayı temizle" onClick={search.clear}>
              <CloseIcon />
            </button>
          )}
        </div>

        <section ref={search.list} className="shelf" aria-label={home ? "Son açılanlar" : "Sonuçlar"}>
          <div className="ltr">
            {home ? (
              <RecentFiles files={homeData.files} onOpen={search.open} />
            ) : state.error ? (
              <p className="note">Arama yapılamadı.</p>
            ) : !state.result ? (
              <p className="note wait">Aranıyor…</p>
            ) : hits.length === 0 ? (
              <p className="note" role="status">Hiçbir belgede geçmiyor.</p>
            ) : (
              <>
                <p className="note" role="status">{summary(state.result)}</p>
                <ResultList
                  hits={hits}
                  selectedId={selected?.fileId ?? null}
                  onSelect={(id) => {
                    setView("read");
                    search.select(id);
                  }}
                  onOpen={search.open}
                  onKeyDown={keys}
                />
              </>
            )}
            {!home && state.result && scan !== null && scan.unreadable > 0 && (
              <button type="button" className="unread" onClick={() => setView("unreadable")}>
                {scan.unreadable.toLocaleString("tr-TR")} belgenin yalnızca adına bakılabildi
              </button>
            )}
          </div>
        </section>

        <UpdateNotice updater={updater} />
        <footer>
          <button
            type="button"
            className="round"
            aria-label="Ayarlar"
            title="Ayarlar"
            aria-pressed={view === "settings"}
            onClick={() => (view === "settings" ? toReading() : setView("settings"))}
          >
            <SettingsIcon />
          </button>
          {scanning ? (
            <div className="status" role="status">
              <Progress scan={scan} />
              <span>Belgeler okunuyor, {scanMessage(scan)}</span>
            </div>
          ) : (
            <span className="status">
              {homeData.index && `${homeData.index.indexed.toLocaleString("tr-TR")} belge aramaya hazır`}
            </span>
          )}
        </footer>
      </div>

      <main className="desk">
        <h1 className="hidden">Fosfor belge arama</h1>
        {view === "settings" ? (
          <SettingsScreen scan={scan} updater={updater} onClose={toReading} onUnreadable={() => setView("unreadable")} />
        ) : view === "unreadable" ? (
          <UnreadableScreen scan={scan} onClose={toReading} />
        ) : selected && !home ? (
          <Reader
            key={selected.fileId}
            hit={selected}
            query={state.query}
            error={search.actionError}
            onOpen={() => search.open(selected.fileId)}
            onReveal={() => search.reveal(selected.path)}
          />
        ) : state.error ? (
          <article className="sheet">
            <header>
              <h2>Arama yapılamadı</h2>
              <p className="error" role="alert">{state.error}</p>
            </header>
          </article>
        ) : (
          <Welcome
            missing={!home && state.result !== null && hits.length === 0}
            searches={homeData.searches}
            error={search.actionError}
            onSearch={search.searchFor}
            onForget={homeData.forget}
          />
        )}
      </main>
    </div>
  );
}

export default SearchScreen;
