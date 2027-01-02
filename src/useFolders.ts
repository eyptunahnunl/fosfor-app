import { useCallback, useEffect, useState } from "react";
import {
  addFolder,
  appVersion,
  DefaultFolder,
  defaultFolders,
  Folder,
  listFolders,
  pickFolder,
  removeFolder,
  ScanStatus,
  scanStart,
} from "./api";
import { useIndexVersion } from "./useIndex";

// Ayarlar'daki klasör listesinin davranışı.
export function useFolders(scan: ScanStatus | null) {
  const [folders, setFolders] = useState<Folder[] | null>(null);
  const [known, setKnown] = useState<DefaultFolder[]>([]);
  const [version, setVersion] = useState("");
  const [error, setError] = useState<string | null>(null);
  const indexVersion = useIndexVersion();

  const load = useCallback(
    () => listFolders().then(setFolders, (reason) => setError(String(reason))),
    [],
  );

  // Tarama bitince ve dizin değişince dosya sayıları yenilenir.
  useEffect(() => {
    load();
  }, [load, scan?.state, indexVersion]);

  useEffect(() => {
    defaultFolders().then(setKnown, () => {});
    appVersion().then(setVersion, () => {});
  }, []);

  async function run(action: () => Promise<unknown>) {
    setError(null);
    try {
      await action();
    } catch (reason) {
      setError(String(reason));
    }
    await load();
  }

  return {
    folders,
    known,
    version,
    error,
    rescan: () => run(scanStart),
    remove: (id: number) => run(() => removeFolder(id)),
    add: () =>
      run(async () => {
        const path = await pickFolder();
        if (path === null) return;
        await addFolder(path);
        await scanStart();
      }),
  };
}
