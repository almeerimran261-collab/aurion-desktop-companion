import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { ActionResult } from "./generated/ActionResult";
import type { SettingsSnapshot } from "./generated/SettingsSnapshot";
import type { UserSettings } from "./generated/UserSettings";
import type { AssistantEvent } from "./generated/AssistantEvent";

/** Must match `EVENT_NAME` in src-tauri. */
export const EVENT_NAME = "assistant://event";
/** Must match `FOCUS_EVENT` in src-tauri/src/shortcut.rs. */
export const FOCUS_EVENT = "aurion://focus-input";

export function submitCommand(text: string): Promise<ActionResult> {
  return invoke<ActionResult>("submit_command", { text });
}

export function cancel(): Promise<void> {
  return invoke<void>("cancel");
}

/** Answer the open question `id` with Yes or No. */
export function answerConfirmation(id: number, yes: boolean): Promise<ActionResult> {
  return invoke<ActionResult>("answer_confirmation", { id, yes });
}

/** Forget the conversation with the cloud model. */
export function clearChat(): Promise<void> {
  return invoke<void>("clear_chat");
}

/** Whether an API key is saved. The key itself is never sent to the UI. */
export function hasApiKey(): Promise<boolean> {
  return invoke<boolean>("has_api_key");
}

export function setApiKey(key: string): Promise<void> {
  return invoke<void>("set_api_key", { key });
}

export function deleteApiKey(): Promise<void> {
  return invoke<void>("delete_api_key");
}

/** Subscribe to backend events. Resolves to an unsubscribe function. */
export function onAssistantEvent(
  callback: (event: AssistantEvent) => void,
): Promise<() => void> {
  return listen<AssistantEvent>(EVENT_NAME, (e) => callback(e.payload));
}

export function getSettings(): Promise<SettingsSnapshot> {
  return invoke<SettingsSnapshot>("get_settings");
}

export function saveSettings(settings: UserSettings): Promise<void> {
  return invoke<void>("save_settings", { settings });
}

export function hideWindow(): Promise<void> {
  return invoke<void>("hide_window");
}

/** Called when the global shortcut summons the window. Resolves to an unsubscribe function. */
export function onFocusInput(callback: () => void): Promise<() => void> {
  return listen(FOCUS_EVENT, () => callback());
}
