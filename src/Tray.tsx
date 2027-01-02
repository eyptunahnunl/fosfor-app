import { useEffect, useState } from "react";
import { SearchHit, Snippet } from "./api";
import { quote, whereLabel } from "./text";
import Marked from "./Marked";

interface Props {
  hit: SearchHit;
  snippet: Snippet | null; // yalnızca adı eşleşen belgede null
  error: string | null;
  onOpen: () => void;
  onReveal: () => void;
}

// Seçili satırın tamamı ve belgeyle yapılacak işler.
function Tray({ hit, snippet, error, onOpen, onReveal }: Props) {
  const [copied, setCopied] = useState<"yes" | "failed" | null>(null);
  useEffect(() => setCopied(null), [hit.fileId, snippet]);

  function copy() {
    if (!snippet) return;
    navigator.clipboard.writeText(quote(hit.name, snippet)).then(
      () => setCopied("yes"),
      () => setCopied("failed"),
    );
  }

  return (
    <section className="tray" aria-label="Seçili cümle">
      <div className="full" key={`${hit.fileId}-${snippet?.page}-${snippet?.paragraph}-${snippet?.text}`}>
        {snippet ? (
          <p><Marked {...snippet} /></p>
        ) : (
          <p>
            {hit.kind === "pdf" && "Bu PDF'in içindeki yazı aranamıyor olabilir (örneğin taranmış belge). "}
            Yalnızca dosya adı eşleşti.
          </p>
        )}
        <small>{hit.name}{snippet && `, ${whereLabel(snippet).toLocaleLowerCase("tr-TR")}`}</small>
        {(error || copied === "failed") && (
          <p className="error" role="alert">{error ?? "Alıntı kopyalanamadı. Cümleyi seçip Ctrl+C ile kopyalayın."}</p>
        )}
      </div>
      <div className="actions">
        <button type="button" className="primary" onClick={onOpen}>
          Belgeyi aç <kbd aria-hidden="true">Enter</kbd>
        </button>
        {snippet && (
          <button type="button" className="text" onClick={copy}>
            <span role="status">{copied === "yes" ? "Kopyalandı" : "Alıntıyı kopyala"}</span>
          </button>
        )}
        <button type="button" className="text" onClick={onReveal}>Klasörde göster</button>
      </div>
    </section>
  );
}

export default Tray;
