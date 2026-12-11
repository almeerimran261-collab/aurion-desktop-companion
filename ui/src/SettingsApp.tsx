import { getCurrentWindow } from "@tauri-apps/api/window";
import { useCallback, useState } from "react";
import { SettingsView } from "./components/SettingsView";

/** The Settings window: only the settings screen, no assistant events. */
export function SettingsApp() {
  // A refused close (for example a missing permission) is shown, never swallowed.
  const [closeError, setCloseError] = useState<string | null>(null);
  const closeWindow = useCallback(() => {
    setCloseError(null);
    getCurrentWindow()
      .close()
      .catch((err: unknown) => {
        const reason = err instanceof Error ? err.message : String(err);
        setCloseError(`Could not close this window: ${reason}`);
      });
  }, []);

  return (
    <main className="panel settings-window">
      {closeError !== null && (
        <p role="alert" className="result result-failed">
          {closeError}
        </p>
      )}
      <SettingsView onClose={closeWindow} />
    </main>
  );
}
