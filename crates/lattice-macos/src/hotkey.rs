use std::ffi::c_void;
use std::sync::{Arc, Mutex, mpsc};

use core_foundation::base::CFTypeRef;
use core_foundation::runloop::{CFRunLoopSourceRef, kCFRunLoopCommonModes};
use core_foundation::string::CFStringRef;
use thiserror::Error;

use lattice_core::command::Command;
use lattice_core::input::{InputResult, InputStateMachine, Key, KeyEvent, Modifiers};

// CGEventTap FFI
type CGEventTapProxy = *mut c_void;
type CGEventRef = *mut c_void;
type CFMachPortRef = *mut c_void;

type CGEventTapCallBack = unsafe extern "C" fn(
    proxy: CGEventTapProxy,
    event_type: u32,
    event: CGEventRef,
    user_info: *mut c_void,
) -> CGEventRef;

// CGEventTapLocation
const K_CG_SESSION_EVENT_TAP: u32 = 1;
// CGEventTapPlacement
const K_CG_HEAD_INSERT_EVENT_TAP: u32 = 0;
// CGEventTapOptions
const K_CG_EVENT_TAP_OPTION_DEFAULT: u32 = 0;
// CGEventType
const K_CG_EVENT_KEY_DOWN: u32 = 10;
// CGEventFlags
const FLAG_SHIFT: u64 = 1 << 17;
const FLAG_CTRL: u64 = 1 << 18;
const FLAG_ALT: u64 = 1 << 19;
const FLAG_CMD: u64 = 1 << 20;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventTapCreate(
        tap: u32,
        place: u32,
        options: u32,
        events_of_interest: u64,
        callback: CGEventTapCallBack,
        user_info: *mut c_void,
    ) -> CFMachPortRef;

    fn CGEventTapEnable(tap: CFMachPortRef, enable: bool);

    fn CGEventGetIntegerValueField(event: CGEventRef, field: u32) -> i64;
    fn CGEventGetFlags(event: CGEventRef) -> u64;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFMachPortCreateRunLoopSource(
        allocator: CFTypeRef,
        port: CFMachPortRef,
        order: i64,
    ) -> CFRunLoopSourceRef;

    fn CFRunLoopAddSource(rl: CFTypeRef, source: CFRunLoopSourceRef, mode: CFStringRef);
    fn CFRunLoopGetMain() -> CFTypeRef;
}

#[derive(Debug, Error)]
pub enum HotkeyError {
    #[error("failed to create event tap — is accessibility permission granted?")]
    TapCreationFailed,
    #[error("failed to create run loop source")]
    RunLoopSourceFailed,
}

/// Shared state accessed by the event tap callback.
pub struct TapContext {
    pub input: Mutex<InputStateMachine>,
    pub command_tx: mpsc::Sender<Command>,
    pub mode_tx: mpsc::Sender<lattice_core::input::InputMode>,
}

/// Install a global event tap on the main run loop.
///
/// # Safety
/// The `context` Arc must remain alive for the lifetime of the event tap.
/// The tap is added to the main run loop — call this before starting the app.
pub fn install_event_tap(context: Arc<TapContext>) -> Result<(), HotkeyError> {
    let event_mask: u64 = 1 << K_CG_EVENT_KEY_DOWN;

    // Leak the Arc to get a stable pointer for the C callback.
    // This is intentional — the tap lives for the process lifetime.
    let ctx_ptr = Arc::into_raw(context) as *mut c_void;

    let tap = unsafe {
        CGEventTapCreate(
            K_CG_SESSION_EVENT_TAP,
            K_CG_HEAD_INSERT_EVENT_TAP,
            K_CG_EVENT_TAP_OPTION_DEFAULT,
            event_mask,
            event_tap_callback,
            ctx_ptr,
        )
    };
    if tap.is_null() {
        // Reclaim the Arc so we don't leak
        let _ = unsafe { Arc::from_raw(ctx_ptr as *const TapContext) };
        return Err(HotkeyError::TapCreationFailed);
    }

    let source = unsafe { CFMachPortCreateRunLoopSource(std::ptr::null(), tap, 0) };
    if source.is_null() {
        let _ = unsafe { Arc::from_raw(ctx_ptr as *const TapContext) };
        return Err(HotkeyError::RunLoopSourceFailed);
    }

    unsafe {
        let main_loop = CFRunLoopGetMain();
        CFRunLoopAddSource(main_loop, source, kCFRunLoopCommonModes);
        CGEventTapEnable(tap, true);
    }

    tracing::info!("event tap installed on main run loop");
    Ok(())
}

unsafe extern "C" fn event_tap_callback(
    _proxy: CGEventTapProxy,
    event_type: u32,
    event: CGEventRef,
    user_info: *mut c_void,
) -> CGEventRef {
    if event_type != K_CG_EVENT_KEY_DOWN {
        return event;
    }

    let ctx = unsafe { &*(user_info as *const TapContext) };
    let keycode = unsafe { CGEventGetIntegerValueField(event, 9) } as u16; // kCGKeyboardEventKeycode = 9
    let flags = unsafe { CGEventGetFlags(event) };

    let key = keycode_to_key(keycode);
    let modifiers = flags_to_modifiers(flags);
    let key_event = KeyEvent::new(key, modifiers);

    let mut input = ctx.input.lock().unwrap();
    let result = input.feed(&key_event);
    let mode = input.mode();
    drop(input);

    // Notify mode changes
    ctx.mode_tx.send(mode).ok();

    match result {
        InputResult::Passthrough => event,
        InputResult::EnteredCommandMode => std::ptr::null_mut(),
        InputResult::Dispatched(cmd) => {
            ctx.command_tx.send(cmd).ok();
            std::ptr::null_mut()
        }
        InputResult::Cancelled => std::ptr::null_mut(),
        InputResult::NoMatch => std::ptr::null_mut(),
    }
}

fn flags_to_modifiers(flags: u64) -> Modifiers {
    Modifiers {
        ctrl: flags & FLAG_CTRL != 0,
        alt: flags & FLAG_ALT != 0,
        shift: flags & FLAG_SHIFT != 0,
        cmd: flags & FLAG_CMD != 0,
    }
}

/// Convert a macOS virtual key code to a platform-agnostic Key.
fn keycode_to_key(code: u16) -> Key {
    match code {
        0 => Key::Char('a'),
        1 => Key::Char('s'),
        2 => Key::Char('d'),
        3 => Key::Char('f'),
        4 => Key::Char('h'),
        5 => Key::Char('g'),
        6 => Key::Char('z'),
        7 => Key::Char('x'),
        8 => Key::Char('c'),
        9 => Key::Char('v'),
        11 => Key::Char('b'),
        12 => Key::Char('q'),
        13 => Key::Char('w'),
        14 => Key::Char('e'),
        15 => Key::Char('r'),
        16 => Key::Char('y'),
        17 => Key::Char('t'),
        18 => Key::Char('1'),
        19 => Key::Char('2'),
        20 => Key::Char('3'),
        21 => Key::Char('4'),
        22 => Key::Char('6'),
        23 => Key::Char('5'),
        24 => Key::Char('='),
        25 => Key::Char('9'),
        26 => Key::Char('7'),
        27 => Key::Char('-'),
        28 => Key::Char('8'),
        29 => Key::Char('0'),
        30 => Key::Char(']'),
        31 => Key::Char('o'),
        32 => Key::Char('u'),
        33 => Key::Char('['),
        34 => Key::Char('i'),
        35 => Key::Char('p'),
        36 => Key::Return,
        37 => Key::Char('l'),
        38 => Key::Char('j'),
        39 => Key::Char('\''),
        40 => Key::Char('k'),
        41 => Key::Char(';'),
        42 => Key::Char('\\'),
        43 => Key::Char(','),
        44 => Key::Char('/'),
        45 => Key::Char('n'),
        46 => Key::Char('m'),
        47 => Key::Char('.'),
        48 => Key::Tab,
        49 => Key::Space,
        50 => Key::Char('`'),
        51 => Key::Backspace,
        53 => Key::Escape,
        _ => Key::Unknown(code),
    }
}
