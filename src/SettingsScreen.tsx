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
import { folderName, percentOf, scanMessage, updateMessage } from "./text";
import type { Updater } from "./useUpdater";
import { useIndexVersion } from "./useIndex";
import Page from "./Page";

interface Props {
  scan: ScanStatus | null;
  updater: Updater;
  onBack: () => void;
}

function SettingsScreen({ scan, updater: { update, check, install }, onBack }: Props) {
  const [folders, setFolders] = useState<Folder[] | null>(null);
  const [known, setKnown] = useState<DefaultFolder[]>([]);
  const [version, setVersion] = useState("");
  const [error, setError] = useState<string | null>(null);
  const scanning = scan?.state === "scanning";

  const load = useCallback(
    () => listFolders().then(setFolders, (reason) => setError(String(reason))),
    [],
  );

  const indexVersion = useIndexVersion();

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

  const add = () =>
    run(async () => {
      const path = await pickFolder();
      if (path === null) return;
      await addFolder(path);
      await scanStart();
    });

  return (
    <Page title="Ayarlar" onBack={onBack}>
      <h2>Aranan klasörler</h2>
      <div className="card">
        {folders?.map((folder) => {
          const name = folderName(folder.path, known);
          return (
            <div className="line" key={folder.id}>
              <span className="grow" title={folder.path}>
                {name}
                {!folder.available && <span className="muted block">Şu an erişilemiyor</span>}
              </span>
              <span className="muted">{folder.fileCount.toLocaleString("tr-TR")} belge</span>
              <button
                type="button"
                aria-label={`${name} klasörünü kaldır`}
                onClick={() => run(() => removeFolder(folder.id))}
              >
                Kaldır
              </button>
            </div>
          );
        })}
        {folders?.length === 0 && <div className="line">Henüz klasör eklenmedi.</div>}
        <div className="line">
          <span className="muted grow">Kaldırmak dosyaları silmez.</span>
          <button type="button" disabled={scanning || !folders?.length} onClick={() => run(scanStart)}>
            Yeniden tara
          </button>
          <button type="button" onClick={add}>Klasör ekle</button>
        </div>
      </div>
      {scanning && (
        <div role="status">
          <progress
            aria-label="Tarama ilerlemesi"
            value={percentOf(scan.done, scan.total) ?? undefined}
            max={100}
          />
          <span className="muted">{scanMessage(scan)}</span>
        </div>
      )}
      {error && <p className="error" role="alert">{error}</p>}

      <h2>Güncelleme</h2>
      <div className="card line">
        <span className="grow" role="status">
          {updateMessage(update)}
          {version && <span className="muted block">Kurulu sürüm {version}</span>}
        </span>
        {update.step === "available" ? (
          <button type="button" className="primary" onClick={install}>Güncelle</button>
        ) : (
          (update.step === "current" || update.step === "error") && (
            <button type="button" onClick={check}>Yeniden denetle</button>
          )
        )}
      </div>
      <p className="muted">Belgeler bu bilgisayarda kalır. İnternete yalnızca güncelleme için bağlanılır.</p>
    </Page>
  );
}

export default SettingsScreen;
