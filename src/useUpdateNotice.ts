import { useState } from "react";
import type { Updater } from "./useUpdater";

// Arama ekranındaki güncelleme bildirimi. Açılıştaki denetim hatası burada gösterilmez,
// Ayarlar'da görünür.
export function useUpdateNotice({ update, install }: Updater) {
  const [later, setLater] = useState(false);
  const [started, setStarted] = useState(false);
  return {
    visible:
      (update.step === "available" && !later) ||
      update.step === "downloading" ||
      (update.step === "error" && started && !later),
    dismiss: () => setLater(true),
    install: () => {
      setStarted(true);
      install();
    },
  };
}
