mod app;
#[cfg(test)]
mod app_tests;
mod assistant;
mod attachments;
mod backend;
mod backgrounds;
mod chats;
mod comments;
mod concept;
mod connectors;
mod contrast;
mod demo;
mod dialogs;
mod doc;
mod editor;
mod fonts;
mod images;
mod import;
mod interview;
mod library;
mod local;
mod math;
mod mention;
mod onboarding;
mod orb;
mod profile;
mod readonly;
mod reveal;
mod settings;
mod theme;
mod theme_editor;
mod transfer;
mod ui;
mod usage;
mod verify;
mod versions;
mod voice;
mod window_state;

use rune::AppSpec;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let saved = backend::data_dir(&args).ok().and_then(|dir| window_state::load(&dir));
    let spec = AppSpec {
        min_size: Some((900.0, 600.0)),
        fonts: fonts::FONTS,
        families: (fonts::SANS, fonts::MONO),
        setup: Some(app::setup),
        poll: Some(app::poll),
        on_key: Some(app::on_key),
        ..AppSpec::new("Quill", (1280.0, 840.0), app::App::boot, app::view)
    };
    window_state::apply(rune::App::new(spec), saved)
        // A standard titled window on macOS, as the Tauri app has: the view draws no
        // titlebar of its own, so content under a transparent one met the traffic lights.
        .chrome(rune::Chrome { full_size_content: false, ..rune::Chrome::DEFAULT })
        .recover_panics_with(app::crash_view)
        .capture_panic_location(true)
        .on_window(window_state::remember)
        .on_ready(window_state::keep_on_screen)
        .on_close(app::exit)
        .on_quit(app::exit)
        .run();
}
