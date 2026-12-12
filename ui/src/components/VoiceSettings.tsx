import { useEffect, useRef, useState } from "react";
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

/** How many times to try for a first status when the checks fail. */
const FIRST_TRIES = 5;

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
  const [previewing, setPreviewing] = useState(false);
  const mounted = useRef(true);
  const previewCall = useRef(0);

  const loading = status !== null && isLoading(status);
  const unsaved = voice !== savedVoice;

  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  // A stale preview failure is about a voice that is no longer on screen.
  useEffect(() => {
    setPreviewError(null);
  }, [voice, savedVoice]);

  // No event says the voice finished loading, so ask again until it has. A failed check
  // keeps the last known status and, if that was loading, keeps asking. Until a first status
  // arrives, a failed check is retried (at most FIRST_TRIES checks in all).
  useEffect(() => {
    let disposed = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let wasLoading = false;
    let known = false;
    let firstFailures = 0;
    const later = (again: boolean) => {
      if (!disposed && again) timer = setTimeout(check, POLL_MS);
    };
    const check = () => {
      api
        .getVoiceStatus()
        .then((next) => {
          if (disposed) return;
          known = true;
          setStatus(next);
          setError(null);
          wasLoading = isLoading(next);
          later(wasLoading);
        })
        .catch((err: unknown) => {
          if (disposed) return;
          setError(message(err));
          if (!known) firstFailures += 1;
          later(known ? wasLoading : firstFailures < FIRST_TRIES);
        });
    };
    check();
    return () => {
      disposed = true;
      if (timer !== undefined) clearTimeout(timer);
    };
  }, []);

  async function preview() {
    if (previewing) return;
    const call = ++previewCall.current;
    setPreviewing(true);
    setPreviewError(null);
    try {
      await api.previewVoice();
    } catch (err) {
      if (mounted.current && call === previewCall.current) setPreviewError(message(err));
    } finally {
      if (mounted.current && call === previewCall.current) setPreviewing(false);
    }
  }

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
      {unsaved && <p id="voice-unsaved" className="hint">Click Save to hear this voice.</p>}
      <div className="row">
        <button
          type="button"
          disabled={unsaved || previewing}
          aria-describedby={unsaved ? "voice-unsaved" : undefined}
          onClick={() => void preview()}
        >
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
