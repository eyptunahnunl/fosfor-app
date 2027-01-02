import { useEffect, useState } from "react";
import { onIndexChanged, onScanProgress, ScanStatus, scanStatus } from "./api";

// Tarama durumu: açılışta ve dizin değişince sorulur, arada scan-progress olayından gelir.
export function useScanStatus(): ScanStatus | null {
  const [status, setStatus] = useState<ScanStatus | null>(null);

  useEffect(() => {
    let stopped = false;
    let events = 0;
    const unlisten = onScanProgress((next) => {
      events++;
      if (!stopped) setStatus(next);
    });
    // "Okunamadı" sayısı dizin değişince tarama olmadan da değişebilir.
    const unlistenIndex = onIndexChanged(() => {
      const before = events;
      scanStatus().then(
        // Bu sırada olay geldiyse o daha yenidir.
        (next) => !stopped && events === before && setStatus(next),
        () => {},
      );
    });
    unlisten
      .then(scanStatus)
      // Olay daha önce geldiyse eski yanıt onun üstüne yazılmaz.
      .then((first) => !stopped && setStatus((current) => current ?? first))
      .catch(() => {}); // Durum bilinmiyorsa ilerleme gösterilmez.
    return () => {
      stopped = true;
      unlisten.then((stop) => stop()).catch(() => {});
      unlistenIndex.then((stop) => stop()).catch(() => {});
    };
  }, []);

  return status;
}
