// Arama ekranının React'ten bağımsız mantığı: gecikmeli arama, eski yanıtları eleme
// ve sessiz yenilemede seçimi koruma.
import type { DocKind, SearchHit, SearchResult } from "./api";

// result: null iken ya sorgu boştur ya da ilk yanıt beklenir.
export interface SearchState {
  key: string; // yanıtın ait olduğu sorgu ve tür
  query: string;
  result: SearchResult | null;
  error: string | null;
  pinned: number | null; // yenilemede seçili kalması gereken dosya
}

export const EMPTY: SearchState = { key: "", query: "", result: null, error: null, pinned: null };

// Seçilen dosya listeden düştüyse sırayla sabitlenene, sonra ilk sonuca bakılır.
export function shownHit(hits: SearchHit[], selectedId: number | null, pinned: number | null) {
  const find = (id: number | null) => hits.find((h) => h.fileId === id);
  return find(selectedId) ?? find(pinned) ?? hits[0] ?? null;
}

interface Options {
  search: (query: string, kind: DocKind | null) => Promise<SearchResult>;
  selectedId: () => number | null; // kullanıcının seçtiği dosya
  emit: (next: (previous: SearchState) => SearchState) => void;
  delayMs?: number;
}

// `request` hem yeni sorguda hem dizin değişince çağrılır. Aynı sorgu ve türle gelen çağrı
// yenilemedir: eldeki sonuç yanıt gelene kadar ekranda kalır.
export function createSearchSession({ search, selectedId, emit, delayMs = 150 }: Options) {
  let current = "";
  let issued = 0;
  let applied = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;

  function send(key: string, query: string, kind: DocKind | null) {
    const order = ++issued;
    // Başka sorgunun veya daha eski bir isteğin yanıtı yazılmaz. Sırası geçmemiş yanıt,
    // arkasından yeni istek yola çıkmış olsa da yazılır; sık olaylar sonucu geciktirmez.
    const accept = () => {
      if (key !== current || order < applied) return false;
      applied = order;
      return true;
    };
    search(query, kind).then(
      (result) => {
        if (!accept()) return;
        emit((previous) => {
          const shown =
            previous.key === key && previous.result
              ? shownHit(previous.result.hits, selectedId(), previous.pinned)
              : null;
          return { key, query, result, error: null, pinned: shown?.fileId ?? null };
        });
      },
      (reason) => {
        if (!accept()) return;
        // Sessiz yenileme başarısızsa eldeki sonuç kalır.
        emit((previous) =>
          previous.key === key && previous.result
            ? previous
            : { key, query, result: null, error: String(reason), pinned: null },
        );
      },
    );
  }

  return {
    request(query: string, kind: DocKind | null) {
      clearTimeout(timer);
      if (!query.trim()) {
        current = "";
        emit(() => EMPTY);
        return;
      }
      const key = JSON.stringify([query, kind]);
      current = key;
      timer = setTimeout(() => send(key, query, kind), delayMs);
    },
    cancel: () => clearTimeout(timer),
  };
}
