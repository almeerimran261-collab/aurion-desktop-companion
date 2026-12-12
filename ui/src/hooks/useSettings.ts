import { useCallback, useEffect, useState } from "react";
import type { NaturalVoice } from "../generated/NaturalVoice";
import type { UserSettings } from "../generated/UserSettings";
import * as api from "../tauriApi";

export interface UseSettings {
  /** The draft being edited; null until loaded. */
  settings: UserSettings | null;
  /** Whether cloud use is on in the settings in force; null until loaded. */
  savedCloud: boolean | null;
  /** The voice in the settings in force; null until loaded. */
  savedVoice: NaturalVoice | null;
  /** A notice from startup (for example a damaged file that was set aside). */
  warning: string | null;
  /** The backend's explanation when the last save was refused. */
  error: string | null;
  saving: boolean;
  update: (next: UserSettings) => void;
  save: () => Promise<boolean>;
}

export function useSettings(): UseSettings {
  const [settings, setSettings] = useState<UserSettings | null>(null);
  const [savedCloud, setSavedCloud] = useState<boolean | null>(null);
  const [savedVoice, setSavedVoice] = useState<NaturalVoice | null>(null);
  const [warning, setWarning] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    let disposed = false;
    api
      .getSettings()
      .then((snapshot) => {
        if (disposed) return;
        setSettings(snapshot.settings);
        setSavedCloud(snapshot.settings.cloud_enabled);
        setSavedVoice(snapshot.settings.voice);
        setWarning(snapshot.warning);
      })
      .catch((err: unknown) => {
        if (!disposed) setError(message(err));
      });
    return () => {
      disposed = true;
    };
  }, []);

  const save = useCallback(async () => {
    if (!settings) return false;
    setSaving(true);
    setError(null);
    try {
      await api.saveSettings(settings);
      setWarning(null);
      setSavedCloud(settings.cloud_enabled);
      setSavedVoice(settings.voice);
      return true;
    } catch (err) {
      // Turning cloud use off takes effect even when the save fails.
      if (!settings.cloud_enabled) setSavedCloud(false);
      setError(message(err));
      return false;
    } finally {
      setSaving(false);
    }
  }, [settings]);

  return { settings, savedCloud, savedVoice, warning, error, saving, update: setSettings, save };
}

function message(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}
