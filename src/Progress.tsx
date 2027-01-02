import { ScanStatus } from "./api";
import { percentOf } from "./text";

// Toplam bilinmiyorsa çubuk yavaşça yanıp söner.
function Progress({ scan }: { scan: ScanStatus | null }) {
  const percent = scan?.state === "idle" ? 100 : scan && percentOf(scan.done, scan.total);
  return (
    <div
      className="progress"
      role="progressbar"
      aria-label="Tarama ilerlemesi"
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={percent ?? undefined}
      data-unknown={percent === null || undefined}
    >
      <span style={{ transform: `scaleX(${percent === null ? 1 : percent / 100})` }} />
    </div>
  );
}

export default Progress;
