import { useEffect, useState } from "react";
import type { NaturalVoice } from "../generated/NaturalVoice";
import type { VoiceStatus } from "../generated/VoiceStatus";
import * as api from "../tauriApi";

/** Must match `NaturalVoice::label` in crates/contracts. */
const VOICES: { value: NaturalVoice; label: string }[] = [
  { value: "heart", label: "Heart (US, woman)" },
  { value: "adam", label: "Adam (US, man)" },
  { value: "emma", label: "Emma (UK, woman)" },
];

/** How often to ask again while the natural voice is still loading. */
const POLL_MS = 2000;

interface Props {
  /** The voice as shown, which may not be saved yet. */
  voice: NaturalVoice;
  /** The voice in the settings in force. Defaults to `voice`. */
  savedVoice?: NaturalVoice;
  onChange: (voice: NaturalVoice) => void;
}

/** The backend says "Loading the natural voice..." until the engine is in place. */
function isLoading(status: VoiceStatus): boolean {
  return status.engine === "system" && status.detail.startsWith("Loading");
}

/**
 * The voice dropdown (saved with the other settings), what the voice engine is doing, and a
 * Preview button. Preview speaks the saved voice, so it waits for Save after a change.
 */
export function VoiceSettings({ voice, savedVoice = voice, onChange }: Props) {
  const [status, setStatus] = useState<VoiceStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [previewError, setPreviewError] = useState<string | null>(null);

  const loading = status !== null && isLoading(status);

  // No event says the voice finished loading, so ask again until it has.
  useEffect(() => {
    let disposed = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const check = () => {
      api
        .getVoiceStatus()
        .then((next) => {
          if (disposed) return;
          setStatus(next);
          setError(null);
          if (isLoading(next)) timer = setTimeout(check, POLL_MS);
        })
        .catch((err: unknown) => {
          if (!disposed) setError(message(err));
        });
    };
    check();
    return () => {
      disposed = true;
      if (timer !== undefined) clearTimeout(timer);
    };
  }, []);

  async function preview() {
    setPreviewError(null);
    try {
      await api.previewVoice();
    } catch (err) {
      setPreviewError(message(err));
    }
  }

  const unsaved = voice !== savedVoice;

  return (
    <>
      <h3>Voice</h3>
      <label htmlFor="voice">Voice</label>
      <select id="voice" value={voice} onChange={(e) => onChange(e.target.value as NaturalVoice)}>
        {VOICES.map((v) => (
          <option key={v.value} value={v.value}>
            {v.label}
          </option>
        ))}
      </select>
      {status && (
        <p className="hint" role="status" aria-busy={loading}>
          {status.detail}
        </p>
      )}
      {unsaved && <p className="hint">Click Save to hear this voice.</p>}
      <div className="row">
        <button type="button" disabled={unsaved} onClick={() => void preview()}>
          Preview
        </button>
      </div>
      {error && <p role="alert" className="result result-failed">{error}</p>}
      {previewError && <p role="alert" className="result result-failed">{previewError}</p>}
    </>
  );
}

function message(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}
