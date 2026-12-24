#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use easy_harvest::{Instance, claim, run, show_already_running};

fn main() -> iced::Result {
    let guard = match claim() {
        Instance::Only(guard) => guard,
        Instance::Second => {
            show_already_running();
            return Ok(());
        }
    };
    let result = run(guard.as_ref().err().map(ToString::to_string));
    drop(guard);
    result
}
