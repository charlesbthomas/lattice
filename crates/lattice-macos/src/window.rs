use core_foundation::array::CFArray;
use core_foundation::base::{CFTypeRef, TCFType};
use core_foundation::dictionary::CFDictionary;
use core_foundation::number::CFNumber;
use core_foundation::string::CFString;
use core_graphics::geometry::CGRect;
use thiserror::Error;

use lattice_core::command::{CommandHandler, WindowInfo};
use lattice_core::grid::{self, DisplayBounds, Grid, ScreenRect};

use crate::accessibility::{AXElement, AccessibilityError};

const K_CG_WINDOW_LIST_OPTION_ON_SCREEN_ONLY: u32 = 1 << 0;
const K_CG_WINDOW_LIST_EXCLUDE_DESKTOP_ELEMENTS: u32 = 1 << 4;
const K_CG_NULL_WINDOW_ID: u32 = 0;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGWindowListCopyWindowInfo(option: u32, relative_to: u32) -> CFTypeRef;
    fn CGMainDisplayID() -> u32;
    fn CGDisplayBounds(display: u32) -> CGRect;
}

#[derive(Debug, Error)]
pub enum WindowError {
    #[error("accessibility: {0}")]
    Accessibility(#[from] AccessibilityError),
    #[error("no focused window")]
    NoFocusedWindow,
    #[error("window not found: {0}")]
    NotFound(u64),
}

/// macOS platform implementation for window management.
pub struct MacOSPlatform;

impl Default for MacOSPlatform {
    fn default() -> Self {
        Self
    }
}

impl MacOSPlatform {
    pub fn new() -> Self {
        Self
    }

    /// Get the usable display bounds (approximation — excludes menu bar).
    pub fn display_bounds() -> DisplayBounds {
        let display_id = unsafe { CGMainDisplayID() };
        let bounds = unsafe { CGDisplayBounds(display_id) };
        // Approximate menu bar height. A more accurate implementation would
        // use NSScreen.visibleFrame via AppKit.
        let menu_bar_height = 25.0;
        DisplayBounds {
            x: bounds.origin.x,
            y: bounds.origin.y + menu_bar_height,
            width: bounds.size.width,
            height: bounds.size.height - menu_bar_height,
        }
    }

    /// Get the focused window's AXElement.
    fn focused_ax_window() -> Result<AXElement, WindowError> {
        let system = AXElement::system_wide();
        let app = system
            .child_element("AXFocusedApplication")
            .map_err(|_| WindowError::NoFocusedWindow)?;
        let window = app
            .child_element("AXFocusedWindow")
            .map_err(|_| WindowError::NoFocusedWindow)?;
        Ok(window)
    }

    /// Snap all visible user windows into a tiled grid layout.
    ///
    /// Windows are discovered via CGWindowList and filtered to normal-layer
    /// (layer == 0) windows with a minimum size. They are assigned tiled
    /// positions in Z-order (front-most first). Each application's AX windows
    /// are used so that non-focused windows can be repositioned without
    /// requiring a focus change.
    pub fn snap_all_to_grid(&self, grid_cfg: &Grid, bounds: DisplayBounds) -> Result<(), WindowError> {
        // Collect visible user windows: (pid, in-app-index)
        // We read the CGWindowList in Z-order (front to back), skip non-user
        // layers, then for each unique PID enumerate its AX windows in the
        // same order they appear in the list.
        let info_ref = unsafe {
            CGWindowListCopyWindowInfo(
                K_CG_WINDOW_LIST_OPTION_ON_SCREEN_ONLY | K_CG_WINDOW_LIST_EXCLUDE_DESKTOP_ELEMENTS,
                K_CG_NULL_WINDOW_ID,
            )
        };
        if info_ref.is_null() {
            return Ok(());
        }

        let array: CFArray = unsafe { CFArray::wrap_under_create_rule(info_ref.cast()) };

        // Ordered list of (pid, per-app window index) — one entry per user window.
        let mut window_slots: Vec<(i32, usize)> = Vec::new();
        // Track how many windows we have seen per PID so far (to assign AX index).
        let mut pid_counter: std::collections::HashMap<i32, usize> = std::collections::HashMap::new();

        for i in 0..array.len() {
            let Some(dict_ref) = array.get(i) else { continue };
            let dict: CFDictionary<CFString, CFTypeRef> =
                unsafe { CFDictionary::wrap_under_get_rule((*dict_ref).cast()) };

            // Only normal (layer 0) windows — skips Dock, menu bar extras, etc.
            let layer = dict_get_i64(&dict, "kCGWindowLayer").unwrap_or(1);
            if layer != 0 {
                continue;
            }

            let bounds_tuple = dict_get_bounds(&dict);
            // Skip invisible / minimised-to-Dock stubs.
            if bounds_tuple.2 < 50.0 || bounds_tuple.3 < 50.0 {
                continue;
            }

            let pid = dict_get_i64(&dict, "kCGWindowOwnerPID").unwrap_or(0) as i32;
            if pid <= 0 {
                continue;
            }

            let idx = pid_counter.entry(pid).or_insert(0);
            window_slots.push((pid, *idx));
            *idx += 1;
        }

        let n = window_slots.len();
        if n == 0 {
            return Ok(());
        }

        let layout = grid::tile_layout(n, grid_cfg.cols, grid_cfg.rows);

        // Cache AX windows per PID so we don't re-query for every slot.
        let mut ax_cache: std::collections::HashMap<i32, Vec<crate::accessibility::AXElement>> =
            std::collections::HashMap::new();

        for (slot_idx, (pid, app_win_idx)) in window_slots.iter().enumerate() {
            if slot_idx >= layout.len() {
                break;
            }
            let grid_rect = layout[slot_idx];
            let screen_rect = match grid_cfg.to_screen_rect(grid_rect, bounds) {
                Ok(r) => r,
                Err(e) => {
                    tracing::warn!("tile layout rect invalid: {e}");
                    continue;
                }
            };

            let ax_windows = ax_cache.entry(*pid).or_insert_with(|| {
                let app = crate::accessibility::AXElement::application(*pid);
                app.attribute_array("AXWindows").unwrap_or_default()
            });

            if let Some(win) = ax_windows.get(*app_win_idx) {
                if let Err(e) = win.set_position(screen_rect.x, screen_rect.y) {
                    tracing::debug!(pid, app_win_idx, "set_position failed: {e}");
                }
                if let Err(e) = win.set_size(screen_rect.width, screen_rect.height) {
                    tracing::debug!(pid, app_win_idx, "set_size failed: {e}");
                }
            }
        }

        Ok(())
    }

    /// Set the focused window's position and size.
    pub fn set_focused_window_frame(&self, frame: ScreenRect) -> Result<(), WindowError> {
        let window = Self::focused_ax_window()?;
        window.set_position(frame.x, frame.y)?;
        window.set_size(frame.width, frame.height)?;
        Ok(())
    }
}

impl CommandHandler for MacOSPlatform {
    type Error = WindowError;

    fn focused_window(&self) -> Result<Option<WindowInfo>, Self::Error> {
        let system = AXElement::system_wide();
        let app = match system.child_element("AXFocusedApplication") {
            Ok(app) => app,
            Err(_) => return Ok(None),
        };
        let window = match app.child_element("AXFocusedWindow") {
            Ok(w) => w,
            Err(_) => return Ok(None),
        };

        let (x, y) = window.position().unwrap_or((0.0, 0.0));
        let (w, h) = window.size().unwrap_or((0.0, 0.0));
        let title = window.string_attribute("AXTitle").unwrap_or_default();
        let app_name = app.string_attribute("AXTitle").unwrap_or_default();
        let pid = app.pid().unwrap_or(0);

        Ok(Some(WindowInfo {
            id: pid as u64,
            title,
            app_name,
            frame: ScreenRect {
                x,
                y,
                width: w,
                height: h,
            },
        }))
    }

    fn set_window_frame(&self, _window_id: u64, frame: ScreenRect) -> Result<(), Self::Error> {
        self.set_focused_window_frame(frame)
    }

    fn focus_window(&self, _window_id: u64) -> Result<(), Self::Error> {
        // TODO: Activate specific app by PID and raise window.
        Ok(())
    }

    fn list_windows(&self) -> Result<Vec<WindowInfo>, Self::Error> {
        let mut windows = Vec::new();
        let info_ref = unsafe {
            CGWindowListCopyWindowInfo(
                K_CG_WINDOW_LIST_OPTION_ON_SCREEN_ONLY | K_CG_WINDOW_LIST_EXCLUDE_DESKTOP_ELEMENTS,
                K_CG_NULL_WINDOW_ID,
            )
        };
        if info_ref.is_null() {
            return Ok(windows);
        }

        let array: CFArray = unsafe { CFArray::wrap_under_create_rule(info_ref.cast()) };

        for i in 0..array.len() {
            // CFArray::get returns Option<ItemRef<*const c_void>>
            let Some(dict_ref) = array.get(i) else {
                continue;
            };
            let dict: CFDictionary<CFString, CFTypeRef> =
                unsafe { CFDictionary::wrap_under_get_rule((*dict_ref).cast()) };

            let pid = dict_get_i64(&dict, "kCGWindowOwnerPID").unwrap_or(0);
            let owner = dict_get_string(&dict, "kCGWindowOwnerName").unwrap_or_default();
            let name = dict_get_string(&dict, "kCGWindowName").unwrap_or_default();
            let bounds = dict_get_bounds(&dict);

            windows.push(WindowInfo {
                id: pid as u64,
                title: name,
                app_name: owner,
                frame: ScreenRect {
                    x: bounds.0,
                    y: bounds.1,
                    width: bounds.2,
                    height: bounds.3,
                },
            });
        }

        Ok(windows)
    }
}

fn dict_get_i64(dict: &CFDictionary<CFString, CFTypeRef>, key: &str) -> Option<i64> {
    let cf_key = CFString::new(key);
    let value = dict.find(cf_key.as_concrete_TypeRef())?;
    let num: CFNumber = unsafe { CFNumber::wrap_under_get_rule((*value).cast()) };
    num.to_i64()
}

fn dict_get_string(dict: &CFDictionary<CFString, CFTypeRef>, key: &str) -> Option<String> {
    let cf_key = CFString::new(key);
    let value = dict.find(cf_key.as_concrete_TypeRef())?;
    let s: CFString = unsafe { CFString::wrap_under_get_rule((*value).cast()) };
    Some(s.to_string())
}

fn dict_get_bounds(dict: &CFDictionary<CFString, CFTypeRef>) -> (f64, f64, f64, f64) {
    let x = dict_get_i64(dict, "X").unwrap_or(0) as f64;
    let y = dict_get_i64(dict, "Y").unwrap_or(0) as f64;
    let w = dict_get_i64(dict, "Width").unwrap_or(0) as f64;
    let h = dict_get_i64(dict, "Height").unwrap_or(0) as f64;
    (x, y, w, h)
}
