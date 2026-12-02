use std::path::Path;

use contracts::{Action, ActionResult, AssistantEvent, AssistantState, Intent};
use ts_rs::TS;

#[test]
fn ts_files_are_generated() {
    Intent::export_all().expect("export Intent");
    AssistantState::export_all().expect("export AssistantState");
    Action::export_all().expect("export Action");
    ActionResult::export_all().expect("export ActionResult");
    AssistantEvent::export_all().expect("export AssistantEvent");

    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/src/generated");
    for name in [
        "Intent.ts",
        "AssistantState.ts",
        "Action.ts",
        "ActionResult.ts",
        "AssistantEvent.ts",
    ] {
        assert!(dir.join(name).exists(), "{name} was not generated");
    }
}
