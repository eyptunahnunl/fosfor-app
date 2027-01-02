import { KeyboardEvent, useLayoutEffect } from "react";
import { SearchHit, Snippet } from "./api";
import { dayLabel, folderLabel, splitAround, whereLabel } from "./text";
import { rowId } from "./useSearch";
import FileIcon from "./FileIcon";

export const lineId = (fileId: number, index: number) => `line-${fileId}-${index}`;

interface Props {
  hits: SearchHit[];
  linesOf: (hit: SearchHit) => Snippet[];
  selectedId: number | null;
  index: number; // seçili belgenin seçili satırı
  onPick: (fileId: number, index: number) => void;
  onOpen: (fileId: number) => void;
  onShowAll: (hit: SearchHit) => void;
  onKeyDown: (event: KeyboardEvent) => void;
}

// Her satır bir cümle; aranan kelime bütün satırlarda aynı hizadadır.
function Lines({ hits, linesOf, selectedId, index, onPick, onOpen, onShowAll, onKeyDown }: Props) {
  useLayoutEffect(() => {
    if (selectedId === null) return;
    // İlk satırda belgenin başlığı da görünsün.
    if (index === 0) document.getElementById(`name-${selectedId}`)?.scrollIntoView({ block: "nearest" });
    document.getElementById(lineId(selectedId, index))?.scrollIntoView({ block: "nearest" });
  }, [selectedId, index]);

  return (
    <div
      id="results"
      role="listbox"
      aria-label="Kelimenin geçtiği cümleler"
      aria-activedescendant={selectedId === null ? undefined : lineId(selectedId, index)}
      tabIndex={0}
      onKeyDown={(e) => e.target === e.currentTarget && onKeyDown(e)}
    >
      {hits.map((hit) => {
        const lines = linesOf(hit);
        const shown = lines.reduce((sum, s) => sum + s.highlights.length, 0);
        const option = (i: number) => ({
          id: lineId(hit.fileId, i),
          role: "option",
          "aria-selected": hit.fileId === selectedId && i === index,
          onClick: () => onPick(hit.fileId, i),
          onDoubleClick: () => onOpen(hit.fileId),
        });
        return (
          <section key={hit.fileId} id={rowId(hit.fileId)} data-row role="group" aria-labelledby={`name-${hit.fileId}`}>
            <div className="doc" id={`name-${hit.fileId}`} title={hit.path} onClick={() => onPick(hit.fileId, 0)}>
              <FileIcon kind={hit.kind} />
              <strong>{hit.name}</strong>
              <span>{folderLabel(hit.path)}, {dayLabel(hit.modifiedMs)}</span>
            </div>
            <div className="lines">
              {hit.nameOnly ? (
                <div className="axis line" {...option(0)}>
                  <span className="before"><span>Yalnızca belgenin </span></span>
                  <span className="after">adında geçiyor</span>
                </div>
              ) : (
                lines.map((snippet, i) => {
                  const { left, hit: word, right } = splitAround(snippet.text, snippet.highlights);
                  return (
                    <div className="axis line" key={i} {...option(i)}>
                      <span className="where">{whereLabel(snippet)}</span>
                      <span className="before"><span>{left}</span></span>
                      <span className="after">
                        <mark>{word}</mark>
                        {right.map((s, j) => (s.hit ? <mark key={j}>{s.text}</mark> : s.text))}
                      </span>
                    </div>
                  );
                })
              )}
            </div>
            {!hit.nameOnly && hit.matchCount > shown && (
              <div className="axis more" role="presentation">
                <span />
                <button type="button" className="text" tabIndex={-1} onClick={() => onShowAll(hit)}>
                  Bu belgedeki {hit.matchCount.toLocaleString("tr-TR")} eşleşmenin hepsini göster
                </button>
              </div>
            )}
          </section>
        );
      })}
    </div>
  );
}

export default Lines;
