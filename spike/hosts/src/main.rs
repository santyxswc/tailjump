//! @file main.rs
//! @brief Entry point of the hosts spike: one RESULT line for each question.
//! @author Santiago Caicedo
//! @date 2026-12-29
//! @copyright Apache-2.0

mod common;
#[cfg(any(target_os = "macos", feature = "check-macos"))]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod mac;
#[cfg(any(windows, feature = "check-windows"))]
#[cfg_attr(not(windows), allow(dead_code))]
mod win;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(windows)]
    win::main(&args);
    #[cfg(target_os = "macos")]
    mac::main(&args);
    #[cfg(not(any(windows, target_os = "macos")))]
    println!("RESULT host n/a nothing to measure on this system {args:?}");
}
