import { useEffect, useRef, useState } from "react";
import type { ScanStatus } from "./api";
import { folderLabel, folderName, REASON_HELP, REASONS, scanMessage, updateMessage } from "./text";
import { CloseIcon } from "./icons";
import { useFolders } from "./useFolders";
import { useUnreadable } from "./useUnreadable";
import type { Updater } from "./useUpdater";
import ThemeChoice from "./ThemeChoice";

const CLOSE_MS = 160; // App.css içindeki kapanış süresi

interface Props {
  scan: ScanStatus | null;
  updater: Updater;
  unreadable: boolean; // okunamayanlar açık gelsin
  onClose: () => void;
}

// Ayarlar ve okunamayanlar: sonuçların üstüne sağdan gelen çekmece. Odağı içeride tutmayı
// ve Esc'yi tarayıcının kendi <dialog> öğesi yapar.
function Drawer({ scan, updater: { update, check, install }, unreadable, onClose }: Props) {
  const dialog = useRef<HTMLDialogElement>(null);
  const reasons = useRef<HTMLElement>(null);
  const [closing, setClosing] = useState(false);
  const { folders, known, version, error, rescan, remove, add } = useFolders(scan);
  const { files, groups, error: openError, open } = useUnreadable(scan);
  const scanning = scan?.state === "scanning";

  useEffect(() => {
    if (!dialog.current?.open) dialog.current?.showModal();
  }, []);

  const loaded = files !== null && folders !== null;
  useEffect(() => {
    if (unreadable && loaded) reasons.current?.scrollIntoView({ block: "start" });
  }, [unreadable, loaded]);

  useEffect(() => {
    if (!closing) return;
    const timer = setTimeout(onClose, CLOSE_MS);
    return () => clearTimeout(timer);
  }, [closing]);

  return (
    <dialog
      ref={dialog}
      className="drawer"
      data-closing={closing || undefined}
      aria-labelledby="drawer-title"
      onCancel={(event) => {
        event.preventDefault();
        setClosing(true);
      }}
      onClick={(event) => event.target === event.currentTarget && setClosing(true)}
    >
      <div className="inside">
        <header>
          <h2 id="drawer-title">Ayarlar</h2>
          <button type="button" className="round" aria-label="Kapat" title="Kapat (Esc)" onClick={() => setClosing(true)}>
            <CloseIcon />
          </button>
        </header>

        <section>
          <h3>Aranan klasörler</h3>
          {folders?.map((folder) => {
            const name = folderName(folder.path, known);
            return (
              <div className="item" key={folder.id}>
                <span className="grow" title={folder.path}>
                  {name}
                  {!folder.available && <small>Şu an erişilemiyor</small>}
                </span>
                <span className="side">{folder.fileCount.toLocaleString("tr-TR")} belge</span>
                <button type="button" className="text" aria-label={`${name} klasörünü kaldır`} onClick={() => remove(folder.id)}>
                  Kaldır
                </button>
              </div>
            );
          })}
          {folders?.length === 0 && <p>Henüz klasör eklenmedi.</p>}
          <div className="actions">
            <button type="button" className="primary" onClick={add}>Klasör ekle</button>
            <button type="button" className="text" disabled={scanning || !folders?.length} onClick={rescan}>
              {scanning ? `Taranıyor, ${scanMessage(scan)}` : "Yeniden tara"}
            </button>
          </div>
          <small>Klasörü kaldırmak içindeki dosyaları silmez.</small>
          {error && <p className="error" role="alert">{error}</p>}
        </section>

        <section ref={reasons}>
          <h3>İçi okunamayan belgeler</h3>
          <p className="side">
            {groups.length > 0 ? "Bunlar aramada yalnızca adlarıyla çıkar." : files && "Yok, bütün belgeler okundu."}
          </p>
          {openError && <p className="error" role="alert">{openError}</p>}
          {groups.map(({ reason, files }) => (
            <details key={reason} open={unreadable}>
              <summary>
                <span className="grow">{REASONS[reason]}</span>
                <span className="side">{files.length.toLocaleString("tr-TR")} belge</span>
              </summary>
              <p className="side">{REASON_HELP[reason]}</p>
              {files.map((file) => (
                <div className="item" key={file.fileId}>
                  <span className="grow">
                    {file.name}
                    <small title={file.path}>{folderLabel(file.path)}</small>
                  </span>
                  <button type="button" className="text" aria-label={`${file.name} dosyasını aç`} onClick={() => open(file.fileId)}>
                    Aç
                  </button>
                </div>
              ))}
            </details>
          ))}
        </section>

        <section>
          <h3>Görünüm</h3>
          <ThemeChoice />
        </section>

        <section>
          <h3>Güncelleme</h3>
          <div className="item">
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
          <small>Belgeler bu bilgisayarda kalır. İnternete yalnızca güncelleme için bağlanılır.</small>
        </section>
      </div>
    </dialog>
  );
}

export default Drawer;
