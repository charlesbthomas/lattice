use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use mlua::prelude::*;
use thiserror::Error;

use lattice_core::command::{Axis, Command, CycleDirection, Direction};
use lattice_core::grid::Grid;
use lattice_core::input::{Key, KeyEvent, Modifiers};

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("lua error: {0}")]
    Lua(#[from] mlua::Error),
    #[error("config file not found: {0}")]
    NotFound(PathBuf),
    #[error("invalid key string: {0}")]
    InvalidKey(String),
    #[error("watcher error: {0}")]
    Watcher(#[from] notify::Error),
}

/// Parsed configuration.
#[derive(Debug, Clone)]
pub struct Config {
    pub grid: Grid,
    pub leader: KeyEvent,
    pub bindings: Vec<(KeyEvent, Command)>,
    pub timeout: Duration,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            grid: Grid::default(),
            leader: KeyEvent::new(Key::Space, Modifiers::ctrl()),
            bindings: Vec::new(),
            timeout: Duration::from_secs(2),
        }
    }
}

/// Load configuration from a Lua file.
pub fn load_config(path: &Path) -> Result<Config, ConfigError> {
    let source =
        std::fs::read_to_string(path).map_err(|_| ConfigError::NotFound(path.to_path_buf()))?;

    let lua = Lua::new();
    let config = RefCell::new(Config::default());

    // Build the lattice API table
    lua.scope(|scope| {
        let lattice = lua.create_table()?;

        // lattice.grid { cols, rows }
        let config_ref = &config;
        lattice.set(
            "grid",
            scope.create_function(move |_, table: LuaTable| {
                let cols: u8 = table.get("cols").unwrap_or(12);
                let rows: u8 = table.get("rows").unwrap_or(12);
                config_ref.borrow_mut().grid = Grid::new(cols, rows);
                Ok(())
            })?,
        )?;

        // lattice.leader(key_string)
        let config_ref = &config;
        lattice.set(
            "leader",
            scope.create_function(move |_, key_str: String| {
                let key_event = parse_key_combo(&key_str).map_err(mlua::Error::external)?;
                config_ref.borrow_mut().leader = key_event;
                Ok(())
            })?,
        )?;

        // lattice.timeout(seconds)
        let config_ref = &config;
        lattice.set(
            "timeout",
            scope.create_function(move |_, secs: f64| {
                config_ref.borrow_mut().timeout = Duration::from_secs_f64(secs);
                Ok(())
            })?,
        )?;

        // lattice.preset(name) -> string command
        lattice.set(
            "preset",
            scope.create_function(|_, name: String| Ok(format!("preset:{name}")))?,
        )?;

        // lattice.bind(key, command_string)
        let config_ref = &config;
        lattice.set(
            "bind",
            scope.create_function(move |_, (key_str, cmd_str): (String, String)| {
                let key = parse_key_combo(&key_str).map_err(mlua::Error::external)?;
                let cmd = parse_command(&cmd_str).map_err(mlua::Error::external)?;
                config_ref.borrow_mut().bindings.push((key, cmd));
                Ok(())
            })?,
        )?;

        // lattice.rule(app_name, opts) — placeholder for app rules
        lattice.set(
            "rule",
            scope.create_function(|_, (_app, _opts): (String, LuaTable)| {
                // TODO: implement app-specific rules
                Ok(())
            })?,
        )?;

        lua.globals().set("lattice", lattice)?;
        lua.load(&source).exec()?;
        Ok(())
    })?;

    Ok(config.into_inner())
}

/// Resolve the config file path: ~/.config/lattice/init.lua or bundled default.
pub fn resolve_config_path() -> PathBuf {
    if let Some(home) = std::env::var_os("HOME") {
        let user_config = PathBuf::from(home).join(".config/lattice/init.lua");
        if user_config.exists() {
            return user_config;
        }
    }
    // Fall back to bundled default
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("config/default.lua")
}

/// Start a file watcher that sends a message when the config file changes.
pub fn watch_config(
    path: PathBuf,
) -> Result<(notify::RecommendedWatcher, mpsc::Receiver<()>), ConfigError> {
    use notify::{RecursiveMode, Watcher};

    let (tx, rx) = mpsc::channel();
    let mut watcher = notify::recommended_watcher(move |res: Result<notify::Event, _>| {
        if let Ok(event) = res {
            if event.kind.is_modify() {
                tx.send(()).ok();
            }
        }
    })?;
    watcher.watch(&path, RecursiveMode::NonRecursive)?;
    Ok((watcher, rx))
}

/// Parse a key combo string like "ctrl+space", "1", "shift+h".
fn parse_key_combo(s: &str) -> Result<KeyEvent, ConfigError> {
    let parts: Vec<&str> = s.split('+').collect();
    let mut modifiers = Modifiers::NONE;
    let key_part = parts
        .last()
        .ok_or_else(|| ConfigError::InvalidKey(s.into()))?;

    for &part in &parts[..parts.len() - 1] {
        match part.to_lowercase().as_str() {
            "ctrl" | "control" => modifiers.ctrl = true,
            "alt" | "option" | "opt" => modifiers.alt = true,
            "shift" => modifiers.shift = true,
            "cmd" | "command" | "super" => modifiers.cmd = true,
            _ => return Err(ConfigError::InvalidKey(s.into())),
        }
    }

    let key = parse_key_name(key_part)?;
    Ok(KeyEvent::new(key, modifiers))
}

fn parse_key_name(s: &str) -> Result<Key, ConfigError> {
    match s.to_lowercase().as_str() {
        "space" => Ok(Key::Space),
        "escape" | "esc" => Ok(Key::Escape),
        "return" | "enter" => Ok(Key::Return),
        "tab" => Ok(Key::Tab),
        "backspace" => Ok(Key::Backspace),
        _ => {
            let chars: Vec<char> = s.chars().collect();
            if chars.len() == 1 {
                Ok(Key::Char(chars[0]))
            } else {
                Err(ConfigError::InvalidKey(s.into()))
            }
        }
    }
}

/// Parse a command string like "preset:left-half", "move-left", "quit".
fn parse_command(s: &str) -> Result<Command, ConfigError> {
    if let Some(preset_name) = s.strip_prefix("preset:") {
        return Ok(Command::SnapToPreset(preset_name.to_string()));
    }

    static COMMANDS: std::sync::LazyLock<HashMap<&str, Command>> = std::sync::LazyLock::new(|| {
        let mut m = HashMap::new();
        m.insert("move-left", Command::MoveRelative(Direction::Left));
        m.insert("move-right", Command::MoveRelative(Direction::Right));
        m.insert("move-up", Command::MoveRelative(Direction::Up));
        m.insert("move-down", Command::MoveRelative(Direction::Down));
        m.insert("focus-left", Command::FocusDirection(Direction::Left));
        m.insert("focus-right", Command::FocusDirection(Direction::Right));
        m.insert("focus-up", Command::FocusDirection(Direction::Up));
        m.insert("focus-down", Command::FocusDirection(Direction::Down));
        m.insert("grow-horizontal", Command::Resize(Axis::Horizontal, 1));
        m.insert("shrink-horizontal", Command::Resize(Axis::Horizontal, -1));
        m.insert("grow-vertical", Command::Resize(Axis::Vertical, 1));
        m.insert("shrink-vertical", Command::Resize(Axis::Vertical, -1));
        m.insert("cycle-next", Command::CycleWindow(CycleDirection::Next));
        m.insert("cycle-prev", Command::CycleWindow(CycleDirection::Prev));
        m.insert("toggle-tile", Command::ToggleTile);
        m.insert("reload", Command::Reload);
        m.insert("quit", Command::Quit);
        m
    });

    COMMANDS
        .get(s)
        .cloned()
        .ok_or_else(|| ConfigError::InvalidKey(s.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_simple_key() {
        let ke = parse_key_combo("1").unwrap();
        assert_eq!(ke.key, Key::Char('1'));
        assert_eq!(ke.modifiers, Modifiers::NONE);
    }

    #[test]
    fn parse_ctrl_space() {
        let ke = parse_key_combo("ctrl+space").unwrap();
        assert_eq!(ke.key, Key::Space);
        assert!(ke.modifiers.ctrl);
        assert!(!ke.modifiers.shift);
    }

    #[test]
    fn parse_shift_key() {
        let ke = parse_key_combo("shift+h").unwrap();
        assert_eq!(ke.key, Key::Char('h'));
        assert!(ke.modifiers.shift);
    }

    #[test]
    fn parse_preset_command() {
        let cmd = parse_command("preset:left-half").unwrap();
        assert_eq!(cmd, Command::SnapToPreset("left-half".into()));
    }

    #[test]
    fn parse_move_command() {
        let cmd = parse_command("move-left").unwrap();
        assert_eq!(cmd, Command::MoveRelative(Direction::Left));
    }

    #[test]
    fn parse_invalid_command() {
        assert!(parse_command("nonexistent").is_err());
    }
}
