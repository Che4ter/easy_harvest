#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use easy_harvest::{app, instance};

fn main() -> iced::Result {
    let guard = match instance::claim() {
        instance::Instance::Only(guard) => guard,
        instance::Instance::Second => {
            if !instance::show_running_copy() {
                instance::show_already_running();
            }
            return Ok(());
        }
    };
    let result = app::run(guard.as_ref().err().map(ToString::to_string));
    drop(guard);
    result
}
