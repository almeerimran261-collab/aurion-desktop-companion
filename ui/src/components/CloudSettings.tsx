import { useEffect, useState } from "react";
import * as api from "../tauriApi";

interface Props {
  /** The switch as shown, which may not be saved yet. */
  enabled: boolean;
  /** Whether cloud use is on in the settings in force. Defaults to `enabled`. */
  savedEnabled?: boolean;
  onChange: (on: boolean) => void;
  onChatCleared?: () => void;
}

/**
 * The cloud switch (saved with the other settings) and the API key, which is saved and
 * deleted at once, as is the chat. The UI only learns whether a key is saved, never the key
 * itself.
 */
export function CloudSettings({
  enabled,
  savedEnabled = enabled,
  onChange,
  onChatCleared,
}: Props) {
  const [key, setKey] = useState("");
  /** Null until known. */
  const [saved, setSaved] = useState<boolean | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let disposed = false;
    api
      .hasApiKey()
      .then((has) => {
        // A save or delete that already finished knows better.
        if (!disposed) setSaved((known) => known ?? has);
      })
      .catch((err: unknown) => {
        if (!disposed) setError(message(err));
      });
    return () => {
      disposed = true;
    };
  }, []);

  async function act(change: () => Promise<void>, nowSaved: boolean) {
    setBusy(true);
    setError(null);
    try {
      await change();
      setSaved(nowSaved);
      setKey("");
    } catch (err) {
      setError(message(err));
    } finally {
      setBusy(false);
    }
  }

  async function clearChat() {
    setError(null);
    try {
      await api.clearChat();
      onChatCleared?.();
    } catch (err) {
      setError(message(err));
    }
  }

  return (
    <>
      <h3>Cloud model</h3>
      <label className="check">
        <input
          type="checkbox"
          checked={enabled}
          onChange={(e) => onChange(e.target.checked)}
          aria-describedby="cloud-notice"
        />
        Use cloud model (Groq)
      </label>
      <p id="cloud-notice" className="hint">
        When on, sentences Milo doesn't understand are sent to Groq, with your last few
        exchanges and the names of the built-in apps and sites and those added here (not your
        installed apps). No audio or file contents are sent. Your sentence is sent exactly as
        written. What Groq suggests opens at once, even if it guessed wrong; Milo asks first only
        for installed apps it recognises as system tools, command windows or installers.
      </p>
      {enabled !== savedEnabled && <p className="hint">Click Save to apply.</p>}
      {enabled && saved === false && (
        <p className="hint">Cloud use is on but no key is saved, so nothing is sent.</p>
      )}

      <label htmlFor="api-key">Groq API key</label>
      <input
        id="api-key"
        type="password"
        value={key}
        onChange={(e) => setKey(e.target.value)}
        autoComplete="off"
      />
      <div className="row">
        <button
          type="button"
          disabled={busy || !key.trim()}
          onClick={() => void act(() => api.setApiKey(key), true)}
        >
          Save key
        </button>
        <button type="button" disabled={busy} onClick={() => void act(api.deleteApiKey, false)}>
          Delete key
        </button>
        <button type="button" onClick={() => void clearChat()}>
          Clear chat
        </button>
      </div>
      {saved !== null && <p className="hint">{saved ? "A key is saved." : "No key saved."}</p>}
      {error && <p role="alert" className="result result-failed">{error}</p>}
    </>
  );
}

function message(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}
