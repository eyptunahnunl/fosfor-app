import { useEffect, useState } from "react";
import { preview, SearchHit, Snippet } from "./api";
import { folderLabel, splitHighlights, whereLabel } from "./text";

interface Props {
  hit: SearchHit;
  query: string;
  error: string | null; // Aç veya Klasörde göster hatası
  onOpen: () => void;
  onReveal: () => void;
}

function Preview({ hit, query, error, onOpen, onReveal }: Props) {
  // Yeni yanıt gelene kadar arama sonucundaki cümleler gösterilir.
  const [snippets, setSnippets] = useState<Snippet[]>(hit.snippets);
  const [loadError, setLoadError] = useState<string | null>(null);

  useEffect(() => {
    let stale = false;
    preview(hit.fileId, query).then(
      (result) => {
        if (stale) return;
        setSnippets(result);
        setLoadError(null);
      },
      (reason) => !stale && setLoadError(String(reason)),
    );
    return () => {
      stale = true;
    };
  }, [hit.fileId, hit.modifiedMs, query]); // belge değiştiyse cümleler yeniden alınır

  return (
    <>
      <h2>{hit.name}</h2>
      <p className="folder">{folderLabel(hit.path)}</p>
      <div className="actions">
        <button type="button" className="primary" onClick={onOpen}>Aç</button>
        <button type="button" onClick={onReveal}>Klasörde göster</button>
      </div>
      {error && <p className="error" role="alert">{error}</p>}
      {loadError ? (
        <p className="error" role="alert">{loadError}</p>
      ) : hit.nameOnly ? (
        <p>
          {hit.kind === "pdf" && "Bu PDF'in içindeki yazı aranamıyor olabilir (örneğin taranmış belge). "}
          Yalnızca dosya adı eşleşti.
        </p>
      ) : (
        snippets.map((snippet, i) => (
          <div className="snippet" key={i}>
            <div className="where">{whereLabel(snippet)}</div>
            <p>
              {splitHighlights(snippet.text, snippet.highlights).map((segment, j) =>
                segment.hit ? <mark key={j}>{segment.text}</mark> : segment.text,
              )}
            </p>
          </div>
        ))
      )}
    </>
  );
}

export default Preview;
