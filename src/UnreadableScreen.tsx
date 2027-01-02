import type { ScanStatus } from "./api";
import { folderLabel, REASON_HELP, REASONS } from "./text";
import { useUnreadable } from "./useUnreadable";
import Page from "./Page";

function UnreadableScreen({ scan, onClose }: { scan: ScanStatus | null; onClose: () => void }) {
  const { files, groups, error, open } = useUnreadable(scan);

  return (
    <Page
      title={files?.length === 0 ? "Bütün belgeler okundu" : "İçi okunamayan belgeler"}
      lead={groups.length > 0 ? "Bunlar aramada yalnızca adlarıyla çıkar." : undefined}
      onClose={onClose}
    >
      {error && <p className="error" role="alert">{error}</p>}
      {groups.map(({ reason, files }) => (
        <section key={reason}>
          <h3>{REASONS[reason]}</h3>
          <div>
            <p className="why">{REASON_HELP[reason]}</p>
            {files.map((file) => (
              <div className="line" key={file.fileId}>
                <span className="grow">
                  {file.name}
                  <small title={file.path}>{folderLabel(file.path)}</small>
                </span>
                <button type="button" className="plain" aria-label={`${file.name} dosyasını aç`} onClick={() => open(file.fileId)}>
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
