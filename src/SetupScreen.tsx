import type { ScanStatus } from "./api";
import { scanMessage } from "./text";
import { Logo } from "./icons";
import { useSetup } from "./useSetup";
import Progress from "./Progress";

// İlk açılış: klasör seçimi, sonra tarama ilerlemesi.
function SetupScreen({ scan, onDone }: { scan: ScanStatus | null; onDone: () => void }) {
  const { choices, started, error, add, start, toggle, ready, none } = useSetup();
  const done = scan?.state === "idle";

  return (
    <div className="app">
      <div className="rail intro">
        <Logo size={56} />
        <p>Fosfor</p>
        <small>Belgeleriniz değişmez ve bu bilgisayardan çıkmaz.</small>
      </div>
      <main className="desk">
        <article className="sheet setup" key={started ? "scan" : "choose"}>
          {!started ? (
            <>
              <header>
                <h1>Belgeleriniz hangi klasörlerde?</h1>
                <p>Alt klasörlerdeki Word, PDF ve UDF belgeleri de okunur.</p>
              </header>
              {choices.map((choice) => (
                <label className="line" key={choice.path} title={choice.path}>
                  <input type="checkbox" checked={choice.on} onChange={() => toggle(choice.path)} />
                  <span className="grow">{choice.name}</span>
                </label>
              ))}
              {error && <p className="error" role="alert">{error}</p>}
              <div className="actions">
                <button type="button" className="primary" disabled={!ready} onClick={start}>
                  {none ? "En az bir klasör seçin" : "Belgeleri oku"}
                </button>
                <button type="button" className="plain" onClick={add}>Başka klasör ekle</button>
              </div>
            </>
          ) : (
            <>
              <header>
                <h1>{done ? "Belgeleriniz hazır" : "Belgeleriniz okunuyor"}</h1>
                <p role="status">
                  {done
                    ? "Yeni eklediğiniz belgeler kendiliğinden okunur."
                    : `${scan ? scanMessage(scan) : ""} Okunan belgelerde şimdiden arayabilirsiniz.`}
                </p>
              </header>
              <Progress scan={scan} />
              <div className="actions">
                <button type="button" className="primary" autoFocus onClick={onDone}>Aramaya başla</button>
              </div>
            </>
          )}
        </article>
      </main>
    </div>
  );
}

export default SetupScreen;
