#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use easy_harvest::{app, instance};

fn main() -> iced::Result {
    let instance = instance::claim();
    if matches!(instance, instance::Instance::Second) {
        instance::show_already_running();
        return Ok(());
    }
    // Install the freedesktop icon so app launchers (GNOME, KDE, etc.) show
    // the Easy Harvest icon.  No-op on non-Linux platforms.
    easy_harvest_platform::autostart::install_icon();

    let result = app::run();
    drop(instance);
    result
}
