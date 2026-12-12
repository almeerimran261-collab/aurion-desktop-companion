import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { NaturalVoice } from "../generated/NaturalVoice";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const api = vi.hoisted(() => ({
  getVoiceStatus: vi.fn(),
  previewVoice: vi.fn(),
}));

vi.mock("../tauriApi", () => api);

import { VoiceSettings } from "./VoiceSettings";

const LOADING = "Loading the natural voice. The Windows voice speaks until it is ready.";
const MISSING =
  "The natural voice is not installed (missing model.int8.onnx). Run tools\\fetch-voice.ps1. Using the Windows voice.";

function show(voice: NaturalVoice = "heart", savedVoice: NaturalVoice = voice, onChange = vi.fn()) {
  render(<VoiceSettings voice={voice} savedVoice={savedVoice} onChange={onChange} />);
  return onChange;
}

describe("VoiceSettings", () => {
  beforeEach(() => {
    api.getVoiceStatus.mockReset().mockResolvedValue({ engine: "natural", detail: "Natural voice ready." });
    api.previewVoice.mockReset().mockResolvedValue(undefined);
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it("lists the three voices and selects the current one", async () => {
    show("emma");
    const select = await screen.findByLabelText("Voice");
    expect(select).toHaveValue("emma");
    const options = screen.getAllByRole("option").map((o) => o.textContent);
    expect(options).toEqual(["Heart (US, woman)", "Adam (US, man)", "Emma (UK, woman)"]);
  });

  it("reports the chosen voice", async () => {
    const onChange = show();
    await userEvent.selectOptions(await screen.findByLabelText("Voice"), "adam");
    expect(onChange).toHaveBeenCalledExactlyOnceWith("adam");
  });

  it("shows the status detail", async () => {
    show();
    expect(await screen.findByText("Natural voice ready.")).toBeInTheDocument();
  });

  it("still shows the dropdown and names the fetch script when the voice is not installed", async () => {
    api.getVoiceStatus.mockResolvedValue({ engine: "system", detail: MISSING });
    show();
    expect(await screen.findByText(/tools\\fetch-voice\.ps1/)).toBeInTheDocument();
    expect(screen.getByLabelText("Voice")).toBeInTheDocument();
  });

  it("preview calls preview_voice", async () => {
    show();
    await screen.findByText("Natural voice ready.");
    await userEvent.click(screen.getByRole("button", { name: "Preview" }));
    expect(api.previewVoice).toHaveBeenCalledOnce();
  });

  it("shows a rejected preview as an alert", async () => {
    api.previewVoice.mockRejectedValue("The voice engine is busy");
    show();
    await screen.findByText("Natural voice ready.");
    await userEvent.click(screen.getByRole("button", { name: "Preview" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("The voice engine is busy");
  });

  it("disables Preview while the voice has unsaved changes and says why", async () => {
    show("adam", "heart");
    await screen.findByText("Natural voice ready.");
    expect(screen.getByRole("button", { name: "Preview" })).toBeDisabled();
    expect(screen.getByText(/Click Save to hear this voice/)).toBeInTheDocument();
  });

  it("asks again every 2 seconds while loading and stops once loaded", async () => {
    vi.useFakeTimers();
    api.getVoiceStatus
      .mockResolvedValueOnce({ engine: "system", detail: LOADING })
      .mockResolvedValueOnce({ engine: "system", detail: LOADING })
      .mockResolvedValue({ engine: "natural", detail: "Natural voice ready." });
    show();
    await act(async () => {});
    expect(api.getVoiceStatus).toHaveBeenCalledTimes(1);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(2000);
    });
    expect(api.getVoiceStatus).toHaveBeenCalledTimes(2);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(2000);
    });
    expect(api.getVoiceStatus).toHaveBeenCalledTimes(3);
    expect(screen.getByText("Natural voice ready.")).toBeInTheDocument();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(10000);
    });
    expect(api.getVoiceStatus).toHaveBeenCalledTimes(3);
  });

  it("does not poll when the voice is simply not installed", async () => {
    vi.useFakeTimers();
    api.getVoiceStatus.mockResolvedValue({ engine: "system", detail: MISSING });
    show();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(10000);
    });
    expect(api.getVoiceStatus).toHaveBeenCalledTimes(1);
  });

  it("stops polling when unmounted", async () => {
    vi.useFakeTimers();
    api.getVoiceStatus.mockResolvedValue({ engine: "system", detail: LOADING });
    const { unmount } = render(<VoiceSettings voice="heart" savedVoice="heart" onChange={vi.fn()} />);
    await act(async () => {});
    unmount();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(10000);
    });
    expect(api.getVoiceStatus).toHaveBeenCalledTimes(1);
  });

  it("shows a failed status check as an alert", async () => {
    api.getVoiceStatus.mockRejectedValue(new Error("no status"));
    show();
    expect(await screen.findByRole("alert")).toHaveTextContent("no status");
  });

  it("retries a failed first check every 2 seconds until it gets a status", async () => {
    vi.useFakeTimers();
    api.getVoiceStatus
      .mockRejectedValueOnce(new Error("not ready yet"))
      .mockRejectedValueOnce(new Error("not ready yet"))
      .mockResolvedValue({ engine: "natural", detail: "Natural voice ready." });
    show();
    await act(async () => {});
    expect(api.getVoiceStatus).toHaveBeenCalledTimes(1);
    expect(screen.getByRole("alert")).toHaveTextContent("not ready yet");
    await act(async () => {
      await vi.advanceTimersByTimeAsync(2000);
    });
    expect(api.getVoiceStatus).toHaveBeenCalledTimes(2);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(2000);
    });
    expect(api.getVoiceStatus).toHaveBeenCalledTimes(3);
    expect(screen.getByText("Natural voice ready.")).toBeInTheDocument();
    expect(screen.queryByRole("alert")).toBeNull();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(10000);
    });
    expect(api.getVoiceStatus).toHaveBeenCalledTimes(3);
  });

  it("gives up after 5 failed first checks and keeps the alert", async () => {
    vi.useFakeTimers();
    api.getVoiceStatus.mockRejectedValue(new Error("no status"));
    show();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(60000);
    });
    expect(api.getVoiceStatus).toHaveBeenCalledTimes(5);
    expect(screen.getByRole("alert")).toHaveTextContent("no status");
  });

  it("keeps polling after a failed check while loading", async () => {
    vi.useFakeTimers();
    api.getVoiceStatus
      .mockResolvedValueOnce({ engine: "system", detail: LOADING })
      .mockRejectedValueOnce(new Error("blip"))
      .mockResolvedValue({ engine: "natural", detail: "Natural voice ready." });
    show();
    await act(async () => {});
    await act(async () => {
      await vi.advanceTimersByTimeAsync(2000);
    });
    expect(screen.getByRole("alert")).toHaveTextContent("blip");
    expect(screen.getByText(LOADING)).toBeInTheDocument();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(2000);
    });
    expect(screen.getByText("Natural voice ready.")).toBeInTheDocument();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("waits 2 seconds after a check finishes, not after it starts", async () => {
    vi.useFakeTimers();
    let finish: (v: { engine: "system"; detail: string }) => void = () => {};
    api.getVoiceStatus
      .mockResolvedValueOnce({ engine: "system", detail: LOADING })
      .mockReturnValueOnce(new Promise((r) => (finish = r)))
      .mockResolvedValue({ engine: "natural", detail: "Natural voice ready." });
    show();
    await act(async () => {});
    await act(async () => {
      await vi.advanceTimersByTimeAsync(2000);
    });
    expect(api.getVoiceStatus).toHaveBeenCalledTimes(2);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(6000);
    });
    expect(api.getVoiceStatus).toHaveBeenCalledTimes(2);
    await act(async () => {
      finish({ engine: "system", detail: LOADING });
    });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(2000);
    });
    expect(api.getVoiceStatus).toHaveBeenCalledTimes(3);
  });

  it("does not set state or poll when unmounted while a check is pending", async () => {
    vi.useFakeTimers();
    let finish: (v: { engine: "system"; detail: string }) => void = () => {};
    api.getVoiceStatus.mockReturnValue(new Promise((r) => (finish = r)));
    const { unmount } = render(<VoiceSettings voice="heart" savedVoice="heart" onChange={vi.fn()} />);
    unmount();
    await act(async () => {
      finish({ engine: "system", detail: LOADING });
      await vi.advanceTimersByTimeAsync(10000);
    });
    expect(api.getVoiceStatus).toHaveBeenCalledTimes(1);
  });

  it("ignores a second click while a preview is pending", async () => {
    let finish: () => void = () => {};
    api.previewVoice.mockReturnValue(new Promise<void>((r) => (finish = r)));
    show();
    await screen.findByText("Natural voice ready.");
    const button = screen.getByRole("button", { name: "Preview" });
    await userEvent.dblClick(button);
    expect(api.previewVoice).toHaveBeenCalledOnce();
    expect(button).toBeDisabled();
    await act(async () => finish());
    expect(button).toBeEnabled();
  });

  it("does not throw when unmounted during a pending preview", async () => {
    let fail: (e: unknown) => void = () => {};
    api.previewVoice.mockReturnValue(new Promise<void>((_, r) => (fail = r)));
    const { unmount } = render(<VoiceSettings voice="heart" savedVoice="heart" onChange={vi.fn()} />);
    await screen.findByText("Natural voice ready.");
    await userEvent.click(screen.getByRole("button", { name: "Preview" }));
    unmount();
    await act(async () => fail("late"));
  });

  it("links the unsaved hint to the disabled Preview button", async () => {
    show("adam", "heart");
    await screen.findByText("Natural voice ready.");
    const hint = screen.getByText(/Click Save to hear this voice/);
    expect(screen.getByRole("button", { name: "Preview" })).toHaveAccessibleDescription(hint.textContent ?? "");
  });

  it("clears a stale preview error when the voice changes or is saved", async () => {
    api.previewVoice.mockRejectedValue("boom");
    const { rerender } = render(<VoiceSettings voice="heart" savedVoice="heart" onChange={vi.fn()} />);
    await screen.findByText("Natural voice ready.");
    await userEvent.click(screen.getByRole("button", { name: "Preview" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("boom");
    rerender(<VoiceSettings voice="adam" savedVoice="heart" onChange={vi.fn()} />);
    expect(screen.queryByRole("alert")).toBeNull();
  });
});
