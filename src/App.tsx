import { useEffect, useState } from "react";
import { listFolders } from "./api";
import { useRescanOnFocus } from "./useIndex";
import { useScanStatus } from "./useScanStatus";
import { useUpdater } from "./useUpdater";
import SearchScreen from "./SearchScreen";
import SettingsScreen from "./SettingsScreen";
import SetupScreen from "./SetupScreen";
import UnreadableScreen from "./UnreadableScreen";
import "./App.css";

type Screen = "loading" | "setup" | "search" | "settings" | "unreadable";

function App() {
  const [screen, setScreen] = useState<Screen>("loading");
  // Okunamayanlar'a hem aramadan hem Ayarlar'dan gidilir; geri dönüş gelinen yeredir.
  const [from, setFrom] = useState<Screen>("search");
  const scan = useScanStatus();
  const updater = useUpdater();
  useRescanOnFocus(screen !== "loading" && screen !== "setup");
  const toSearch = () => setScreen("search");

  function toUnreadable() {
    setFrom(screen);
    setScreen("unreadable");
  }

  // Hiç klasör yoksa ilk açılış ekranı gelir. Liste alınamazsa arama ekranı açılır.
  useEffect(() => {
    listFolders().then(
      (folders) => setScreen(folders.length === 0 ? "setup" : "search"),
      () => setScreen("search"),
    );
  }, []);

  if (screen === "loading") return null;
  if (screen === "setup") return <SetupScreen scan={scan} onDone={toSearch} />;

  return (
    <>
      {/* Arama ekranı gizlenir ama kaldırılmaz; sorgu ve seçim korunur. */}
      <div hidden={screen !== "search"}>
        <SearchScreen
          active={screen === "search"}
          scan={scan}
          updater={updater}
          onSettings={() => setScreen("settings")}
          onUnreadable={toUnreadable}
        />
      </div>
      {screen === "settings" && (
        <SettingsScreen scan={scan} updater={updater} onBack={toSearch} onUnreadable={toUnreadable} />
      )}
      {screen === "unreadable" && <UnreadableScreen scan={scan} onBack={() => setScreen(from)} />}
    </>
  );
}

export default App;
