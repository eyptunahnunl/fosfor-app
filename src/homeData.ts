// Başlangıç görünümünün komutları. Bunlar Rust tarafında henüz olmayabilir; hata veren
// komutun bölümü sessizce gizli kalır, ekrana veya konsola bir şey yazılmaz.
import {
  addRecentSearch,
  clearRecentSearches,
  indexSummary,
  IndexSummary,
  RecentFile,
  recentFiles,
  RecentSearch,
  recentSearches,
} from "./api";

export interface HomeData {
  searches: RecentSearch[];
  files: RecentFile[];
  index: IndexSummary | null;
}

export const NO_HOME: HomeData = { searches: [], files: [], index: null };

const ignore = () => {};

export function loadHome(apply: (part: Partial<HomeData>) => void) {
  return Promise.all([
    recentSearches().then((searches) => apply({ searches }), ignore),
    recentFiles().then((files) => apply({ files }), ignore),
    indexSummary().then((index) => apply({ index }), ignore),
  ]);
}

export const rememberSearch = (query: string, total: number) =>
  addRecentSearch(query.trim(), total).catch(ignore);

export const forgetSearches = (done: () => void) => clearRecentSearches().then(done, ignore);
