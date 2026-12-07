//! The assistant state machine: Idle, Listening, Processing, Speaking, Confirming, Error.
//!
//! Cancel is accepted from every state and always returns to Idle.

use contracts::AssistantState;
use thiserror::Error;

/// Things that can happen to the assistant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateInput {
    StartListening,
    BeginProcessing,
    ResponseReady,
    /// A proposed action needs the user's approval.
    AwaitConfirmation,
    ActionSucceeded,
    ActionFailed,
    Cancel,
    Reset,
}

/// An input that is not allowed in the current state. The state is left unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("input {input:?} is not allowed while {state:?}")]
pub struct TransitionError {
    pub state: AssistantState,
    pub input: StateInput,
}

#[derive(Debug)]
pub struct StateMachine {
    state: AssistantState,
}

impl Default for StateMachine {
    fn default() -> Self {
        Self::new()
    }
}

impl StateMachine {
    pub fn new() -> Self {
        Self {
            state: AssistantState::Idle,
        }
    }

    #[cfg(test)]
    pub(crate) fn starting_in(state: AssistantState) -> Self {
        Self { state }
    }

    pub fn state(&self) -> AssistantState {
        self.state
    }

    /// Apply `input`. On error the state is unchanged.
    pub fn handle(&mut self, input: StateInput) -> Result<AssistantState, TransitionError> {
        use AssistantState::*;
        use StateInput::*;

        let next = match (self.state, input) {
            (_, Cancel) => Idle,
            (Idle, StartListening) => Listening,
            (Idle | Listening | Confirming, BeginProcessing) => Processing,
            (Processing, ResponseReady) => Speaking,
            (Processing, AwaitConfirmation) => Confirming,
            (Processing | Speaking | Confirming, ActionSucceeded) => Idle,
            // From Listening: the listen produced nothing usable (silence, recognizer error).
            (Listening | Processing | Speaking | Confirming, ActionFailed) => Error,
            (Error, Reset) => Idle,
            (state, input) => return Err(TransitionError { state, input }),
        };
        self.state = next;
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use contracts::AssistantState::*;

    fn machine_in(state: contracts::AssistantState) -> StateMachine {
        StateMachine::starting_in(state)
    }

    #[test]
    fn idle_to_processing_on_begin() {
        let mut m = StateMachine::new();
        assert_eq!(m.handle(StateInput::BeginProcessing), Ok(Processing));
        assert_eq!(m.state(), Processing);
    }

    #[test]
    fn processing_to_idle_on_success() {
        let mut m = machine_in(Processing);
        assert_eq!(m.handle(StateInput::ActionSucceeded), Ok(Idle));
    }

    #[test]
    fn processing_to_error_on_failure() {
        let mut m = machine_in(Processing);
        assert_eq!(m.handle(StateInput::ActionFailed), Ok(Error));
    }

    #[test]
    fn error_resets_to_idle() {
        let mut m = machine_in(Error);
        assert_eq!(m.handle(StateInput::Reset), Ok(Idle));
    }

    #[test]
    fn cancel_from_every_state_returns_idle() {
        for start in [Idle, Listening, Processing, Speaking, Confirming, Error] {
            let mut m = machine_in(start);
            assert_eq!(m.handle(StateInput::Cancel), Ok(Idle), "from {start:?}");
        }
    }

    #[test]
    fn begin_while_processing_is_rejected_and_state_unchanged() {
        let mut m = machine_in(Processing);
        assert!(m.handle(StateInput::BeginProcessing).is_err());
        assert_eq!(m.state(), Processing);
    }

    #[test]
    fn cancel_while_idle_is_noop_ok() {
        let mut m = StateMachine::new();
        assert_eq!(m.handle(StateInput::Cancel), Ok(Idle));
        assert_eq!(m.state(), Idle);
    }

    #[test]
    fn listening_and_speaking_paths() {
        let mut m = StateMachine::new();
        assert_eq!(m.handle(StateInput::StartListening), Ok(Listening));
        assert_eq!(m.handle(StateInput::BeginProcessing), Ok(Processing));
        assert_eq!(m.handle(StateInput::ResponseReady), Ok(Speaking));
        assert_eq!(m.handle(StateInput::ActionSucceeded), Ok(Idle));
    }

    #[test]
    fn listening_then_action_failed_goes_to_error() {
        let mut m = machine_in(Listening);
        assert_eq!(m.handle(StateInput::ActionFailed), Ok(Error));
        assert_eq!(m.state(), Error);
    }

    #[test]
    fn processing_to_confirming_on_await_confirmation() {
        let mut m = machine_in(Processing);
        assert_eq!(m.handle(StateInput::AwaitConfirmation), Ok(Confirming));
        assert_eq!(m.state(), Confirming);
    }

    #[test]
    fn confirming_to_processing_on_begin() {
        let mut m = machine_in(Confirming);
        assert_eq!(m.handle(StateInput::BeginProcessing), Ok(Processing));
    }

    #[test]
    fn confirming_to_idle_on_success() {
        let mut m = machine_in(Confirming);
        assert_eq!(m.handle(StateInput::ActionSucceeded), Ok(Idle));
    }

    #[test]
    fn confirming_to_error_on_failure() {
        let mut m = machine_in(Confirming);
        assert_eq!(m.handle(StateInput::ActionFailed), Ok(Error));
    }

    #[test]
    fn await_confirmation_while_idle_is_rejected() {
        let mut m = StateMachine::new();
        assert!(m.handle(StateInput::AwaitConfirmation).is_err());
        assert_eq!(m.state(), Idle);
    }

    #[test]
    fn start_listening_while_confirming_is_rejected() {
        let mut m = machine_in(Confirming);
        assert!(m.handle(StateInput::StartListening).is_err());
        assert_eq!(m.state(), Confirming);
    }

    #[test]
    fn listening_success_without_processing_is_still_rejected() {
        let mut m = machine_in(Listening);
        assert!(m.handle(StateInput::ActionSucceeded).is_err());
        assert_eq!(m.state(), Listening);
    }
}
