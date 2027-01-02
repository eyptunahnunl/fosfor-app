import { useLayoutEffect } from "react";
import { ScanStatus } from "./api";
import { scanMessage } from "./text";
import { CloseIcon, SearchIcon, SettingsIcon } from "./icons";
import { rowId, summary, useSearch } from "./useSearch";
import { useHome } from "./useHome";
import type { Updater } from "./useUpdater";
import Home from "./Home";
import ResultList from "./ResultList";
import UpdateNotice from "./UpdateNotice";

interface Props {
  active: boolean; // ekran görünürken true
  scan: ScanStatus | null;
  updater: Updater;
  onSettings: () => void;
  onUnreadable: () => void;
}

function SearchScreen({ active, scan, updater, onSettings, onUnreadable }: Props) {
  const search = useSearch(active, scan);
  const { state, hits, selected, query, home } = search;
  const homeData = useHome(active && home, scan, search.opened);
  const scanning = scan?.state === "scanning";

  // Ekran gizlenince kaydırma konumu sıfırlanır; dönünce seçili belge yeniden görünür yapılır.
  useLayoutEffect(() => {
    if (active && selected) document.getElementById(rowId(selected.fileId))?.scrollIntoView({ block: "nearest" });
  }, [active]);

  return (
    <div className="app" data-home={home || undefined}>
      <header className="top">
        {/* Kutu başlangıçta ortadadır, yazınca yukarı kayar. */}
        <div className="seek">
          <h1 id="ask">Hangi kelimeyi arıyorsunuz?</h1>
          <div className="searchbox">
            <SearchIcon />
            <input
              ref={search.input}
              type="text"
              role="combobox"
              aria-label="Belgelerde ara"
              aria-haspopup="grid"
              aria-controls={!home && hits.length > 0 ? "results" : undefined}
              aria-expanded={!home && hits.length > 0}
              aria-activedescendant={!home && selected ? rowId(selected.fileId) : undefined}
              autoComplete="off"
              spellCheck={false}
              placeholder="Belgelerin içinde ara"
              value={query}
              onChange={(e) => search.setQuery(e.target.value)}
              onKeyDown={(e) => (e.key === "Escape" ? search.clear() : search.handleKeys(e))}
            />
            {query && (
              <button type="button" className="round" aria-label="Aramayı temizle" onClick={search.clear}>
                <CloseIcon />
              </button>
            )}
          </div>
        </div>
        <button type="button" className="round settings" aria-label="Ayarlar" title="Ayarlar" onClick={onSettings}>
          <SettingsIcon />
        </button>
      </header>

      <main ref={search.list} className="scroll">
        {home ? (
          <Home data={homeData} scan={scan} search={search} onUnreadable={onUnreadable} />
        ) : (
          <div className="column">
            <p className="count">
              {/* Sürekli değişen tarama sayısı ekran okuyucuya duyurulmaz. */}
              <span role="status">{state.result && hits.length > 0 && summary(state.result)}</span>
              {scanning && ` Tarama sürüyor, ${scanMessage(scan)}`}
            </p>
            {state.error ? (
              <p className="error" role="alert">{state.error}</p>
            ) : !state.result ? (
              <p className="wait">Aranıyor…</p>
            ) : hits.length === 0 ? (
              <div className="nothing">
                <h2 role="status">Bu kelime hiçbir belgede geçmiyor</h2>
                <p>Eki atıp yalnızca kökünü yazmayı deneyin: “tazminatının” yerine “tazminat”.</p>
                {scan && scan.unreadable > 0 && (
                  <p>
                    {scan.unreadable.toLocaleString("tr-TR")} belgenin içi okunamadığı için yalnızca adına bakıldı.{" "}
                    <button type="button" className="text" onClick={onUnreadable}>Bu belgeleri gör</button>
                  </p>
                )}
              </div>
            ) : (
              <ResultList search={search} />
            )}
          </div>
        )}
      </main>
      {/* Sonuçların üstünü örtmesin diye hazır sürüm yalnızca başlangıçta duyurulur. */}
      <UpdateNotice updater={updater} hold={!home} />
    </div>
  );
}

export default SearchScreen;
