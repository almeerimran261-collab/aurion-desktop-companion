//! Tauri commands exposed to the UI. Thin wrappers over `aurion_core::Assistant`.

use std::sync::Arc;

use aurion_core::Assistant;
use contracts::ActionResult;
use tauri::State;

/// Name of the event that carries `contracts::AssistantEvent` to the UI.
/// Must match `EVENT_NAME` in `ui/src/tauriApi.ts`.
pub const EVENT_NAME: &str = "assistant://event";

/// Run one typed command. Runs on a blocking thread so the UI stays responsive.
#[tauri::command]
pub async fn submit_command(
    text: String,
    assistant: State<'_, Arc<Assistant>>,
) -> Result<ActionResult, String> {
    let assistant = Arc::clone(&assistant);
    tauri::async_runtime::spawn_blocking(move || assistant.submit(&text))
        .await
        .map_err(|err| err.to_string())
}

/// Stop whatever the assistant is doing and return to Idle.
#[tauri::command]
pub fn cancel(assistant: State<'_, Arc<Assistant>>) {
    assistant.cancel();
}
