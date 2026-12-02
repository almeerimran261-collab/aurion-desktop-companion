//! AURION core: the assistant state machine and (later) the command pipeline.

pub mod state;

pub use state::{StateInput, StateMachine, TransitionError};
