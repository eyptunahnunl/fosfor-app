import { useState } from "react";
import { updateMessage } from "./text";
import type { Updater } from "./useUpdater";

// Arama ekranındaki şerit. Açılıştaki denetim hatası burada gösterilmez, Ayarlar'da görünür.
function UpdateBanner({ updater: { update, install } }: { updater: Updater }) {
  const [later, setLater] = useState(false);
  const [started, setStarted] = useState(false);
  const visible =
    (update.step === "available" && !later) ||
    update.step === "downloading" ||
    (update.step === "error" && started && !later);
  if (!visible) return null;

  return (
    <div className="banner" role="status">
      <span>{updateMessage(update)}</span>
      {update.step === "available" && (
        <button
          type="button"
          className="primary"
          onClick={() => {
            setStarted(true);
            install();
          }}
        >
          Güncelle
        </button>
      )}
      {update.step !== "downloading" && (
        <button type="button" onClick={() => setLater(true)}>
          {update.step === "error" ? "Kapat" : "Sonra"}
        </button>
      )}
    </div>
  );
}

export default UpdateBanner;
