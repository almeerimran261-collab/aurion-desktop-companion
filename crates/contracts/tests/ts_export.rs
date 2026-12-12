use std::path::Path;

use contracts::{
    Action, ActionResult, AppEntry, AssistantEvent, AssistantState, Confirmation, Intent,
    SettingsSnapshot, SiteEntry, UserSettings, VisualizerView,
};
use ts_rs::TS;

#[test]
fn ts_files_are_generated() {
    Intent::export_all().expect("export Intent");
    AssistantState::export_all().expect("export AssistantState");
    Action::export_all().expect("export Action");
    ActionResult::export_all().expect("export ActionResult");
    AssistantEvent::export_all().expect("export AssistantEvent");
    Confirmation::export_all().expect("export Confirmation");
    AppEntry::export_all().expect("export AppEntry");
    SiteEntry::export_all().expect("export SiteEntry");
    UserSettings::export_all().expect("export UserSettings");
    SettingsSnapshot::export_all().expect("export SettingsSnapshot");
    VisualizerView::export_all().expect("export VisualizerView");

    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/src/generated");
    for name in [
        "Intent.ts",
        "AssistantState.ts",
        "Action.ts",
        "ActionResult.ts",
        "AssistantEvent.ts",
        "Confirmation.ts",
        "AppEntry.ts",
        "SiteEntry.ts",
        "UserSettings.ts",
        "SettingsSnapshot.ts",
        "VisualizerView.ts",
    ] {
        assert!(dir.join(name).exists(), "{name} was not generated");
    }
}
