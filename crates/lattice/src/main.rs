mod menubar;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use clap::{Parser, Subcommand};

use lattice_core::command::Command;
use lattice_core::grid::presets;
use lattice_core::input::InputStateMachine;
use lattice_macos::hotkey::{self, TapContext};
use lattice_macos::window::MacOSPlatform;

#[derive(Parser)]
#[command(name = "lattice", about = "Tiling window manager for macOS")]
struct Cli {
    #[command(subcommand)]
    command: Option<SubCommand>,
}

#[derive(Subcommand)]
enum SubCommand {
    /// Hot-reload the configuration
    Reload,
}

fn main() {
    let cli = Cli::parse();

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::from_default_env()
                .add_directive("lattice=info".parse().unwrap()),
        )
        .init();

    match cli.command {
        Some(SubCommand::Reload) => {
            // TODO: send reload signal to running daemon via IPC
            tracing::info!("reload requested (not yet implemented)");
            return;
        }
        None => {}
    }

    tracing::info!("starting lattice");

    // Check accessibility permissions
    if !lattice_macos::accessibility::is_trusted() {
        tracing::error!(
            "accessibility permission not granted — \
             open System Settings > Privacy & Security > Accessibility \
             and grant permission to this application"
        );
        std::process::exit(1);
    }

    // Load config
    let config_path = lattice_config::resolve_config_path();
    tracing::info!(?config_path, "loading config");

    let config = match lattice_config::load_config(&config_path) {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!("failed to load config, using defaults: {e}");
            lattice_config::Config::default()
        }
    };

    // Set up input state machine
    let mut input = InputStateMachine::new(config.leader.clone(), config.timeout);
    for (key, cmd) in &config.bindings {
        input.bind(key.clone(), cmd.clone());
    }

    // Channels
    let (cmd_tx, cmd_rx) = mpsc::channel::<Command>();
    let (mode_tx, _mode_rx) = mpsc::channel();

    // Create event tap context
    let tap_context = Arc::new(TapContext {
        input: Mutex::new(input),
        command_tx: cmd_tx.clone(),
        mode_tx,
    });

    // Install event tap (adds to main run loop)
    if let Err(e) = hotkey::install_event_tap(tap_context) {
        tracing::error!("failed to install event tap: {e}");
        std::process::exit(1);
    }

    // Platform layer
    let platform = MacOSPlatform::new();
    let grid = config.grid.clone();
    let display_bounds = MacOSPlatform::display_bounds();

    // Tile mode state — shared between the command processor and the
    // enforcement thread.
    let tile_mode = Arc::new(AtomicBool::new(false));

    // Enforcement thread: when tile mode is active, re-snap every second
    // whenever the visible window count changes (catches newly opened windows).
    {
        let tile_flag = Arc::clone(&tile_mode);
        let enforce_platform = MacOSPlatform::new();
        let enforce_grid = grid.clone();
        std::thread::spawn(move || {
            let mut last_count: usize = 0;
            loop {
                std::thread::sleep(Duration::from_secs(1));
                if !tile_flag.load(Ordering::Relaxed) {
                    last_count = 0;
                    continue;
                }
                // Count visible user windows; re-tile only when the set changes.
                if let Ok(windows) = enforce_platform.list_windows() {
                    let count = windows
                        .iter()
                        .filter(|w| w.frame.width >= 50.0 && w.frame.height >= 50.0)
                        .count();
                    if count != last_count {
                        last_count = count;
                        tracing::debug!(count, "tile mode: window count changed, re-tiling");
                        if let Err(e) =
                            enforce_platform.snap_all_to_grid(&enforce_grid, display_bounds)
                        {
                            tracing::warn!("tile mode re-snap failed: {e}");
                        }
                    }
                }
            }
        });
    }

    // Start command processing thread
    std::thread::spawn(move || {
        tracing::info!("command processor started");
        for cmd in cmd_rx {
            tracing::debug!(?cmd, "executing command");
            execute_command(&cmd, &platform, &grid, display_bounds, &tile_mode);
        }
    });

    // Start config file watcher
    let _watcher = match lattice_config::watch_config(config_path) {
        Ok((watcher, rx)) => {
            let reload_tx = cmd_tx;
            std::thread::spawn(move || {
                for () in rx {
                    tracing::info!("config file changed, sending reload");
                    reload_tx.send(Command::Reload).ok();
                }
            });
            Some(watcher)
        }
        Err(e) => {
            tracing::warn!("failed to start config watcher: {e}");
            None
        }
    };

    // Set up menu bar and run the app (blocks on main thread)
    let mtm = objc2::MainThreadMarker::new().expect("must run on main thread");
    let _status_item = menubar::setup(mtm, mpsc::channel().0);
    tracing::info!("lattice is running — press leader key to enter command mode");
    menubar::run_app(mtm);
}

fn execute_command(
    cmd: &Command,
    platform: &MacOSPlatform,
    grid: &lattice_core::grid::Grid,
    bounds: lattice_core::grid::DisplayBounds,
    tile_mode: &Arc<AtomicBool>,
) {
    match cmd {
        Command::SnapToGrid(rect) => {
            if let Ok(screen_rect) = grid.to_screen_rect(*rect, bounds) {
                if let Err(e) = platform.set_focused_window_frame(screen_rect) {
                    tracing::warn!("snap to grid failed: {e}");
                }
            }
        }
        Command::SnapToPreset(name) => {
            if let Some(rect) = presets::by_name(name) {
                if let Ok(screen_rect) = grid.to_screen_rect(rect, bounds) {
                    if let Err(e) = platform.set_focused_window_frame(screen_rect) {
                        tracing::warn!("snap to preset failed: {e}");
                    }
                }
            } else {
                tracing::warn!("unknown preset: {name}");
            }
        }
        Command::MoveRelative(dir) => {
            use lattice_core::command::Direction;
            // Get current window, compute new grid position, snap
            if let Ok(Some(win)) =
                <MacOSPlatform as lattice_core::command::CommandHandler>::focused_window(platform)
            {
                let cell_w = bounds.width / f64::from(grid.cols);
                let cell_h = bounds.height / f64::from(grid.rows);
                let (dx, dy) = match dir {
                    Direction::Left => (-cell_w, 0.0),
                    Direction::Right => (cell_w, 0.0),
                    Direction::Up => (0.0, -cell_h),
                    Direction::Down => (0.0, cell_h),
                };
                let new_frame = lattice_core::grid::ScreenRect {
                    x: win.frame.x + dx,
                    y: win.frame.y + dy,
                    width: win.frame.width,
                    height: win.frame.height,
                };
                if let Err(e) = platform.set_focused_window_frame(new_frame) {
                    tracing::warn!("move failed: {e}");
                }
            }
        }
        Command::Resize(axis, delta) => {
            use lattice_core::command::Axis;
            if let Ok(Some(win)) =
                <MacOSPlatform as lattice_core::command::CommandHandler>::focused_window(platform)
            {
                let cell_w = bounds.width / f64::from(grid.cols);
                let cell_h = bounds.height / f64::from(grid.rows);
                let (dw, dh) = match axis {
                    Axis::Horizontal => (cell_w * f64::from(*delta), 0.0),
                    Axis::Vertical => (0.0, cell_h * f64::from(*delta)),
                };
                let new_frame = lattice_core::grid::ScreenRect {
                    x: win.frame.x,
                    y: win.frame.y,
                    width: (win.frame.width + dw).max(cell_w),
                    height: (win.frame.height + dh).max(cell_h),
                };
                if let Err(e) = platform.set_focused_window_frame(new_frame) {
                    tracing::warn!("resize failed: {e}");
                }
            }
        }
        Command::FocusDirection(_dir) => {
            // TODO: find nearest window in direction and focus it
            tracing::debug!("focus direction not yet implemented");
        }
        Command::CycleWindow(_dir) => {
            // TODO: cycle through windows
            tracing::debug!("cycle window not yet implemented");
        }
        Command::ToggleTile => {
            let was_on = tile_mode.fetch_xor(true, Ordering::Relaxed);
            let now_on = !was_on;
            tracing::info!("tile mode {}", if now_on { "enabled" } else { "disabled" });
            if now_on {
                if let Err(e) = platform.snap_all_to_grid(grid, bounds) {
                    tracing::warn!("tile mode initial snap failed: {e}");
                }
            }
        }
        Command::Reload => {
            tracing::info!("config reload requested");
            // TODO: re-load config and update bindings
        }
        Command::Quit => {
            tracing::info!("quitting");
            std::process::exit(0);
        }
    }
}
