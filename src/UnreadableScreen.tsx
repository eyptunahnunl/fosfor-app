import type { ScanStatus } from "./api";
import { folderLabel, kindOf, REASON_HELP, REASONS } from "./text";
import { useUnreadable } from "./useUnreadable";
import FileIcon from "./FileIcon";
import Page from "./Page";

function UnreadableScreen({ scan, onBack }: { scan: ScanStatus | null; onBack: () => void }) {
  const { files, groups, error, open } = useUnreadable(scan);
  const title = files?.length === 0 ? "Bütün belgeler okundu" : "İçi okunamayan belgeler";

  return (
    <Page title={title} onBack={onBack}>
      {error && <p className="error" role="alert">{error}</p>}
      {groups.length > 0 && <p className="lead">Bunlar aramada yalnızca adlarıyla çıkar.</p>}
      {groups.map(({ reason, files }) => (
        <section key={reason} aria-labelledby={`r-${reason}`}>
          <h2 id={`r-${reason}`}>{REASONS[reason]}</h2>
          <p className="why">{REASON_HELP[reason]}</p>
          <div className="sheet">
            {files.map((file) => (
              <div className="line" key={file.fileId}>
                <FileIcon kind={kindOf(file.name)} />
                <span className="grow">
                  {file.name}
                  <small title={file.path}>{folderLabel(file.path)}</small>
                </span>
                <button type="button" className="text" aria-label={`${file.name} dosyasını aç`} onClick={() => open(file.fileId)}>
                  Aç
                </button>
              </div>
            ))}
          </div>
        </section>
      ))}
    </Page>
  );
}

export default UnreadableScreen;
