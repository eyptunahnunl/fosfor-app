import type { ScanStatus } from "./api";
import { folderName, scanMessage, unsupportedMessage, updateMessage } from "./text";
import { useFolders } from "./useFolders";
import type { Updater } from "./useUpdater";
import Page from "./Page";
import Progress from "./Progress";
import ThemeChoice from "./ThemeChoice";

interface Props {
  scan: ScanStatus | null;
  updater: Updater;
  onBack: () => void;
  onUnreadable: () => void;
}

function SettingsScreen({ scan, updater: { update, check, install }, onBack, onUnreadable }: Props) {
  const { folders, known, version, unsupported, error, rescan, remove, add } = useFolders(scan);
  const scanning = scan?.state === "scanning";

  return (
    <Page title="Ayarlar" onBack={onBack}>
      <section aria-labelledby="s-folders">
        <h2 id="s-folders">Aranan klasörler</h2>
        <div className="sheet">
          {folders?.map((folder) => {
            const name = folderName(folder.path, known);
            return (
              <div className="line" key={folder.id}>
                <span className="grow" title={folder.path}>
                  {name}
                  {!folder.available && <small>Şu an erişilemiyor, eski kayıtlar aranıyor</small>}
                </span>
                <span className="side">{folder.fileCount.toLocaleString("tr-TR")} belge</span>
                <button type="button" className="text" aria-label={`${name} klasörünü kaldır`} onClick={() => remove(folder.id)}>
                  Kaldır
                </button>
              </div>
            );
          })}
          {folders?.length === 0 && <div className="line">Henüz klasör eklenmedi.</div>}
          <div className="line">
            <button type="button" className="primary" onClick={add}>Klasör ekle</button>
            <button type="button" className="text" disabled={scanning || !folders?.length} onClick={rescan}>Yeniden tara</button>
            <span className="grow end">Kaldırmak dosyaları silmez.</span>
          </div>
          {scanning && (
            <div className="line">
              <Progress scan={scan} />
              <span className="side">{scanMessage(scan)}</span>
            </div>
          )}
        </div>
        {error && <p className="error" role="alert">{error}</p>}
        {scan && scan.unreadable > 0 && (
          <p className="below">
            {scan.unreadable.toLocaleString("tr-TR")} belgenin içi okunamadı.{" "}
            <button type="button" className="text" onClick={onUnreadable}>Nedenlerini gör</button>
          </p>
        )}
      </section>

      {unsupported.length > 0 && (
        <section aria-labelledby="s-unsupported">
          <h2 id="s-unsupported">Henüz aranmayan dosyalar</h2>
          <div className="sheet line">
            <p className="grow">{unsupportedMessage(unsupported)}</p>
          </div>
        </section>
      )}

      <section aria-labelledby="s-theme">
        <h2 id="s-theme">Görünüm</h2>
        <ThemeChoice />
      </section>

      <section aria-labelledby="s-update">
        <h2 id="s-update">Güncelleme</h2>
        <div className="sheet line">
          <span className="grow" role="status">
            {updateMessage(update)}
            {version && <small>Kurulu sürüm {version}</small>}
          </span>
          {update.step === "available" ? (
            <button type="button" className="primary" onClick={install}>Güncelle</button>
          ) : (
            (update.step === "current" || update.step === "error") && (
              <button type="button" className="text" onClick={check}>Yeniden denetle</button>
            )
          )}
        </div>
        <p className="below">Belgeler bu bilgisayarda kalır. İnternete yalnızca güncelleme için bağlanılır.</p>
      </section>
    </Page>
  );
}

export default SettingsScreen;
