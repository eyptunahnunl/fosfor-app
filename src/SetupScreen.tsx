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
    <main className="setup" key={started ? "scan" : "choose"}>
      <Logo size={52} />
      {!started ? (
        <>
          <h1>Belgeleriniz hangi klasörlerde?</h1>
          <p>
            Fosfor bu klasörlerdeki Word, Excel, PowerPoint, PDF, UDF, düz metin ve CSV belgelerini okur, sonra içlerinde kelime arar.
            Belgeler değişmez ve bu bilgisayardan çıkmaz.
          </p>
          <div className="sheet">
            {choices.map((choice) => (
              <label className="line" key={choice.path} title={choice.path}>
                <input type="checkbox" checked={choice.on} onChange={() => toggle(choice.path)} />
                <span className="grow">{choice.name}</span>
              </label>
            ))}
            <div className="line">
              <button type="button" className="text" onClick={add}>Başka klasör ekle</button>
            </div>
          </div>
          {error && <p className="error" role="alert">{error}</p>}
          <button type="button" className="primary big" disabled={!ready} onClick={start}>
            {none ? "En az bir klasör seçin" : "Belgeleri oku"}
          </button>
        </>
      ) : (
        <>
          <h1>{done ? "Belgeleriniz hazır" : "Belgeleriniz okunuyor"}</h1>
          <Progress scan={scan} />
          <p role="status">
            {done
              ? "Artık içlerinde arayabilirsiniz. Yeni belgeler kendiliğinden eklenir."
              : `${scan ? scanMessage(scan) : ""} Beklemeniz gerekmez, okunan belgelerde şimdiden arayabilirsiniz.`}
          </p>
          <button type="button" className="primary big" autoFocus onClick={onDone}>Aramaya başla</button>
        </>
      )}
    </main>
  );
}

export default SetupScreen;
