import { useEffect, useState } from "react";
import { listFolders } from "./api";
import { useRescanOnFocus } from "./useIndex";
import { useScanStatus } from "./useScanStatus";
import { useUpdater } from "./useUpdater";
import SearchScreen from "./SearchScreen";
import SettingsScreen from "./SettingsScreen";
import SetupScreen from "./SetupScreen";
import UnreadableScreen from "./UnreadableScreen";
import UpdateBanner from "./UpdateBanner";
import "./App.css";

type Screen = "loading" | "setup" | "search" | "settings" | "unreadable";

function App() {
  const [screen, setScreen] = useState<Screen>("loading");
  const scan = useScanStatus();
  const updater = useUpdater();
  useRescanOnFocus(screen !== "loading" && screen !== "setup");
  const toSearch = () => setScreen("search");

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
          banner={<UpdateBanner updater={updater} />}
          onSettings={() => setScreen("settings")}
          onUnreadable={() => setScreen("unreadable")}
        />
      </div>
      {screen === "settings" && <SettingsScreen scan={scan} updater={updater} onBack={toSearch} />}
      {screen === "unreadable" && <UnreadableScreen scan={scan} onBack={toSearch} />}
    </>
  );
}

export default App;
