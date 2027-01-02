import { useEffect, useState } from "react";
import { addFolder, defaultFolders, listFolders, pickFolder, scanStart } from "./api";
import { addChoice, FolderChoice } from "./text";

// İlk açılıştaki klasör seçiminin davranışı.
export function useSetup() {
  const [choices, setChoices] = useState<FolderChoice[]>([]);
  const [started, setStarted] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    defaultFolders().then(
      (folders) => setChoices(folders.map((f) => ({ ...f, on: true }))),
      (reason) => setError(String(reason)),
    );
  }, []);

  const selected = choices.filter((c) => c.on);

  async function add() {
    setError(null);
    try {
      const path = await pickFolder();
      if (path !== null) setChoices((current) => addChoice(current, path));
    } catch (reason) {
      setError(String(reason));
    }
  }

  async function start() {
    setBusy(true);
    setError(null);
    try {
      // Önceki deneme yarıda kaldıysa eklenmiş klasörler yeniden eklenmez.
      const added = (await listFolders()).map((f) => f.path);
      for (const { path } of selected) {
        if (!added.includes(path)) await addFolder(path);
      }
      await scanStart();
      setStarted(true);
    } catch (reason) {
      setError(String(reason));
    }
    setBusy(false);
  }

  const toggle = (path: string) =>
    setChoices((current) => current.map((c) => (c.path === path ? { ...c, on: !c.on } : c)));

  return { choices, started, error, add, start, toggle, ready: !busy && selected.length > 0, none: !selected.length };
}
