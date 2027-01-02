import { useEffect, useState } from "react";
import { preview, previewContext, SearchHit, Snippet, Surrounding } from "./api";
import { dayLabel, folderLabel, whereLabel } from "./text";
import Marked from "./Marked";

interface Props {
  hit: SearchHit;
  query: string;
  error: string | null; // Aç veya Klasörde göster hatası
  onOpen: () => void;
  onReveal: () => void;
}

interface Passages {
  snippets: Snippet[];
  around: Surrounding[];
}

// Seçili belgenin kâğıdı: eşleşen cümleler, çevrelerindeki metinle birlikte.
function Reader({ hit, query, error, onOpen, onReveal }: Props) {
  // Cümleler ve çevreleri birlikte gelince çizilir; kâğıt iki kez yer değiştirmez.
  const [passages, setPassages] = useState<Passages | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);

  useEffect(() => {
    let stale = false;
    Promise.all([preview(hit.fileId, query), previewContext(hit.fileId, query).catch(() => [])]).then(
      ([snippets, around]) => {
        if (stale) return;
        setPassages({ snippets, around });
        setLoadError(null);
      },
      (reason) => !stale && setLoadError(String(reason)),
    );
    return () => {
      stale = true;
    };
  }, [hit.fileId, hit.modifiedMs, query]); // belge değiştiyse cümleler yeniden alınır

  return (
    <article className="sheet">
      <header>
        <h2>{hit.name}</h2>
        <p title={hit.path}>{folderLabel(hit.path)}, {dayLabel(hit.modifiedMs)} değiştirildi</p>
        <div className="actions">
          <button type="button" className="primary" onClick={onOpen}>Belgeyi aç</button>
          <button type="button" className="plain" onClick={onReveal}>Klasörde göster</button>
          <span className="hint" aria-hidden="true">Enter açar, ↑ ↓ gezinir</span>
        </div>
        {error && <p className="error" role="alert">{error}</p>}
      </header>

      {loadError ? (
        <p className="error" role="alert">{loadError}</p>
      ) : hit.nameOnly ? (
        <p className="only">
          {hit.kind === "pdf" && "Bu PDF'in içindeki yazı aranamıyor olabilir (örneğin taranmış belge). "}
          Yalnızca dosya adı eşleşti.
        </p>
      ) : (
        passages && (
          <div className="passages">
            {passages.snippets.map((snippet, i) => (
              <section key={i}>
                <h3>{whereLabel(snippet)}</h3>
                <p>
                  {passages.around[i] && <span className="around">{passages.around[i].before} </span>}
                  <Marked {...snippet} />
                  {passages.around[i] && <span className="around"> {passages.around[i].after}</span>}
                </p>
              </section>
            ))}
          </div>
        )
      )}
    </article>
  );
}

export default Reader;
