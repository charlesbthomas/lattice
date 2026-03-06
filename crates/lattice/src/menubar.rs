use std::sync::mpsc;

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSMenu, NSMenuItem, NSStatusBar, NSStatusItem,
};
use objc2_foundation::NSString;

use lattice_core::command::Command;

/// Set up the menu bar status item and return a handle to it.
pub fn setup(mtm: MainThreadMarker, _command_tx: mpsc::Sender<Command>) -> Retained<NSStatusItem> {
    let status_bar = NSStatusBar::systemStatusBar();
    let status_item = status_bar.statusItemWithLength(-1.0); // NSVariableStatusItemLength

    if let Some(button) = status_item.button(mtm) {
        let title = NSString::from_str("\u{229e}"); // ⊞ grid icon
        button.setTitle(&title);
    }

    let menu = NSMenu::new(mtm);

    // Reload Config
    let reload_title = NSString::from_str("Reload Config");
    let reload_key = NSString::from_str("r");
    let reload_item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            mtm.alloc(),
            &reload_title,
            None,
            &reload_key,
        )
    };
    menu.addItem(&reload_item);

    // Separator
    menu.addItem(&NSMenuItem::separatorItem(mtm));

    // Quit
    let quit_title = NSString::from_str("Quit Lattice");
    let quit_key = NSString::from_str("q");
    let quit_item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            mtm.alloc(),
            &quit_title,
            Some(objc2::sel!(terminate:)),
            &quit_key,
        )
    };
    menu.addItem(&quit_item);

    status_item.setMenu(Some(&menu));

    status_item
}

/// Run the NSApplication main event loop. This blocks forever.
pub fn run_app(mtm: MainThreadMarker) {
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    app.run();
}
