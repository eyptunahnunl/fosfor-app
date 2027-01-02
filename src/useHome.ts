import { useEffect, useState } from "react";
import {
  clearRecentSearches,
  indexSummary,
  IndexSummary,
  RecentFile,
  recentFiles,
  RecentSearch,
  recentSearches,
  ScanStatus,
} from "./api";
import { useIndexVersion } from "./useIndex";

// Başlangıç görünümünün verisi. Bu komutlar Rust tarafında henüz yok; hata verirlerse
// ilgili bölüm gösterilmez.
export function useHome(visible: boolean, scan: ScanStatus | null) {
  const [searches, setSearches] = useState<RecentSearch[]>([]);
  const [files, setFiles] = useState<RecentFile[]>([]);
  const [index, setIndex] = useState<IndexSummary | null>(null);
  const indexVersion = useIndexVersion();

  useEffect(() => {
    if (!visible) return;
    recentSearches().then(setSearches, () => {});
    recentFiles().then(setFiles, () => {});
    indexSummary().then(setIndex, () => {});
  }, [visible, scan?.state, indexVersion]);

  const forget = () => clearRecentSearches().then(() => setSearches([]), () => {});

  return { searches, files, index, forget };
}

export type Home = ReturnType<typeof useHome>;
