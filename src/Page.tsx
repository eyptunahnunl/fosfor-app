import { ReactNode, useEffect } from "react";
import { CloseIcon } from "./icons";

interface Props {
  title: string;
  lead?: string;
  onClose: () => void;
  children: ReactNode;
}

// Ayarlar ve Okunamayanlar'ın masadaki kâğıdı. Esc kapatır.
function Page({ title, lead, onClose, children }: Props) {
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => event.key === "Escape" && !event.defaultPrevented && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  return (
    <article className="sheet page">
      <header>
        <h2>{title}</h2>
        {lead && <p>{lead}</p>}
        <button type="button" className="round" aria-label="Kapat" title="Kapat (Esc)" autoFocus onClick={onClose}>
          <CloseIcon />
        </button>
      </header>
      {children}
    </article>
  );
}

export default Page;
