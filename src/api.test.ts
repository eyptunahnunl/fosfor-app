import { expect, test, vi } from "vitest";

const invoke = vi.hoisted(() => vi.fn());
const reveal = vi.hoisted(() => vi.fn());

// Tauri penceresinin içindeymiş gibi.
vi.mock("@tauri-apps/api/core", () => ({ invoke, isTauri: () => true }));
vi.mock("@tauri-apps/plugin-opener", () => ({ revealItemInDir: reveal }));

import { listFolders, revealFile, search } from "./api";

test("Tauri içinde sahte katman kullanılmaz", async () => {
  invoke.mockResolvedValue([]);
  expect(await listFolders()).toEqual([]);
  await search("kira", null, 5);
  expect(invoke.mock.calls).toEqual([
    ["list_folders"],
    ["search", { query: "kira", kind: null, limit: 5 }],
  ]);
});

test("klasörde gösterme hatası Türkçedir", async () => {
  reveal.mockRejectedValue("No such file or directory (os error 2)");
  await expect(revealFile("/ornek/a.pdf")).rejects.toMatch(/gösterilemedi/);
  reveal.mockResolvedValue(undefined);
  await expect(revealFile("/ornek/a.pdf")).resolves.toBeUndefined();
});
