//! Donburi's window. It only shows and asks; `donburi-core` does the work, as for the CLI.

mod app;
mod art;
mod icon;
mod jobs;
mod style;
#[cfg(test)]
mod tests;
mod view;

use donburi_core::store::Paths;
use iced::{Size, window};

fn main() -> iced::Result {
    let paths = match Paths::from_env() {
        Ok(paths) => paths,
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    };
    iced::application(
        move || app::App::start(paths.clone()),
        app::App::update,
        app::App::view,
    )
    .title("Donburi")
    .theme(app::App::theme)
    .subscription(app::App::subscription)
    .window(window::Settings {
        size: Size::new(1160.0, 800.0),
        min_size: Some(Size::new(720.0, 480.0)),
        platform_specific: window::settings::PlatformSpecific {
            application_id: "donburi".into(),
            ..Default::default()
        },
        ..Default::default()
    })
    .run()
}
