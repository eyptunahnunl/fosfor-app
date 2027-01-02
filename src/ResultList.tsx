import { KeyboardEvent, useLayoutEffect } from "react";
import { SearchHit } from "./api";
import { dateLabel, KIND_NAMES } from "./text";
import { rowId } from "./useSearch";
import FileIcon from "./FileIcon";

const ROW = 62; // App.css içindeki --row ile aynı

interface Props {
  hits: SearchHit[];
  selectedId: number | null;
  onSelect: (fileId: number) => void;
  onOpen: (fileId: number) => void;
  onKeyDown: (event: KeyboardEvent) => void;
}

function ResultList({ hits, selectedId, onSelect, onOpen, onKeyDown }: Props) {
  const index = hits.findIndex((h) => h.fileId === selectedId);

  useLayoutEffect(() => {
    if (selectedId !== null) document.getElementById(rowId(selectedId))?.scrollIntoView({ block: "nearest" });
  }, [selectedId]);

  return (
    <div className="results">
      {/* Seçili belgenin sekmesi. Satırlar eşit boyda olduğu için yalnızca transform ile kayar. */}
      {index >= 0 && <div className="tab" style={{ transform: `translateY(${index * ROW}px)` }} />}
      <ul
        id="results"
        role="listbox"
        aria-label="Bulunan belgeler"
        aria-activedescendant={selectedId === null ? undefined : rowId(selectedId)}
        tabIndex={0}
        onKeyDown={onKeyDown}
      >
        {hits.map((hit) => (
          <li
            key={hit.fileId}
            id={rowId(hit.fileId)}
            data-row
            role="option"
            aria-selected={hit.fileId === selectedId}
            title={hit.path}
            onClick={() => onSelect(hit.fileId)}
            onDoubleClick={() => onOpen(hit.fileId)}
          >
            <FileIcon kind={hit.kind} />
            <span className="names">
              <span>{hit.name}</span>
              <small>
                {KIND_NAMES[hit.kind]}, {dateLabel(hit.modifiedMs)}
              </small>
            </span>
            <span className="times" title={hit.nameOnly ? "Yalnızca dosya adı eşleşti" : undefined}>
              {hit.nameOnly ? "adında" : `${hit.matchCount.toLocaleString("tr-TR")} kez`}
            </span>
          </li>
        ))}
      </ul>
    </div>
  );
}

export default ResultList;
