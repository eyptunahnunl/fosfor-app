import { RecentFile } from "./api";
import { dayLabel, KIND_NAMES } from "./text";
import FileIcon from "./FileIcon";

function RecentFiles({ files, onOpen }: { files: RecentFile[]; onOpen: (fileId: number) => void }) {
  if (files.length === 0) {
    return <p className="note">Açtığınız belgeler burada durur. Başlamak için yukarıya bir kelime yazın.</p>;
  }
  return (
    <div className="recent">
      <h2 className="note">Son açtığınız belgeler</h2>
      <ul>
        {files.map(({ fileId, name, kind, path, openedMs }) => (
          <li key={fileId}>
            <button type="button" title={path} onClick={() => onOpen(fileId)}>
              <FileIcon kind={kind} />
              <span className="names">
                <span>{name}</span>
                <small>
                  {KIND_NAMES[kind]}, {dayLabel(openedMs)} açıldı
                </small>
              </span>
            </button>
          </li>
        ))}
      </ul>
    </div>
  );
}

export default RecentFiles;
