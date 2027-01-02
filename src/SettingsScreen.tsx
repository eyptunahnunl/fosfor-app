import type { ScanStatus } from "./api";
import { folderName, scanMessage, updateMessage } from "./text";
import { useFolders } from "./useFolders";
import type { Updater } from "./useUpdater";
import Page from "./Page";
import ThemeChoice from "./ThemeChoice";

interface Props {
  scan: ScanStatus | null;
  updater: Updater;
  onClose: () => void;
  onUnreadable: () => void;
}

// Her bölümün adı, belge kâğıdındaki sayfa numaraları gibi kenar boşluğunda durur.
function SettingsScreen({ scan, updater: { update, check, install }, onClose, onUnreadable }: Props) {
  const { folders, known, version, error, rescan, remove, add } = useFolders(scan);
  const scanning = scan?.state === "scanning";

  return (
    <Page title="Ayarlar" onClose={onClose}>
      <section>
        <h3>Klasörler</h3>
        <div>
          {folders?.map((folder) => {
            const name = folderName(folder.path, known);
            return (
              <div className="line" key={folder.id}>
                <span className="grow" title={folder.path}>
                  {name}
                  <small>
                    {folder.fileCount.toLocaleString("tr-TR")} belge
                    {!folder.available && ", şu an erişilemiyor"}
                  </small>
                </span>
                <button type="button" className="plain" aria-label={`${name} klasörünü kaldır`} onClick={() => remove(folder.id)}>
                  Kaldır
                </button>
              </div>
            );
          })}
          {folders?.length === 0 && <p>Henüz klasör eklenmedi.</p>}
          <div className="actions">
            <button type="button" className="primary" onClick={add}>Klasör ekle</button>
            <button type="button" className="plain" disabled={scanning || !folders?.length} onClick={rescan}>
              {scanning ? `Taranıyor, ${scanMessage(scan)}` : "Yeniden tara"}
            </button>
          </div>
          <small>Klasörü kaldırmak içindeki dosyaları silmez.</small>
          {error && <p className="error" role="alert">{error}</p>}
        </div>
      </section>

      {scan && scan.unreadable > 0 && (
        <section>
          <h3>Okunamayanlar</h3>
          <div className="line">
            <span className="grow">{scan.unreadable.toLocaleString("tr-TR")} belge yalnızca adıyla bulunuyor</span>
            <button type="button" className="plain" onClick={onUnreadable}>Nedenlerini gör</button>
          </div>
        </section>
      )}

      <section>
        <h3>Görünüm</h3>
        <ThemeChoice />
      </section>

      <section>
        <h3>Güncelleme</h3>
        <div>
          <div className="line">
            <span className="grow" role="status">
              {updateMessage(update)}
              {version && <small>Kurulu sürüm {version}</small>}
            </span>
            {update.step === "available" ? (
              <button type="button" className="plain" onClick={install}>Güncelle</button>
            ) : (
              (update.step === "current" || update.step === "error") && (
                <button type="button" className="plain" onClick={check}>Yeniden denetle</button>
              )
            )}
          </div>
          <small>Belgeler bu bilgisayarda kalır. İnternete yalnızca güncelleme için bağlanılır.</small>
        </div>
      </section>
    </Page>
  );
}

export default SettingsScreen;
