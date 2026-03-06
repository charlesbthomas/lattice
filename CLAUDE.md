# Lattice

Tiling window manager for macOS, built in Rust.

## Project Structure

Cargo workspace with four crates:

- `crates/lattice-core/` — Platform-agnostic: grid model, command enum, modal input state machine. No macOS dependencies.
- `crates/lattice-macos/` — macOS platform layer: AXUIElement accessibility API (raw FFI), CGEventTap for global hotkeys, window enumeration/move/resize via Accessibility framework, display bounds.
- `crates/lattice-config/` — Lua configuration via `mlua` (LuaJIT, vendored). Parses key combos and command strings. File watching via `notify` for hot-reload.
- `crates/lattice/` — Binary crate: clap CLI, menu bar daemon (NSStatusItem via objc2-app-kit), command dispatch loop, coordinates all components.

Other files:
- `config/default.lua` — Bundled default config, shipped as fallback
- `justfile` — Build tasks: `check`, `test`, `clippy`, `fmt`, `build`, `run`

## Build & Test

```sh
just check    # fmt-check + cargo check + clippy -D warnings + test
just run      # cargo run --bin lattice
```

Always run `just check` before committing. All clippy warnings are treated as errors.

## Key Conventions

- **Edition 2024** (Rust 1.85+)
- Workspace dependencies defined in root `Cargo.toml`
- `unsafe extern "C"` blocks for macOS FFI (Accessibility API, CGEventTap)
- `thiserror` for error types across all crates
- `tracing` for structured logging
- Conventional commits required

## Architecture Notes

- **Grid model**: Configurable NxN grid (default 12x12). `Grid::to_screen_rect()` converts grid coords to pixel coords given display bounds.
- **Input state machine**: `Normal` → leader key → `Command` mode. In command mode, keys map to `Command` enum variants. Timeout returns to normal. Escape cancels.
- **Event tap**: CGEventTap on main run loop. C callback feeds `InputStateMachine` via `Arc<TapContext>` (leaked intentionally — lives for process lifetime). Suppresses keys in command mode by returning null from callback.
- **Command dispatch**: Event tap sends `Command` via `mpsc::channel` to a background thread that executes window operations via `MacOSPlatform`.
- **Menu bar**: NSStatusItem via `objc2`/`objc2-app-kit`. Quit uses `terminate:` selector. Main thread runs `NSApplication::run()`.

## Not Yet Implemented

- `FocusDirection` / `CycleWindow` — need spatial window lookup across all visible windows
- `lattice reload` subcommand — needs IPC to running daemon
- Multi-monitor — `display_bounds()` only queries main display
- `lattice.rule()` in Lua config — app-specific placement rules (stubbed)
- Animation on window transitions
