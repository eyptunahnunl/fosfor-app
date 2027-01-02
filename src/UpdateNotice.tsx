import { updateMessage } from "./text";
import type { Updater } from "./useUpdater";
import { useUpdateNotice } from "./useUpdateNotice";

// hold: hazır sürüm şimdilik duyurulmaz; süren indirme yine gösterilir.
function UpdateNotice({ updater, hold }: { updater: Updater; hold: boolean }) {
  const { visible, dismiss, install } = useUpdateNotice(updater);
  const { update } = updater;
  if (!visible || (hold && update.step === "available")) return null;

  return (
    <div className="notice" role="status">
      <span>{updateMessage(update)}</span>
      {update.step === "available" && (
        <button type="button" className="text strong" onClick={install}>Güncelle</button>
      )}
      {update.step !== "downloading" && (
        <button type="button" className="text" onClick={dismiss}>
          {update.step === "error" ? "Kapat" : "Sonra"}
        </button>
      )}
    </div>
  );
}

export default UpdateNotice;
