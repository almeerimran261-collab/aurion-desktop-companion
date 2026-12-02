//! Tauri commands exposed to the UI.

/// Name of the event that carries `contracts::AssistantEvent` to the UI.
/// Must match `EVENT_NAME` in `ui/src/tauriApi.ts`.
pub const EVENT_NAME: &str = "assistant://event";

/// Round-trip check between the UI and the backend. Removed once real commands exist.
#[tauri::command]
pub fn ping() -> String {
    "pong".to_string()
}
