import { useEffect, useState } from "react";
import { onIndexChanged, scanStart } from "./api";
import { createRescan } from "./rescan";

// Dizin her değiştiğinde artan sayı. Etki bağımlılığı olarak kullanılır.
export function useIndexVersion(): number {
  const [version, setVersion] = useState(0);

  useEffect(() => {
    const unlisten = onIndexChanged(() => setVersion((v) => v + 1));
    return () => {
      unlisten.then((stop) => stop()).catch(() => {});
    };
  }, []);

  return version;
}

export function useRescanOnFocus(enabled: boolean) {
  const [rescan] = useState(() => createRescan(scanStart));

  useEffect(() => {
    if (!enabled) return;
    const onReturn = () => {
      if (document.visibilityState === "visible") rescan();
    };
    window.addEventListener("focus", onReturn);
    document.addEventListener("visibilitychange", onReturn);
    return () => {
      window.removeEventListener("focus", onReturn);
      document.removeEventListener("visibilitychange", onReturn);
    };
  }, [enabled, rescan]);
}
