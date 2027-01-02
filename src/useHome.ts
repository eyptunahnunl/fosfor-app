import { useEffect, useState } from "react";
import { ScanStatus } from "./api";
import { forgetSearches, loadHome, NO_HOME } from "./homeData";
import { useIndexVersion } from "./useIndex";

// Başlangıç görünümünün verisi; görünür oldukça, dizin değişince ve belge açılınca yenilenir.
export function useHome(visible: boolean, scan: ScanStatus | null, opened: number) {
  const [data, setData] = useState(NO_HOME);
  const indexVersion = useIndexVersion();

  useEffect(() => {
    if (!visible) return;
    loadHome((part) => setData((current) => ({ ...current, ...part })));
  }, [visible, scan?.state, indexVersion, opened]);

  const forget = () => forgetSearches(() => setData((current) => ({ ...current, searches: [] })));

  return { ...data, forget };
}

export type Home = ReturnType<typeof useHome>;
