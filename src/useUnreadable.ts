import { useEffect, useState } from "react";
import { listUnreadable, openFile, ScanStatus, UnreadableFile, UnreadableReason } from "./api";
import { REASONS } from "./text";
import { useIndexVersion } from "./useIndex";

// Okunamayan dosyalar, nedenlerine göre gruplanmış.
export function useUnreadable(scan: ScanStatus | null) {
  const [files, setFiles] = useState<UnreadableFile[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const indexVersion = useIndexVersion();

  useEffect(() => {
    listUnreadable().then(setFiles, (reason) => setError(String(reason)));
  }, [scan?.state, indexVersion]);

  function open(fileId: number) {
    setError(null);
    openFile(fileId).catch((reason) => setError(String(reason)));
  }

  const groups = (Object.keys(REASONS) as UnreadableReason[]).flatMap((reason) => {
    const found = files?.filter((f) => f.reason === reason) ?? [];
    return found.length ? [{ reason, files: found }] : [];
  });

  return { files, groups, error, open };
}
