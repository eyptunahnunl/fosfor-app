import { useEffect, useState } from "react";
import { onScanProgress, ScanStatus, scanStatus } from "./api";

// Tarama durumu: açılışta bir kez sorulur, sonrası scan-progress olayından gelir.
export function useScanStatus(): ScanStatus | null {
  const [status, setStatus] = useState<ScanStatus | null>(null);

  useEffect(() => {
    let stopped = false;
    const unlisten = onScanProgress((next) => !stopped && setStatus(next));
    unlisten
      .then(scanStatus)
      // Olay daha önce geldiyse eski yanıt onun üstüne yazılmaz.
      .then((first) => !stopped && setStatus((current) => current ?? first))
      .catch(() => {}); // Durum bilinmiyorsa ilerleme gösterilmez.
    return () => {
      stopped = true;
      unlisten.then((stop) => stop()).catch(() => {});
    };
  }, []);

  return status;
}
