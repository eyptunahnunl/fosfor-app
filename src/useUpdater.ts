import { useCallback, useEffect, useRef, useState } from "react";
import { AvailableUpdate, checkUpdate } from "./api";
import type { UpdateState } from "./text";

export interface Updater {
  update: UpdateState;
  check: () => void;
  install: () => void;
}

export function useUpdater(): Updater {
  const [update, setUpdate] = useState<UpdateState>({ step: "checking" });
  const available = useRef<AvailableUpdate | null>(null);

  const fail = (error: unknown) => setUpdate({ step: "error", message: String(error) });

  const check = useCallback(() => {
    setUpdate({ step: "checking" });
    checkUpdate().then((found) => {
      available.current = found;
      setUpdate(found ? { step: "available", version: found.version } : { step: "current" });
    }, fail);
  }, []);

  function install() {
    if (!available.current) return;
    setUpdate({ step: "downloading", percent: null });
    available.current
      .install((percent) => setUpdate({ step: "downloading", percent }))
      .catch(fail);
  }

  // Açılışta bir kez denetlenir.
  useEffect(check, [check]);

  return { update, check, install };
}
