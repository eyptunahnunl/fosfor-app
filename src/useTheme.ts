import { useState } from "react";

export type Theme = "light" | "dark" | "system";

export const THEMES: [Theme, string][] = [
  ["light", "Açık"],
  ["dark", "Koyu"],
  ["system", "Sistemle aynı"],
];

const KEY = "fosfor-theme";
const systemDark = window.matchMedia("(prefers-color-scheme: dark)");

const saved = (): Theme => {
  const value = localStorage.getItem(KEY);
  return value === "dark" || value === "system" ? value : "light";
};

function apply() {
  const theme = saved();
  const dark = theme === "dark" || (theme === "system" && systemDark.matches);
  document.documentElement.dataset.theme = dark ? "dark" : "light";
}

// İlk çizimden önce uygulanır; sistem teması değişince yenilenir.
apply();
systemDark.addEventListener("change", apply);

export function useTheme(): [Theme, (theme: Theme) => void] {
  const [theme, setTheme] = useState(saved);
  return [
    theme,
    (next) => {
      localStorage.setItem(KEY, next);
      setTheme(next);
      apply();
    },
  ];
}
