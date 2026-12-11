import { getCurrentWindow } from "@tauri-apps/api/window";
import { SettingsView } from "./components/SettingsView";

function closeWindow() {
  void getCurrentWindow().close();
}

/** The Settings window: only the settings screen, no assistant events. */
export function SettingsApp() {
  return (
    <main className="panel settings-window">
      <SettingsView onClose={closeWindow} />
    </main>
  );
}
