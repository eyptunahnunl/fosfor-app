import { Fragment } from "react";
import { RecentSearch } from "./api";

// [yazılan, örnek cümle (işaretli yerler köşeli ayraçta), açıklama]
const LESSONS: [string, string, string][] = [
  [
    "tazminat",
    "Davacının kıdem [tazminatı] ile ihbar [tazminatının] ödenmesine karar verilmiştir.",
    "Kelimenin ekli halleri de bulunur.",
  ],
  ["sozlesme", "Taraflar arasındaki iş [sözleşmesi] sona ermiştir.", "Türkçe harf kullanmanız gerekmez."],
  [
    '"haklı neden"',
    "İşveren, [haklı neden] göstermeden bildirimde bulunmuştur.",
    "Tırnak içindeki kelimeler yan yana aranır.",
  ],
];

interface Props {
  missing: boolean; // arama yapıldı, sonuç çıkmadı
  searches: RecentSearch[];
  error: string | null;
  onSearch: (query: string) => void;
  onForget: () => void;
}

// Açık belge yokken masadaki kâğıt: son aramalar, yoksa nasıl aranacağı.
function Welcome({ missing, searches, error, onSearch, onForget }: Props) {
  const lessons = missing || searches.length === 0;

  return (
    <article className="sheet" key={lessons ? "lessons" : "searches"}>
      <header>
        <h2>
          {missing ? "Bu kelime hiçbir belgede geçmiyor" : lessons ? "Yazdığınız kelime belgede böyle işaretlenir" : "Son aramalarınız"}
        </h2>
        <p>
          {missing
            ? "Eki atıp yalnızca kökünü yazmayı deneyin. Arama şöyle çalışır:"
            : lessons
              ? "Denemek için bir örnek seçin."
              : "Birini seçin ya da soldaki kutuya yeni bir kelime yazın."}
        </p>
        {error && <p className="error" role="alert">{error}</p>}
      </header>

      {lessons ? (
        <div className="passages">
          {LESSONS.map(([query, sentence, note]) => (
            <section key={query}>
              <h3>
                <button type="button" className="plain" onClick={() => onSearch(query)}>{query}</button>
              </h3>
              <p>
                {sentence.split(/\[(.+?)\]/).map((part, i) =>
                  i % 2 ? <mark key={i}>{part}</mark> : <Fragment key={i}>{part}</Fragment>,
                )}
                <span className="lesson">{note}</span>
              </p>
            </section>
          ))}
        </div>
      ) : (
        <>
          <ul className="searches">
            {searches.map(({ query, total }) => (
              <li key={query}>
                <button type="button" onClick={() => onSearch(query)}>
                  <span><mark>{query}</mark></span>
                  <small>{total.toLocaleString("tr-TR")} belgede</small>
                </button>
              </li>
            ))}
          </ul>
          <button type="button" className="plain forget" onClick={onForget}>Son aramaları sil</button>
        </>
      )}
    </article>
  );
}

export default Welcome;
