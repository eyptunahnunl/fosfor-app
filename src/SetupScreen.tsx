import type { ScanStatus } from "./api";
import { scanMessage } from "./text";
import { Logo } from "./icons";
import { useSetup } from "./useSetup";
import Progress from "./Progress";

// İlk açılış: klasör seçimi, sonra tarama ilerlemesi. Anlatım eksenin solunda, iş sağında.
function SetupScreen({ scan, onDone }: { scan: ScanStatus | null; onDone: () => void }) {
  const { choices, started, error, add, start, toggle, ready, none } = useSetup();
  const done = scan?.state === "idle";

  return (
    <main className="setup axis" key={started ? "scan" : "choose"}>
      <div className="say">
        <Logo size={48} />
        <h1>{!started ? "Belgeleriniz hangi klasörlerde?" : done ? "Belgeleriniz hazır" : "Belgeleriniz okunuyor"}</h1>
        <p>
          {!started
            ? "Word, PDF ve UDF belgeleri okunur. Hiçbiri değişmez, bu bilgisayardan çıkmaz."
            : done
              ? "Yeni eklediğiniz belgeler kendiliğinden okunur."
              : "Beklemeniz gerekmez, okunan belgelerde şimdiden arayabilirsiniz."}
        </p>
      </div>
      <div className="do">
        {!started ? (
          <>
            {choices.map((choice) => (
              <label key={choice.path} title={choice.path}>
                <input type="checkbox" checked={choice.on} onChange={() => toggle(choice.path)} />
                <span>{choice.name}</span>
              </label>
            ))}
            {error && <p className="error" role="alert">{error}</p>}
            <div className="actions">
              <button type="button" className="primary" disabled={!ready} onClick={start}>
                {none ? "En az bir klasör seçin" : "Belgeleri oku"}
              </button>
              <button type="button" className="text" onClick={add}>Başka klasör ekle</button>
            </div>
          </>
        ) : (
          <>
            <p role="status">{scan && scanMessage(scan)}</p>
            <Progress scan={scan} />
            <div className="actions">
              <button type="button" className="primary" autoFocus onClick={onDone}>Aramaya başla</button>
            </div>
          </>
        )}
      </div>
    </main>
  );
}

export default SetupScreen;
