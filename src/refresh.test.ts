import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { fakeIndexChanged, onIndexChanged, search, SearchHit, SearchResult } from "./api";
import { createRescan, RESCAN_INTERVAL_MS } from "./rescan";
import { createSearchSession, EMPTY, SearchState, shownHit } from "./searchSession";

beforeEach(() => void vi.useFakeTimers());
afterEach(() => void vi.useRealTimers());

const hit = (fileId: number) => ({ fileId }) as SearchHit;
const result = (...ids: number[]): SearchResult => ({ hits: ids.map(hit), total: ids.length, indexed: 9 });

// Yanıtları testin elle verdiği bir arama.
function setup(selected: () => number | null = () => null) {
  const calls: { query: string; resolve: (r: SearchResult) => void; reject: (e: string) => void }[] = [];
  let state: SearchState = EMPTY;
  const session = createSearchSession({
    search: (query) => new Promise((resolve, reject) => calls.push({ query, resolve, reject })),
    selectedId: selected,
    emit: (next) => (state = next(state)),
  });
  const request = async (query: string) => {
    session.request(query, null);
    await vi.advanceTimersByTimeAsync(150);
  };
  const answer = async (i: number, r: SearchResult) => {
    calls[i].resolve(r);
    await vi.advanceTimersByTimeAsync(0);
  };
  const ids = () => state.result?.hits.map((h) => h.fileId);
  const selectedHit = () => shownHit(state.result!.hits, selected(), state.pinned)?.fileId;
  return { calls, session, request, answer, ids, selectedHit, state: () => state };
}

test("dizin olayı açık sorguyu yeniden çalıştırır, sonuç ekrandan silinmez", async () => {
  const s = createSearchSession({
    search: (query, kind) => search(query, kind, 200),
    selectedId: () => null,
    emit: (next) => (state = next(state)),
  });
  let state: SearchState = EMPTY;
  const stop = await onIndexChanged(() => s.request("tazminat", null));
  s.request("tazminat", null);
  await vi.advanceTimersByTimeAsync(150);
  const before = state.result!.total;

  fakeIndexChanged();
  expect(state.result!.total).toBe(before); // "Aranıyor…" durumuna dönülmez
  await vi.advanceTimersByTimeAsync(150);
  expect(state.result!.total).toBe(before + 1);
  stop();
});

test("kendiliğinden seçili ilk sonuç yenilemede seçili kalır", async () => {
  const t = setup();
  await t.request("kira");
  await t.answer(0, result(1, 2));
  await t.request("kira");
  await t.answer(1, result(3, 1, 2));
  expect(t.selectedHit()).toBe(1);
  await t.request("kira");
  await t.answer(2, result(4, 3, 1, 2));
  expect(t.selectedHit()).toBe(1);
  // Yeni sorguda yine ilk sonuç seçilir.
  await t.request("kiracı");
  await t.answer(3, result(3, 1));
  expect(t.selectedHit()).toBe(3);
});

test("kullanıcının seçtiği sonuç korunur; listeden düşerse ilkine geçilir", async () => {
  const t = setup(() => 2);
  await t.request("kira");
  await t.answer(0, result(1, 2));
  await t.request("kira");
  await t.answer(1, result(3, 1, 2));
  expect(t.selectedHit()).toBe(2);
  await t.request("kira");
  await t.answer(2, result(3, 1));
  expect(t.selectedHit()).toBe(3); // seçilen düştü: ilk sonuç
});

test("yazarken gelen olay yeni sorgunun yanıtını ezmez", async () => {
  const t = setup();
  await t.request("kir");
  t.session.request("kira", null); // kullanıcı yazdı
  t.session.request("kira", null); // hemen ardından dizin olayı
  await vi.advanceTimersByTimeAsync(150);
  expect(t.calls.map((c) => c.query)).toEqual(["kir", "kira"]);
  await t.answer(1, result(2));
  await t.answer(0, result(1)); // eski sorgunun geç yanıtı
  expect(t.ids()).toEqual([2]);
});

test("sık olaylar yavaş bir aramanın sonucunu düşürmez, eski yanıt yeniyi ezmez", async () => {
  const t = setup();
  await t.request("kira");
  await t.request("kira");
  await t.answer(0, result(1));
  expect(t.ids()).toEqual([1]);
  await t.request("kira");
  await t.answer(2, result(3));
  await t.answer(1, result(2));
  expect(t.ids()).toEqual([3]);
});

test("yenileme hatası eldeki sonucu silmez; sorgu silinince ekran boşalır", async () => {
  const t = setup();
  await t.request("kira");
  await t.answer(0, result(1));
  await t.request("kira");
  t.calls[1].reject("Dizin okunamadı.");
  await vi.advanceTimersByTimeAsync(0);
  expect(t.ids()).toEqual([1]);
  expect(t.state().error).toBeNull();
  await t.request("");
  expect(t.state()).toBe(EMPTY);
  expect(t.calls).toHaveLength(2);
});

test("öne gelince tarama en çok dakikada bir başlar", () => {
  let time = 0;
  const scan = vi.fn(async () => {});
  const rescan = createRescan(scan, () => time);
  const at = (ms: number) => {
    time = ms;
    rescan();
    return scan.mock.calls.length;
  };
  expect(at(1_000)).toBe(0); // açılış taraması yeni
  expect(at(RESCAN_INTERVAL_MS)).toBe(1);
  expect(at(RESCAN_INTERVAL_MS + 59_999)).toBe(1);
  expect(at(2 * RESCAN_INTERVAL_MS)).toBe(2);
});
