use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::command::Command;

/// Platform-agnostic modifier flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Modifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub cmd: bool,
}

impl Modifiers {
    pub const NONE: Self = Self {
        ctrl: false,
        alt: false,
        shift: false,
        cmd: false,
    };

    pub const fn ctrl() -> Self {
        Self {
            ctrl: true,
            alt: false,
            shift: false,
            cmd: false,
        }
    }
}

/// A platform-agnostic key event.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct KeyEvent {
    pub key: Key,
    pub modifiers: Modifiers,
}

impl KeyEvent {
    pub const fn new(key: Key, modifiers: Modifiers) -> Self {
        Self { key, modifiers }
    }

    pub const fn plain(key: Key) -> Self {
        Self::new(key, Modifiers::NONE)
    }
}

/// Named keys (printable characters + special keys).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Key {
    Char(char),
    Space,
    Escape,
    Return,
    Tab,
    Backspace,
    /// A key code we don't map to a named variant.
    Unknown(u16),
}

/// The current mode of the input state machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputMode {
    Normal,
    Command,
}

/// Result of feeding a key event into the state machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputResult {
    /// Key was not consumed (pass through to the app).
    Passthrough,
    /// Entered command mode; consume the key.
    EnteredCommandMode,
    /// A command was triggered; consume the key.
    Dispatched(Command),
    /// Exited command mode without dispatching (Escape or timeout).
    Cancelled,
    /// Key was consumed but didn't match a binding.
    NoMatch,
}

pub struct InputStateMachine {
    mode: InputMode,
    leader: KeyEvent,
    bindings: HashMap<KeyEvent, Command>,
    timeout: Duration,
    entered_at: Option<Instant>,
}

impl InputStateMachine {
    pub fn new(leader: KeyEvent, timeout: Duration) -> Self {
        Self {
            mode: InputMode::Normal,
            leader,
            bindings: HashMap::new(),
            timeout,
            entered_at: None,
        }
    }

    pub fn mode(&self) -> InputMode {
        self.mode
    }

    pub fn bind(&mut self, key: KeyEvent, command: Command) {
        self.bindings.insert(key, command);
    }

    pub fn set_leader(&mut self, leader: KeyEvent) {
        self.leader = leader;
    }

    pub fn set_timeout(&mut self, timeout: Duration) {
        self.timeout = timeout;
    }

    /// Check if command mode has timed out. Call this periodically.
    pub fn check_timeout(&mut self) -> bool {
        if self.mode == InputMode::Command {
            if let Some(entered) = self.entered_at {
                if entered.elapsed() >= self.timeout {
                    self.mode = InputMode::Normal;
                    self.entered_at = None;
                    return true;
                }
            }
        }
        false
    }

    /// Feed a key event and get a result.
    pub fn feed(&mut self, event: &KeyEvent) -> InputResult {
        // Check timeout first
        if self.check_timeout() {
            // If we just timed out, this key belongs to normal mode
        }

        match self.mode {
            InputMode::Normal => {
                if *event == self.leader {
                    self.mode = InputMode::Command;
                    self.entered_at = Some(Instant::now());
                    InputResult::EnteredCommandMode
                } else {
                    InputResult::Passthrough
                }
            }
            InputMode::Command => {
                // Escape cancels
                if event.key == Key::Escape && event.modifiers == Modifiers::NONE {
                    self.mode = InputMode::Normal;
                    self.entered_at = None;
                    return InputResult::Cancelled;
                }

                // Look up binding
                if let Some(cmd) = self.bindings.get(event).cloned() {
                    self.mode = InputMode::Normal;
                    self.entered_at = None;
                    InputResult::Dispatched(cmd)
                } else {
                    // Unknown key in command mode — consume but don't dispatch.
                    // Stay in command mode so the user can try again.
                    InputResult::NoMatch
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leader() -> KeyEvent {
        KeyEvent::new(Key::Space, Modifiers::ctrl())
    }

    fn make_sm() -> InputStateMachine {
        let mut sm = InputStateMachine::new(leader(), Duration::from_secs(2));
        sm.bind(
            KeyEvent::plain(Key::Char('1')),
            Command::SnapToPreset("left-half".into()),
        );
        sm.bind(
            KeyEvent::plain(Key::Char('h')),
            Command::MoveRelative(crate::command::Direction::Left),
        );
        sm
    }

    #[test]
    fn starts_in_normal_mode() {
        let sm = make_sm();
        assert_eq!(sm.mode(), InputMode::Normal);
    }

    #[test]
    fn passthrough_in_normal_mode() {
        let mut sm = make_sm();
        let result = sm.feed(&KeyEvent::plain(Key::Char('a')));
        assert_eq!(result, InputResult::Passthrough);
        assert_eq!(sm.mode(), InputMode::Normal);
    }

    #[test]
    fn leader_enters_command_mode() {
        let mut sm = make_sm();
        let result = sm.feed(&leader());
        assert_eq!(result, InputResult::EnteredCommandMode);
        assert_eq!(sm.mode(), InputMode::Command);
    }

    #[test]
    fn binding_dispatches_and_returns_to_normal() {
        let mut sm = make_sm();
        sm.feed(&leader());
        let result = sm.feed(&KeyEvent::plain(Key::Char('1')));
        assert_eq!(
            result,
            InputResult::Dispatched(Command::SnapToPreset("left-half".into()))
        );
        assert_eq!(sm.mode(), InputMode::Normal);
    }

    #[test]
    fn escape_cancels_command_mode() {
        let mut sm = make_sm();
        sm.feed(&leader());
        let result = sm.feed(&KeyEvent::plain(Key::Escape));
        assert_eq!(result, InputResult::Cancelled);
        assert_eq!(sm.mode(), InputMode::Normal);
    }

    #[test]
    fn unknown_key_stays_in_command_mode() {
        let mut sm = make_sm();
        sm.feed(&leader());
        let result = sm.feed(&KeyEvent::plain(Key::Char('z')));
        assert_eq!(result, InputResult::NoMatch);
        assert_eq!(sm.mode(), InputMode::Command);
    }

    #[test]
    fn timeout_returns_to_normal() {
        let mut sm = InputStateMachine::new(leader(), Duration::from_millis(0));
        sm.feed(&leader());
        assert_eq!(sm.mode(), InputMode::Command);

        // With 0ms timeout, check_timeout should immediately expire
        std::thread::sleep(Duration::from_millis(1));
        assert!(sm.check_timeout());
        assert_eq!(sm.mode(), InputMode::Normal);
    }

    #[test]
    fn feed_after_timeout_is_passthrough() {
        let mut sm = make_sm();
        sm.bind(
            KeyEvent::plain(Key::Char('a')),
            Command::SnapToPreset("full".into()),
        );

        // Enter command mode with 0ms timeout
        sm.set_timeout(Duration::from_millis(0));
        sm.feed(&leader());
        std::thread::sleep(Duration::from_millis(1));

        // Next feed should detect timeout and treat key as normal passthrough
        let result = sm.feed(&KeyEvent::plain(Key::Char('x')));
        assert_eq!(result, InputResult::Passthrough);
        assert_eq!(sm.mode(), InputMode::Normal);
    }
}
