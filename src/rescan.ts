// Pencere öne gelince tarama: klasör izlemenin kaçırdığı değişiklikler için yedek.
export const RESCAN_INTERVAL_MS = 60_000;

// Son çağrıdan bu yana süre dolmadıysa bir şey yapmaz. İlk süre oluşturulunca başlar:
// program açılırken tarama zaten yapılır.
export function createRescan(scan: () => Promise<unknown>, now: () => number = Date.now) {
  let last = now();
  return () => {
    if (now() - last < RESCAN_INTERVAL_MS) return;
    last = now();
    scan().catch(() => {}); // Bir sonraki fırsatta yeniden denenir.
  };
}
