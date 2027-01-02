import { ReactNode, useEffect } from "react";
import { BackIcon } from "./icons";

interface Props {
  title: string;
  onBack: () => void;
  children: ReactNode;
}

// Ayarlar ve Okunamayanlar ekranlarının ortak çerçevesi. Esc geri döner.
function Page({ title, onBack, children }: Props) {
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => event.key === "Escape" && onBack();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  return (
    <main className="page">
      <header>
        <button type="button" className="round" aria-label="Geri dön" title="Geri dön (Esc)" autoFocus onClick={onBack}>
          <BackIcon />
        </button>
        <h1>{title}</h1>
      </header>
      {children}
    </main>
  );
}

export default Page;
