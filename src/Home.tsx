import { ReactNode } from "react";
import { dayLabel } from "./text";
import type { Home as HomeData } from "./useHome";
import type { Search } from "./useSearch";

const TIPS: [string, string][] = [
  ["Ekli halleri de bulmak için kökünü yazın:", "tazminat"],
  ["Türkçe harf kullanmanız gerekmez:", "sozlesme"],
  ["Yan yana geçen kelimeler için tırnak kullanın:", '"haklı neden"'],
];

interface Props {
  data: HomeData;
  search: Search;
  onUnreadable: () => void;
}

// Sorgu yazılmadan önceki görünüm; sonuç satırlarıyla aynı eksene dizilir.
function Home({ data: { searches, files, index, forget }, search, onUnreadable }: Props) {
  return (
    <div className="home">
      {searches.length > 0 && (
        <Block title="Son aramalar" id="h-searches">
          {searches.slice(0, 5).map(({ query, total }) => (
            <Row key={query} before={`${total.toLocaleString("tr-TR")} belgede`} onClick={() => search.searchFor(query)}>
              <mark>{query}</mark>
            </Row>
          ))}
          <div className="axis row">
            <span />
            <p><button type="button" className="text small" onClick={forget}>Son aramaları sil</button></p>
          </div>
        </Block>
      )}
      {files.length > 0 && (
        <Block title="Son açtığınız belgeler" id="h-files">
          {files.slice(0, 4).map(({ fileId, name, openedMs, path }) => (
            <Row key={fileId} before={dayLabel(openedMs)} title={path} onClick={() => search.open(fileId)}>
              {name}
            </Row>
          ))}
        </Block>
      )}
      {searches.length === 0 && files.length === 0 && (
        <Block title="Birini seçip deneyin" id="h-tips">
          {TIPS.map(([text, query]) => (
            <Row key={query} before={text} onClick={() => search.searchFor(query)}>
              <mark>{query}</mark>
            </Row>
          ))}
        </Block>
      )}
      {search.actionError && (
        <div className="axis row"><span /><p className="error" role="alert">{search.actionError}</p></div>
      )}
      {index && (
        <div className="index">
          <div className="axis row">
            <span>{index.indexed.toLocaleString("tr-TR")} belge</span>
            <p>
              aramaya hazır
              {index.lastScanMs !== null && `, son tarama ${dayLabel(index.lastScanMs)}`}
            </p>
          </div>
          {index.unreadable > 0 && (
            <div className="axis row">
              <span>{index.unreadable.toLocaleString("tr-TR")} belge</span>
              <p><button type="button" className="text" onClick={onUnreadable}>yalnızca adıyla bulunur</button></p>
            </div>
          )}
        </div>
      )}
    </div>
  );
}

function Block({ title, id, children }: { title: string; id: string; children: ReactNode }) {
  return (
    <section aria-labelledby={id}>
      <div className="axis row"><span /><h2 id={id}>{title}</h2></div>
      {children}
    </section>
  );
}

interface RowProps {
  before: string;
  title?: string;
  onClick: () => void;
  children: ReactNode;
}

function Row({ before, title, onClick, children }: RowProps) {
  return (
    <button type="button" className="axis row" title={title} onClick={onClick}>
      <span>{before}</span>
      <span className="after">{children}</span>
    </button>
  );
}

export default Home;
