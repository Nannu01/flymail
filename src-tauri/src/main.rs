// Hides the console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // A process of the app's own that only reads a PDF (`agents::pdf`).
    if std::env::args().nth(1).as_deref() == Some(flymail_lib::PDF_TEXT) {
        std::process::exit(flymail_lib::pdf_text());
    }
    flymail_lib::run();
}
