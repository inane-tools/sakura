//! The sign-in window as a program of its own, for Linux: WebKit is loaded with the program that uses it, and would
//! weigh on the app from its start.
#[cfg(target_os = "linux")]
mod session;
#[cfg(target_os = "linux")]
mod window;

fn main() {
    #[cfg(target_os = "linux")]
    window::run();
}
