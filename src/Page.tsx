import { ReactNode } from "react";

// Ayarlar ve Okunamayanlar ekranlarının ortak çerçevesi.
function Page({ title, onBack, children }: { title: string; onBack: () => void; children: ReactNode }) {
  return (
    <main className="page">
      <button type="button" className="link" autoFocus onClick={onBack}>← Aramaya dön</button>
      <h1>{title}</h1>
      {children}
    </main>
  );
}

export default Page;
