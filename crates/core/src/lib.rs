//! Milo core: the assistant state machine and the command pipeline.

mod cloud;
pub mod fallback;
pub mod known_folders;
pub mod pipeline;
pub mod state;

pub use cloud::CONFIRM_TIMEOUT;
pub use fallback::{needs_model, suggested_intent};
pub use known_folders::KnownFolders;
pub use pipeline::{AppLister, Assistant, EventSink};
pub use state::{StateInput, StateMachine, TransitionError};
