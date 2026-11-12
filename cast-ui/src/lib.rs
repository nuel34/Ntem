//! cast-ui: iced UI for the Cast launcher.

pub mod launcher_window;
pub mod theme;

/// Launch the iced application.
pub fn run() {
    launcher_window::run().expect("failed to run Cast UI");
}
