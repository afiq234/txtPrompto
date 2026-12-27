#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

fn main() {
    txtpromto::app::run(std::env::args_os().nth(1).map(Into::into));
}
