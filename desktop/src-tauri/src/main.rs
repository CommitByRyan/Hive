#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod shell;
mod sidecar;

fn main() {
    shell::run()
}
