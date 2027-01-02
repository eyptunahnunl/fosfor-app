import { useEffect, useState } from "react";
import { listUnreadable, openFile, ScanStatus, UnreadableFile, UnreadableReason } from "./api";
import { folderLabel, REASON_TABS, REASONS } from "./text";
import { useIndexVersion } from "./useIndex";
import Page from "./Page";

function UnreadableScreen({ scan, onBack }: { scan: ScanStatus | null; onBack: () => void }) {
  const [files, setFiles] = useState<UnreadableFile[] | null>(null);
  const [filter, setFilter] = useState<UnreadableReason | null>(null);
  const [error, setError] = useState<string | null>(null);

  const indexVersion = useIndexVersion();

  useEffect(() => {
    listUnreadable().then(setFiles, (reason) => setError(String(reason)));
  }, [scan?.state, indexVersion]);

  const count = (reason: UnreadableReason) => files?.filter((f) => f.reason === reason).length ?? 0;
  const present = (Object.keys(REASONS) as UnreadableReason[]).filter((r) => count(r) > 0);
  const active = filter !== null && count(filter) > 0 ? filter : null;
  const shown = files?.filter((f) => active === null || f.reason === active) ?? [];

  function open(fileId: number) {
    setError(null);
    openFile(fileId).catch((reason) => setError(String(reason)));
  }

  const title = !files
    ? "Okunamayan dosyalar"
    : files.length === 0
      ? "Okunamayan dosya yok"
      : `${files.length.toLocaleString("tr-TR")} dosya okunamadı`;

  return (
    <Page title={title} onBack={onBack}>
      {error && <p className="error" role="alert">{error}</p>}
      {files && files.length > 0 && (
        <>
          <p className="muted">Bu dosyalar aramada yalnızca adlarıyla çıkar.</p>
          <div className="kinds" role="group" aria-label="Neden">
            <button type="button" aria-pressed={active === null} onClick={() => setFilter(null)}>
              Tümü {files.length}
            </button>
            {present.map((reason) => (
              <button key={reason} type="button" aria-pressed={active === reason} onClick={() => setFilter(reason)}>
                {REASON_TABS[reason]} {count(reason)}
              </button>
            ))}
          </div>
          <div className="card">
            {shown.map((file) => (
              <div className="line" key={file.fileId}>
                <span className="grow">
                  {file.name}
                  <span className="muted block" title={file.path}>{folderLabel(file.path)}</span>
                </span>
                <span className="muted reason">{REASONS[file.reason]}</span>
                <button type="button" aria-label={`${file.name} dosyasını aç`} onClick={() => open(file.fileId)}>
                  Aç
                </button>
              </div>
            ))}
          </div>
        </>
      )}
    </Page>
  );
}

export default UnreadableScreen;
