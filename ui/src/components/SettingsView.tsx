import type { UserSettings } from "../generated/UserSettings";
import { useSettings } from "../hooks/useSettings";
import { CloudSettings } from "./CloudSettings";
import { VoiceSettings } from "./VoiceSettings";

interface Props {
  onClose: () => void;
  onChatCleared?: () => void;
}

export function SettingsView({ onClose, onChatCleared }: Props) {
  const { settings, savedCloud, savedVoice, warning, error, saving, update, save } = useSettings();

  if (!settings) {
    return (
      <section className="settings">
        {error ? <p role="alert" className="result result-failed">{error}</p> : <p>Loading...</p>}
        <button type="button" onClick={onClose}>Back</button>
      </section>
    );
  }

  const edit = (patch: Partial<UserSettings>) => update({ ...settings, ...patch });

  return (
    <section className="settings">
      <h2>Settings</h2>
      {warning && <p role="status" className="result result-failed">{warning}</p>}

      <label htmlFor="shortcut">Shortcut</label>
      <input
        id="shortcut"
        value={settings.shortcut}
        onChange={(e) => edit({ shortcut: e.target.value })}
        autoComplete="off"
      />

      <p className="hint">
        Summon key (default Ctrl+Alt+A) shows Milo. Push-to-talk (default Ctrl+Alt+V) records only while held.
      </p>

      <label htmlFor="push-to-talk">Push-to-talk key</label>
      <input
        id="push-to-talk"
        value={settings.push_to_talk}
        onChange={(e) => edit({ push_to_talk: e.target.value })}
        autoComplete="off"
      />

      <label className="check">
        <input
          type="checkbox"
          checked={settings.speak_replies}
          onChange={(e) => edit({ speak_replies: e.target.checked })}
        />
        Speak replies aloud
      </label>
      <label className="check">
        <input
          type="checkbox"
          checked={settings.start_with_windows}
          onChange={(e) => edit({ start_with_windows: e.target.checked })}
        />
        Start Milo when I sign in to Windows
      </label>

      <VoiceSettings
        voice={settings.voice}
        savedVoice={savedVoice ?? settings.voice}
        onChange={(voice) => edit({ voice })}
      />

      <h3>Apps</h3>
      <p className="hint">Give a name and the full path to the .exe, e.g. C:\Tools\app.exe</p>
      {settings.apps.map((app, i) => (
        <div className="row" key={i}>
          <input
            aria-label={`App name ${i + 1}`}
            placeholder="name"
            value={app.name}
            onChange={(e) =>
              edit({ apps: settings.apps.map((a, j) => (j === i ? { ...a, name: e.target.value } : a)) })
            }
          />
          <input
            aria-label={`App path ${i + 1}`}
            placeholder="C:\path\to\app.exe"
            value={app.path}
            onChange={(e) =>
              edit({ apps: settings.apps.map((a, j) => (j === i ? { ...a, path: e.target.value } : a)) })
            }
          />
          <button
            type="button"
            aria-label={`Remove app ${i + 1}`}
            onClick={() => edit({ apps: settings.apps.filter((_, j) => j !== i) })}
          >
            Remove
          </button>
        </div>
      ))}
      <button
        type="button"
        onClick={() => edit({ apps: [...settings.apps, { name: "", path: "" }] })}
      >
        Add app
      </button>

      <h3>Sites</h3>
      {settings.sites.map((site, i) => (
        <div className="row" key={i}>
          <input
            aria-label={`Site name ${i + 1}`}
            placeholder="name"
            value={site.name}
            onChange={(e) =>
              edit({ sites: settings.sites.map((s, j) => (j === i ? { ...s, name: e.target.value } : s)) })
            }
          />
          <input
            aria-label={`Site address ${i + 1}`}
            placeholder="https://example.com"
            value={site.url}
            onChange={(e) =>
              edit({ sites: settings.sites.map((s, j) => (j === i ? { ...s, url: e.target.value } : s)) })
            }
          />
          <button
            type="button"
            aria-label={`Remove site ${i + 1}`}
            onClick={() => edit({ sites: settings.sites.filter((_, j) => j !== i) })}
          >
            Remove
          </button>
        </div>
      ))}
      <button
        type="button"
        onClick={() => edit({ sites: [...settings.sites, { name: "", url: "" }] })}
      >
        Add site
      </button>

      <CloudSettings
        enabled={settings.cloud_enabled}
        savedEnabled={savedCloud ?? settings.cloud_enabled}
        onChange={(cloud_enabled) => edit({ cloud_enabled })}
        onChatCleared={onChatCleared}
      />

      {error && <p role="alert" className="result result-failed">{error}</p>}
      <div className="row">
        <button type="button" disabled={saving} onClick={() => void save()}>
          {saving ? "Saving..." : "Save"}
        </button>
        <button type="button" onClick={onClose}>Back</button>
      </div>
    </section>
  );
}
