use crate::grid::{GridRect, ScreenRect};

/// Cardinal direction for movement and focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}

/// Axis for resize operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Axis {
    Horizontal,
    Vertical,
}

/// Direction for cycling through windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CycleDirection {
    Next,
    Prev,
}

/// All commands the window manager can execute.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Snap the focused window to an absolute grid position.
    SnapToGrid(GridRect),
    /// Snap to a named preset (e.g. "left-half").
    SnapToPreset(String),
    /// Move the focused window by one grid unit in a direction.
    MoveRelative(Direction),
    /// Grow or shrink the focused window by grid units along an axis.
    Resize(Axis, i8),
    /// Focus the nearest window in a direction.
    FocusDirection(Direction),
    /// Cycle focus to the next or previous window.
    CycleWindow(CycleDirection),
    /// Toggle tile mode — snap all visible windows into a tiled grid layout.
    ToggleTile,
    /// Hot-reload the configuration.
    Reload,
    /// Quit the daemon.
    Quit,
}

/// Information about a managed window, provided by the platform layer.
#[derive(Debug, Clone)]
pub struct WindowInfo {
    pub id: u64,
    pub title: String,
    pub app_name: String,
    pub frame: ScreenRect,
}

/// Trait that platform layers implement to execute commands.
pub trait CommandHandler {
    type Error: std::error::Error;

    /// Get the focused window, if any.
    fn focused_window(&self) -> Result<Option<WindowInfo>, Self::Error>;

    /// Move and resize a window to the given screen rect.
    fn set_window_frame(&self, window_id: u64, frame: ScreenRect) -> Result<(), Self::Error>;

    /// Raise and focus a window.
    fn focus_window(&self, window_id: u64) -> Result<(), Self::Error>;

    /// List all visible windows.
    fn list_windows(&self) -> Result<Vec<WindowInfo>, Self::Error>;
}
