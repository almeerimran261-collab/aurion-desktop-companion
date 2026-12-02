//! AURION core: the assistant state machine and the command pipeline.

pub mod pipeline;
pub mod state;

pub use pipeline::{Assistant, EventSink};
pub use state::{StateInput, StateMachine, TransitionError};
