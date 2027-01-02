import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { preview, PreviewSnippet, SearchHit } from "./api";
import { dayLabel, folderLabel, hasParagraph, KIND_NAMES, placeLabel } from "./text";
import { rowId, Search } from "./useSearch";
import { useGlide } from "./useGlide";
import FileIcon from "./FileIcon";
import { COPY_KEY, useQuote } from "./useQuote";
import { CheckIcon } from "./icons";
import Marked from "./Marked";

// Seçilen belge listede olduğu yerde açılır. Açılan bölümde düğme olduğu için liste
// "listbox" değil "grid"dir.
function ResultList({ search }: { search: Search }) {
  const { hits, selected, select, open, handleKeys } = search;
  const rows = useRef<HTMLUListElement>(null);
  const selectedId = selected?.fileId ?? null;
  useGlide(rows, [selectedId, hits], search.holding);

  useLayoutEffect(() => {
    if (selectedId !== null) document.getElementById(rowId(selectedId))?.scrollIntoView({ block: "nearest" });
  }, [selectedId]);

  return (
    <ul
      id="results"
      ref={rows}
      role="grid"
      aria-label="Bulunan belgeler"
      aria-activedescendant={selectedId === null ? undefined : rowId(selectedId)}
      tabIndex={0}
      onKeyDown={(e) => e.target === e.currentTarget && handleKeys(e)}
    >
      {hits.map((hit) => (
        <li
          key={hit.fileId}
          id={rowId(hit.fileId)}
          data-row
          role="row"
          aria-selected={hit.fileId === selectedId}
          onClick={() => select(hit.fileId)}
          onDoubleClick={() => open(hit.fileId)}
        >
          <div role="gridcell">
            <h2>
              <FileIcon kind={hit.kind} />
              <span title={hit.name}>{hit.name}</span>
            </h2>
            <p className="meta" title={hit.path}>
              {KIND_NAMES[hit.kind]}, {dayLabel(hit.modifiedMs)}, {folderLabel(hit.path)}
            </p>
          </div>
          {hit.fileId === selectedId ? (
            <Opened hit={hit} search={search} />
          ) : (
            <div role="gridcell" className="first">
              {hit.nameOnly ? <p>Yalnızca adında geçiyor.</p> : hit.snippets[0] && <p><Marked {...hit.snippets[0]} /></p>}
            </div>
          )}
        </li>
      ))}
    </ul>
  );
}

// Arama yanıtındaki cümleler hemen görünür. Kopyalanacak metinler ve kalan cümleler
// arkadan gelir; kalanlar istenince gösterilir, böylece liste kendiliğinden zıplamaz.
function Opened({ hit, search }: { hit: SearchHit; search: Search }) {
  const [all, setAll] = useState<{ query: string; snippets: PreviewSnippet[] } | null>(null);
  const [wanted, setWanted] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const query = search.state.query;

  useEffect(() => {
    if (hit.nameOnly) return;
    let stale = false;
    preview(hit.fileId, query).then(
      (snippets) => {
        if (stale) return;
        setAll({ query, snippets });
        setError(null);
      },
      (reason) => !stale && setError(String(reason)),
    );
    return () => {
      stale = true;
    };
  }, [hit, query]); // arama yenilenince belge değişmiş olabilir, cümleler yeniden alınır

  // Eski sorgunun cümleleri yenisinin altında görünmesin.
  const loaded = all?.query === query ? all.snippets : null;
  const ready = loaded && !wanted ? loaded.slice(0, hit.snippets.length) : loaded;
  const snippets = ready ?? hit.snippets;
  const quote = useQuote(hit, ready, search);
  const shown = hit.snippets.reduce((sum, s) => sum + s.highlights.length, 0);

  return (
    <div role="gridcell" className="opened">
      {hit.nameOnly ? (
        <p>
          {hit.kind === "pdf" && "Bu PDF'in içindeki yazı aranamıyor olabilir (örneğin taranmış belge). "}
          Yalnızca dosya adı eşleşti.
        </p>
      ) : (
        <ol>
          {snippets.map((snippet, i) => (
            <li key={i} {...quote.sentence(i)}>
              <p><Marked {...snippet} /></p>
              <div className="source">
                <span className="where" id={`where-${i}`}>{placeLabel(snippet.place)}</span>
                {ready && (
                  <button type="button" className="text copy" aria-describedby={`where-${i}`} {...quote.button(i, "sentence")}>
                    Kopyala
                  </button>
                )}
                {ready && hasParagraph(ready[i]) && (
                  <button type="button" className="text copy" aria-describedby={`where-${i}`} {...quote.button(i, "paragraph")}>
                    Paragrafı kopyala
                  </button>
                )}
                {quote.done?.index === i && (
                  // Duyuruyu aşağıdaki "status" yapar; burası yalnızca görünür.
                  <span key={quote.done.turn} className="copied" aria-hidden="true">
                    <CheckIcon />
                    {quote.done.message}
                  </span>
                )}
                {quote.error?.index === i && <span className="error" role="alert">{quote.error.message}</span>}
              </div>
            </li>
          ))}
        </ol>
      )}
      <span className="unseen" role="status">
        {quote.done && <span key={quote.done.turn}>{quote.done.message}</span>}
      </span>
      {!wanted && hit.matchCount > shown && (
        <button type="button" className="text" onClick={() => setWanted(true)}>
          {hit.matchCount.toLocaleString("tr-TR")} eşleşmenin hepsini göster
        </button>
      )}
      {(error ?? search.actionError) && <p className="error" role="alert">{error ?? search.actionError}</p>}
      <div className="actions">
        <button type="button" className="primary" onClick={() => search.open(hit.fileId)}>Belgeyi aç</button>
        <button type="button" className="text" onClick={() => search.reveal(hit.path)}>Klasörde göster</button>
        <span className="hint" aria-hidden="true">Enter açar, {!hit.nameOnly && `${COPY_KEY} kopyalar, `}↑ ↓ gezinir</span>
      </div>
    </div>
  );
}

export default ResultList;
