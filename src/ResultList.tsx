import { KeyboardEvent } from "react";
import { DocKind, SearchHit } from "./api";
import { dateLabel, folderLabel } from "./text";

export const optionId = (fileId: number) => `result-${fileId}`;

const LETTERS: Record<DocKind, string> = { docx: "W", pdf: "P", udf: "U" };
const KIND_NAMES: Record<DocKind, string> = { docx: "Word", pdf: "PDF", udf: "UDF" };

interface Props {
  hits: SearchHit[];
  selectedId: number | null;
  onSelect: (fileId: number) => void;
  onOpen: (fileId: number) => void;
  onKeyDown: (event: KeyboardEvent) => void;
}

function ResultList({ hits, selectedId, onSelect, onOpen, onKeyDown }: Props) {
  return (
    <>
      <div className="row head" aria-hidden="true">
        <span>Ad</span>
        <span>Değiştirilme</span>
        <span className="count">Eşleşme</span>
      </div>
      <ul
        id="results"
        role="listbox"
        aria-label="Bulunan belgeler"
        aria-activedescendant={selectedId === null ? undefined : optionId(selectedId)}
        tabIndex={0}
        onKeyDown={onKeyDown}
      >
        {hits.map((hit) => (
          <li
            key={hit.fileId}
            id={optionId(hit.fileId)}
            role="option"
            aria-selected={hit.fileId === selectedId}
            className="row"
            onClick={() => onSelect(hit.fileId)}
            onDoubleClick={() => onOpen(hit.fileId)}
          >
            <span className="file">
              <span className={`icon ${hit.kind}`} role="img" aria-label={KIND_NAMES[hit.kind]}>
                {LETTERS[hit.kind]}
              </span>
              <span className="names">
                <span title={hit.name}>{hit.name}</span>
                <span className="folder" title={hit.path}>{folderLabel(hit.path)}</span>
              </span>
            </span>
            <span className="muted">{dateLabel(hit.modifiedMs)}</span>
            <span className="muted count">
              {hit.nameOnly ? (
                <span className="badge" title="Yalnızca dosya adı eşleşti">adında</span>
              ) : (
                hit.matchCount
              )}
            </span>
          </li>
        ))}
      </ul>
    </>
  );
}

export default ResultList;
