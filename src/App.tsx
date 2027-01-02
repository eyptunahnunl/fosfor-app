import { useEffect, useState } from "react";
import { listFolders } from "./api";
import { useRescanOnFocus } from "./useIndex";
import { useScanStatus } from "./useScanStatus";
import { useUpdater } from "./useUpdater";
import SearchScreen from "./SearchScreen";
import SetupScreen from "./SetupScreen";
import "./App.css";

type Screen = "loading" | "setup" | "search";

function App() {
  const [screen, setScreen] = useState<Screen>("loading");
  const scan = useScanStatus();
  const updater = useUpdater();
  useRescanOnFocus(screen === "search");

  // Hiç klasör yoksa ilk açılış ekranı gelir. Liste alınamazsa arama ekranı açılır.
  useEffect(() => {
    listFolders().then(
      (folders) => setScreen(folders.length === 0 ? "setup" : "search"),
      () => setScreen("search"),
    );
  }, []);

  if (screen === "loading") return null;
  if (screen === "setup") return <SetupScreen scan={scan} onDone={() => setScreen("search")} />;
  return <SearchScreen scan={scan} updater={updater} />;
}

export default App;
