import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { ActionResult } from "./generated/ActionResult";
import type { AssistantEvent } from "./generated/AssistantEvent";

/** Must match `EVENT_NAME` in src-tauri. */
export const EVENT_NAME = "assistant://event";

export function submitCommand(text: string): Promise<ActionResult> {
  return invoke<ActionResult>("submit_command", { text });
}

export function cancel(): Promise<void> {
  return invoke<void>("cancel");
}

/** Subscribe to backend events. Resolves to an unsubscribe function. */
export function onAssistantEvent(
  callback: (event: AssistantEvent) => void,
): Promise<() => void> {
  return listen<AssistantEvent>(EVENT_NAME, (e) => callback(e.payload));
}
