#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    forwardclash::start()
}
