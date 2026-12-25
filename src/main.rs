#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app_controller;
mod bar;
mod bar_settings;
mod model;
mod network;
mod overlay;
mod platform;
mod settings;
mod text_input;
mod theme;
mod tray;
mod ui;

use gpui::{App, QuitMode};

fn main() {
    let application = gpui_platform::application().with_quit_mode(QuitMode::Explicit);
    application.run(|cx: &mut App| {
        cx.set_app_identity("com.evlos.prometheus-menubar", "Prometheus Menubar");
        text_input::bind_keys(cx);
        app_controller::start_app(cx);
    });
}
