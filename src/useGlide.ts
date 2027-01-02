import { RefObject, useLayoutEffect, useRef } from "react";

// Yer değiştiren satırları yeni yerine kaydırır: satır önce eski yerinde çizilir, sonra
// yalnızca `transform` ile yerine gelir. Ekranda görünmeyen satırlar canlandırılmaz.
// `hold` true dönerse kaydırma satırları yerinde tutacaktır; canlandırma yapılmaz.
export function useGlide(list: RefObject<HTMLElement | null>, when: unknown[], hold: () => boolean) {
  const before = useRef(new Map<string, number>());

  useLayoutEffect(() => {
    const still = hold() || window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    const now = new Map<string, number>();
    const moves: [HTMLElement, number][] = [];
    for (const row of list.current?.children ?? []) {
      if (!(row instanceof HTMLElement)) continue;
      const top = row.offsetTop;
      now.set(row.id, top);
      const old = before.current.get(row.id);
      if (still || old === undefined || old === top) continue;
      const box = row.getBoundingClientRect();
      if (box.bottom > 0 && box.top < window.innerHeight) moves.push([row, old - top]);
    }
    before.current = now;
    for (const [row, from] of moves) {
      row.animate([{ transform: `translateY(${from}px)` }, { transform: "none" }], {
        duration: 220,
        easing: "cubic-bezier(0.2, 0.7, 0.2, 1)",
      });
    }
  }, when);
}
