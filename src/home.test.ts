import { expect, test, vi } from "vitest";

const invoke = vi.hoisted(() => vi.fn());

// Tauri penceresinde, Rust tarafı bu komutları henüz tanımıyor.
vi.mock("@tauri-apps/api/core", () => ({ invoke, isTauri: () => true }));

import { forgetSearches, loadHome, rememberSearch } from "./homeData";

test("olmayan komutlar sessizce geçilir", async () => {
  invoke.mockImplementation((name: string) => Promise.reject(`Command ${name} not found`));
  const spies = [vi.spyOn(console, "error"), vi.spyOn(console, "warn"), vi.spyOn(console, "log")];
  const apply = vi.fn();
  const done = vi.fn();

  await loadHome(apply);
  await rememberSearch("kira", 2);
  await forgetSearches(done);

  expect(apply).not.toHaveBeenCalled();
  expect(done).not.toHaveBeenCalled();
  spies.forEach((spy) => expect(spy).not.toHaveBeenCalled());
});

test("çalışan komutun bölümü, ötekiler hata verse de gelir", async () => {
  invoke.mockImplementation((name: string) =>
    name === "recent_files" ? Promise.resolve([]) : Promise.reject("not found"),
  );
  const apply = vi.fn();
  await loadHome(apply);
  expect(apply.mock.calls).toEqual([[{ files: [] }]]);
});
