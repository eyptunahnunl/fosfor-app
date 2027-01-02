import { updateMessage } from "./text";
import type { Updater } from "./useUpdater";
import { useUpdateNotice } from "./useUpdateNotice";

function UpdateNotice({ updater }: { updater: Updater }) {
  const { visible, dismiss, install } = useUpdateNotice(updater);
  const { update } = updater;
  if (!visible) return null;

  return (
    <div className="notice" role="status">
      <span>{updateMessage(update)}</span>
      <div>
        {update.step === "available" && (
          <button type="button" className="strong" onClick={install}>Güncelle</button>
        )}
        {update.step !== "downloading" && (
          <button type="button" onClick={dismiss}>{update.step === "error" ? "Kapat" : "Sonra"}</button>
        )}
      </div>
    </div>
  );
}

export default UpdateNotice;
