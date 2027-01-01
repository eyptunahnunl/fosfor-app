import { useEffect, useState } from "react";
import { addFolder, defaultFolders, listFolders, pickFolder, ScanStatus, scanStart } from "./api";
import { addChoice, FolderChoice, percentOf, scanMessage } from "./text";

// İlk açılış: klasör seçimi, sonra tarama ilerlemesi.
function SetupScreen({ scan, onDone }: { scan: ScanStatus | null; onDone: () => void }) {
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

  return (
    <main className="setup">
      <div className="card">
        {!started ? (
          <>
            <h1>Aranacak klasörleri seçin</h1>
            <p className="muted">Alt klasörler de taranır.</p>
            {choices.map((choice) => (
              <label className="line" key={choice.path} title={choice.path}>
                <input
                  type="checkbox"
                  checked={choice.on}
                  onChange={() =>
                    setChoices(choices.map((c) => (c === choice ? { ...c, on: !c.on } : c)))
                  }
                />
                <span className="grow">{choice.name}</span>
              </label>
            ))}
            {error && <p className="error" role="alert">{error}</p>}
            <div className="buttons">
              <button type="button" onClick={add}>Klasör ekle</button>
              <button type="button" className="primary" disabled={busy || !selected.length} onClick={start}>
                {selected.length ? "Taramayı başlat" : "En az bir klasör seçin"}
              </button>
            </div>
          </>
        ) : (
          <>
            <h1>{scan?.state === "idle" ? "Belgeler hazır" : "Belgeler okunuyor"}</h1>
            <progress
              aria-label="Tarama ilerlemesi"
              value={scan?.state === "idle" ? 100 : (scan && percentOf(scan.done, scan.total)) ?? undefined}
              max={100}
            />
            <p className="muted" role="status">
              {scan && scanMessage(scan)}
              {scan?.state !== "idle" && " Okunan belgelerde şimdiden arayabilirsiniz."}
            </p>
            <button type="button" className="primary" autoFocus onClick={onDone}>Aramaya geç</button>
          </>
        )}
      </div>
    </main>
  );
}

export default SetupScreen;
