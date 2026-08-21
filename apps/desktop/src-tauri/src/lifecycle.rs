use crate::settings::CloseBehavior;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowState {
    Visible,
    Hidden,
    ShuttingDown,
    Exited,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LifecycleEvent {
    CloseRequested,
    ExplicitQuit,
    ActivationRequested,
    OsExitRequested,
    ShutdownFinished,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LifecycleAction {
    HideWindow,
    ShowAndFocusWindow,
    FocusWindow,
    BeginShutdown,
    Exit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lifecycle {
    state: WindowState,
    close_behavior: CloseBehavior,
}

impl Lifecycle {
    pub const fn new(initial_state: WindowState, close_behavior: CloseBehavior) -> Self {
        Self {
            state: initial_state,
            close_behavior,
        }
    }

    #[cfg(test)]
    pub const fn state(self) -> WindowState {
        self.state
    }

    pub fn set_close_behavior(&mut self, close_behavior: CloseBehavior) {
        self.close_behavior = close_behavior;
    }

    pub fn transition(&mut self, event: LifecycleEvent) -> Option<LifecycleAction> {
        match (self.state, event) {
            (WindowState::Visible, LifecycleEvent::CloseRequested)
                if self.close_behavior == CloseBehavior::Tray =>
            {
                self.state = WindowState::Hidden;
                Some(LifecycleAction::HideWindow)
            }
            (WindowState::Visible, LifecycleEvent::ActivationRequested) => {
                Some(LifecycleAction::FocusWindow)
            }
            (WindowState::Hidden, LifecycleEvent::ActivationRequested) => {
                self.state = WindowState::Visible;
                Some(LifecycleAction::ShowAndFocusWindow)
            }
            (
                WindowState::Visible | WindowState::Hidden,
                LifecycleEvent::CloseRequested
                | LifecycleEvent::ExplicitQuit
                | LifecycleEvent::OsExitRequested,
            ) => {
                self.state = WindowState::ShuttingDown;
                Some(LifecycleAction::BeginShutdown)
            }
            (WindowState::ShuttingDown, LifecycleEvent::ShutdownFinished) => {
                self.state = WindowState::Exited;
                Some(LifecycleAction::Exit)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Lifecycle, LifecycleAction, LifecycleEvent, WindowState};
    use crate::settings::CloseBehavior;

    #[test]
    fn close_to_tray_hides_and_activation_restores() {
        let mut lifecycle = Lifecycle::new(WindowState::Visible, CloseBehavior::Tray);
        assert_eq!(
            lifecycle.transition(LifecycleEvent::CloseRequested),
            Some(LifecycleAction::HideWindow)
        );
        assert_eq!(lifecycle.state(), WindowState::Hidden);
        assert_eq!(
            lifecycle.transition(LifecycleEvent::ActivationRequested),
            Some(LifecycleAction::ShowAndFocusWindow)
        );
        assert_eq!(lifecycle.state(), WindowState::Visible);
    }

    #[test]
    fn close_to_quit_and_explicit_quit_share_shutdown() {
        let mut close = Lifecycle::new(WindowState::Visible, CloseBehavior::Quit);
        assert_eq!(
            close.transition(LifecycleEvent::CloseRequested),
            Some(LifecycleAction::BeginShutdown)
        );
        let mut tray_quit = Lifecycle::new(WindowState::Hidden, CloseBehavior::Tray);
        assert_eq!(
            tray_quit.transition(LifecycleEvent::ExplicitQuit),
            Some(LifecycleAction::BeginShutdown)
        );
    }

    #[test]
    fn os_exit_never_hides_and_shutdown_is_idempotent() {
        let mut lifecycle = Lifecycle::new(WindowState::Visible, CloseBehavior::Tray);
        assert_eq!(
            lifecycle.transition(LifecycleEvent::OsExitRequested),
            Some(LifecycleAction::BeginShutdown)
        );
        assert_eq!(lifecycle.transition(LifecycleEvent::CloseRequested), None);
        assert_eq!(lifecycle.transition(LifecycleEvent::ExplicitQuit), None);
        assert_eq!(
            lifecycle.transition(LifecycleEvent::ShutdownFinished),
            Some(LifecycleAction::Exit)
        );
        assert_eq!(lifecycle.state(), WindowState::Exited);
    }

    #[test]
    fn changing_close_behavior_applies_without_restarting() {
        let mut lifecycle = Lifecycle::new(WindowState::Visible, CloseBehavior::Tray);
        lifecycle.set_close_behavior(CloseBehavior::Quit);
        assert_eq!(
            lifecycle.transition(LifecycleEvent::CloseRequested),
            Some(LifecycleAction::BeginShutdown)
        );
    }
}
