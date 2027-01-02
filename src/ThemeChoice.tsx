import { THEMES, useTheme } from "./useTheme";

function ThemeChoice() {
  const [theme, setTheme] = useTheme();
  return (
    <div className="themes" role="radiogroup" aria-label="Görünüm">
      {THEMES.map(([value, label]) => (
        <label key={value}>
          <input type="radio" name="theme" checked={theme === value} onChange={() => setTheme(value)} />
          <span>{label}</span>
        </label>
      ))}
    </div>
  );
}

export default ThemeChoice;
