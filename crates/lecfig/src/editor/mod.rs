//! The figure editor: the real Typst render of the figure, with a keyboard-first overlay
//! (cursor, pins, selection, wire in progress) drawn on top. Every change is saved at
//! once, so the tinymist preview of the notes follows along.
//!
//! - `doc.rs`: what a figure kind provides ([`doc::Doc`]); `circuit.rs`, `block.rs` and
//!   `magnetic.rs` implement it and add the keys only their kind has.
//! - `app.rs`: editor state, undo, and the actions shared by all kinds.
//! - `commands.rs`: one command table per mode, for both the keys and the side panel.
//! - `menu.rs`: the pickers. `view.rs`: coordinates. `ui.rs`: the window.

mod app;
mod block;
mod circuit;
mod commands;
mod doc;
mod magnetic;
mod menu;
mod ui;
mod view;

#[cfg(test)]
mod tests;

use std::path::PathBuf;

use eframe::egui;

pub fn run(path: PathBuf) -> Result<(), String> {
    let fig = crate::course::read_figure(&path)?;
    let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let title = format!("lecfig – {name}");
    let mut viewport = egui::ViewportBuilder::default().with_title(&title).with_inner_size([1100.0, 720.0]).with_app_id("lecfig");
    if std::env::var("LECFIG_SCREENSHOT").is_ok() {
        // Test runs should not take the keyboard from whatever the user is doing.
        viewport = viewport.with_active(false);
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native(&title, options, Box::new(move |cc| Ok(Box::new(ui::Editor::new(cc.egui_ctx.clone(), path, fig)))))
        .map_err(|e| e.to_string())
}
