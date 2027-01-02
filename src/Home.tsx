import { ScanStatus } from "./api";
import { dayLabel, scanMessage } from "./text";
import type { Home as HomeData } from "./useHome";
import type { Search } from "./useSearch";
import FileIcon from "./FileIcon";
import Progress from "./Progress";

const TIPS: [string, string][] = [
  ["tazminat", "tazminatı, tazminatının gibi ekli halleri de bulunur"],
  ["sozlesme", "Türkçe harf kullanmasanız da sözleşme bulunur"],
  ['"haklı neden"', "tırnak içinde yazınca kelimeler yan yana aranır"],
];

interface Props {
  data: HomeData;
  scan: ScanStatus | null;
  search: Search;
  onUnreadable: () => void;
}

// Sorgu yazılmadan önceki görünüm.
function Home({ data: { searches, files, index, forget }, scan, search, onUnreadable }: Props) {
  const fresh = searches.length === 0 && files.length === 0;

  return (
    <div className="column home">
      {fresh ? (
        <section className="tips" aria-labelledby="tips">
          <h2 id="tips">Şöyle arayabilirsiniz</h2>
          <ul>
            {TIPS.map(([query, text]) => (
              <li key={query}>
                <button type="button" onClick={() => search.searchFor(query)}>{query}</button>
                <span>{text}</span>
              </li>
            ))}
          </ul>
        </section>
      ) : (
        <div className="recent">
          {searches.length > 0 && (
            <section aria-labelledby="searches">
              <h2 id="searches">Son aramalar</h2>
              <ul>
                {searches.slice(0, 4).map(({ query, total }) => (
                  <li key={query}>
                    <button type="button" onClick={() => search.searchFor(query)}>
                      <span className="name">{query}</span>
                      <span className="side">{total.toLocaleString("tr-TR")} belge</span>
                    </button>
                  </li>
                ))}
              </ul>
              <button
                type="button"
                className="text forget"
                onClick={() => {
                  search.input.current?.focus(); // düğme kaybolunca odak boşa düşmesin
                  forget();
                }}
              >
                Son aramaları sil
              </button>
            </section>
          )}
          {files.length > 0 && (
            <section aria-labelledby="files">
              <h2 id="files">Son açtığınız belgeler</h2>
              <ul>
                {files.slice(0, 4).map(({ fileId, name, kind, path, openedMs }) => (
                  <li key={fileId}>
                    <button type="button" title={path} onClick={() => search.open(fileId)}>
                      <FileIcon kind={kind} />
                      <span className="name">{name}</span>
                      <span className="side">{dayLabel(openedMs)}</span>
                    </button>
                  </li>
                ))}
              </ul>
            </section>
          )}
        </div>
      )}
      {search.actionError && <p className="error" role="alert">{search.actionError}</p>}

      {scan?.state === "scanning" ? (
        <div className="ready">
          <Progress scan={scan} />
          <p>Belgeler okunuyor, {scanMessage(scan)} Şimdiden arayabilirsiniz.</p>
        </div>
      ) : (
        index && (
          <p className="ready">
            {index.indexed.toLocaleString("tr-TR")} belge aramaya hazır.
            {index.lastScanMs !== null && ` Son tarama ${dayLabel(index.lastScanMs)}.`}
            {index.unreadable > 0 && (
              <>
                {" "}
                <button type="button" className="text quiet" onClick={onUnreadable}>
                  {index.unreadable.toLocaleString("tr-TR")} tanesi yalnızca adıyla bulunur
                </button>
              </>
            )}
          </p>
        )
      )}
    </div>
  );
}

export default Home;
