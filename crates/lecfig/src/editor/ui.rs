//! The window: the real Typst render of the figure with the overlay (cursor, pins,
//! selection, what is being drawn) on top, a status bar, the keys panel and the pickers.
//! Keys and clicks go to [`App`]; nothing here edits the figure itself.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};

use eframe::egui::{self, Color32, Key, Pos2, Rect, Sense, Stroke, Vec2};
use lecfig_core::model::{Figure, Pt};

use super::app::{App, InsertTarget, Mode, Request};
use super::commands::{self, K, Panel};
use super::doc::{Field, ItemRef, Outline, TextRef};
use super::view::{CM, CellMap, Mark, PT_PER_CM, Style, View};
use super::{block, circuit, magnetic};
use crate::render::{FigWorld, GridTransform, Rendered};

const ACCENT: Color32 = Color32::from_rgb(0, 120, 215);
const CURSOR: Color32 = Color32::from_rgb(220, 50, 47);
const PIN: Color32 = Color32::from_rgb(90, 140, 200);

fn translucent(c: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha)
}

// ---------------------------------------------------------------- render thread

struct Job {
    json: String,
    ppp: f32,
    zoom: f32,
}

struct Done {
    zoom: f32,
    json: String,
    result: Result<Rendered, String>,
}

fn spawn_renderer(root: PathBuf, ctx: egui::Context) -> (Sender<Job>, Receiver<Done>) {
    let (jtx, jrx) = mpsc::channel::<Job>();
    let (dtx, drx) = mpsc::channel::<Done>();
    std::thread::spawn(move || {
        let mut world = FigWorld::new(&root);
        while let Ok(mut job) = jrx.recv() {
            // Only the newest state matters.
            while let Ok(newer) = jrx.try_recv() {
                job = newer;
            }
            let result = world.render(&job.json, job.ppp);
            if dtx.send(Done { zoom: job.zoom, json: job.json, result }).is_err() {
                break;
            }
            ctx.request_repaint();
        }
    });
    (jtx, drx)
}

/// The latest good render: texture plus where its pixels sit on the page.
struct Shown {
    texture: egui::TextureHandle,
    size: (u32, u32),
    transform: GridTransform,
    /// The figure state and zoom it shows.
    json: String,
    zoom: f32,
}

/// A mouse drag with the primary button.
enum Drag {
    /// Moves the selection; `start` is the snapped figure point where it began.
    Move { start: Pt, original: Box<Figure> },
    Pan,
}

/// Debug hook (LECFIG_SCREENSHOT=out.png, LECFIG_KEYS=…): after the first render, type the
/// keys, save a screenshot of the window and quit.
struct Script {
    keys: String,
    out: PathBuf,
    stage: u8,
}

pub struct Editor {
    app: App,
    view: View,
    jobs: Sender<Job>,
    done: Receiver<Done>,
    /// The state and zoom last sent to the renderer.
    requested: (String, f32),
    shown: Option<Shown>,
    /// The figure state the last finished render (good or bad) belongs to.
    rendered_json: String,
    typst_error: Option<String>,
    drag: Option<Drag>,
    /// Last pointer position seen while placing, so only real mouse moves move the part.
    last_hover: Option<Pos2>,
    /// Centre the figure once a render shows the current state (new window, `z`, preset).
    centre: bool,
    script: Option<Script>,
}

impl Editor {
    pub fn new(ctx: egui::Context, path: PathBuf, fig: Figure) -> Editor {
        let root = path.parent().map(|p| p.to_path_buf()).unwrap_or_default();
        let (jobs, done) = spawn_renderer(root, ctx);
        let script = std::env::var("LECFIG_SCREENSHOT")
            .ok()
            .map(|out| Script { keys: std::env::var("LECFIG_KEYS").unwrap_or_default(), out: PathBuf::from(out), stage: 0 });
        Editor {
            app: App::new(path, fig),
            view: View::default(),
            jobs,
            done,
            requested: (String::new(), 0.0),
            shown: None,
            rendered_json: String::new(),
            typst_error: None,
            drag: None,
            last_hover: None,
            centre: true,
            script,
        }
    }

    fn request_render(&mut self, dpr: f32) {
        let json = self.app.fig.to_json();
        if json != self.requested.0 || (self.view.zoom - self.requested.1).abs() > 1e-3 {
            let ppp = CM * self.view.zoom / PT_PER_CM * dpr;
            let _ = self.jobs.send(Job { json: json.clone(), ppp, zoom: self.view.zoom });
            self.requested = (json, self.view.zoom);
        }
    }

    fn receive(&mut self, ctx: &egui::Context) {
        while let Ok(done) = self.done.try_recv() {
            self.rendered_json = done.json.clone();
            match done.result {
                Ok(r) => {
                    self.typst_error = None;
                    let image = egui::ColorImage::from_rgba_premultiplied([r.width as usize, r.height as usize], &r.rgba);
                    let texture = ctx.load_texture("figure", image, egui::TextureOptions::LINEAR);
                    // Circuits and magnetic figures bring their grid; block diagrams are
                    // measured in cm from the page corner, y down.
                    let cm_px = CM * done.zoom * ctx.pixels_per_point();
                    let transform = r.transform.unwrap_or(GridTransform { origin: (0.0, 0.0), unit: (cm_px, cm_px) });
                    let cells: Vec<(Pt, Pt)> = r
                        .cells
                        .iter()
                        .map(|(cell, (x, y))| {
                            let (gx, gy) = transform.to_grid(*x, *y);
                            (*cell, Pt(gx, gy))
                        })
                        .collect();
                    self.view.cells = (!cells.is_empty()).then(|| CellMap::new(&cells));
                    self.shown = Some(Shown { texture, size: (r.width, r.height), transform, json: done.json, zoom: done.zoom });
                }
                Err(e) => self.typst_error = Some(e),
            }
        }
        // The figure kind decides what figure coordinates are.
        self.view.y_down = self.app.doc().y_down();
        if !self.view.y_down {
            self.view.cells = None;
        } else if self.view.cells.is_none() {
            self.view.cells = Some(CellMap::default());
        }
    }

    // ------------------------------------------------------------ input

    fn handle_events(&mut self, ctx: &egui::Context) {
        let events = ctx.input(|i| i.events.clone());
        for ev in events {
            // The label input takes the keys from here on.
            if matches!(self.app.mode, Mode::Insert(_)) {
                return;
            }
            match ev {
                egui::Event::Text(t) => {
                    for c in t.chars() {
                        self.app.key(K::Char(c));
                    }
                }
                egui::Event::Key { key, pressed: true, modifiers, .. } => {
                    if let Some(k) = to_key(key, modifiers) {
                        self.app.key(k);
                    }
                }
                _ => {}
            }
        }
    }

    fn handle_request(&mut self, ctx: &egui::Context) {
        match self.app.request.take() {
            Some(Request::ResetView) => {
                self.view.reset();
                self.centre = true;
            }
            Some(Request::Quit) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            None => {}
        }
    }

    fn mouse(&mut self, ui: &egui::Ui, canvas: Rect, response: &egui::Response) {
        // Zoom with the wheel, about the pointer.
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if response.hovered() && scroll != 0.0
            && let Some(m) = response.hover_pos() {
                self.view.zoom_about(canvas, m, (scroll / 400.0).exp());
            }
        // Pan with the middle or right button.
        if response.dragged_by(egui::PointerButton::Middle) || response.dragged_by(egui::PointerButton::Secondary) {
            self.pan(response.drag_delta());
            return;
        }
        let fine = self.app.fine;
        let snapped = |editor: &Editor, pos: Pos2| editor.app.doc().snap(editor.view.to_figure(canvas, pos), fine);
        match self.app.mode {
            Mode::Place { .. } => {
                if let Some(h) = response.hover_pos() {
                    if self.last_hover.is_some_and(|l| l != h) {
                        self.app.cursor = snapped(self, h);
                        self.app.update_place();
                    }
                    self.last_hover = Some(h);
                }
                if response.clicked() {
                    self.app.commit_place();
                }
                return;
            }
            // Drawing: a click is Enter at that point.
            Mode::Wire { .. } | Mode::Voltage { .. } | Mode::Line { .. } => {
                if let Some(pos) = response.interact_pointer_pos().filter(|_| response.clicked()) {
                    self.app.cursor = self.app.doc().click_point(self.view.to_figure(canvas, pos), fine);
                    self.app.key(K::Enter);
                }
                if response.dragged_by(egui::PointerButton::Primary) {
                    self.pan(response.drag_delta());
                }
                return;
            }
            Mode::Normal => {}
            Mode::Move { .. } | Mode::Menu(_) | Mode::Insert(_) => return,
        }
        self.last_hover = response.hover_pos();
        if let Some(pos) = response.interact_pointer_pos().filter(|_| response.clicked()) {
            let shift = ui.input(|i| i.modifiers.shift);
            self.app.click(self.view.to_figure(canvas, pos), shift);
        }
        if response.drag_started_by(egui::PointerButton::Primary) {
            let origin = ui.input(|i| i.pointer.press_origin()).or(response.interact_pointer_pos());
            self.drag = Some(Drag::Pan);
            if let Some(origin) = origin {
                let p = self.view.to_figure(canvas, origin);
                if let Some(&it) = self.app.doc().items_at(p).first() {
                    if !self.app.sel.contains(&it) {
                        self.app.sel = vec![it];
                    }
                    if self.app.doc().move_help(&self.app.sel).is_some() {
                        self.drag = Some(Drag::Move { start: snapped(self, origin), original: Box::new(self.app.fig.clone()) });
                    }
                }
            }
        }
        if response.dragged_by(egui::PointerButton::Primary) {
            match &self.drag {
                Some(Drag::Move { start, original }) => {
                    if let Some(pos) = response.interact_pointer_pos() {
                        let (start, original) = (*start, (**original).clone());
                        let d = snapped(self, pos) - start;
                        self.app.drag_to(&original, d);
                    }
                }
                Some(Drag::Pan) | None => self.pan(response.drag_delta()),
            }
        }
        if response.drag_stopped()
            && let Some(Drag::Move { original, .. }) = self.drag.take() {
                self.app.keep(*original);
            }
    }

    fn pan(&mut self, d: Vec2) {
        if let Some(p) = &mut self.view.pan {
            *p += d;
        }
    }

    fn run_script(&mut self, ctx: &egui::Context) {
        let Some(script) = &mut self.script else { return };
        match script.stage {
            // Wait for the first render, then type.
            0 if self.shown.is_some() => {
                let keys: Vec<K> = script
                    .keys
                    .chars()
                    .map(|c| match c {
                        '\n' => K::Enter,
                        '\x1b' => K::Esc,
                        '\t' => K::Tab,
                        c => K::Char(c),
                    })
                    .collect();
                script.stage = 1;
                for k in keys {
                    self.app.key(k);
                }
                self.handle_request(ctx);
            }
            // Wait until the render of the current state is on screen.
            1 => {
                if self.rendered_json == self.app.fig.to_json() {
                    script.stage = 2;
                }
            }
            2..=5 => script.stage += 1,
            6 => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
                script.stage = 7;
            }
            _ => {
                let shot = ctx.input(|i| {
                    i.events.iter().find_map(|e| if let egui::Event::Screenshot { image, .. } = e { Some(image.clone()) } else { None })
                });
                if let Some(img) = shot {
                    let rgba: Vec<u8> = img.pixels.iter().flat_map(|p| p.to_array()).collect();
                    let _ = crate::write_png(&script.out, img.size[0] as u32, img.size[1] as u32, &rgba);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(30));
    }

    // ------------------------------------------------------------ drawing

    fn status_bar(&self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(self.app.mode_name()).strong().color(ACCENT));
            ui.separator();
            ui.label(format!("{} · {}", self.app.fig.kind(), self.app.doc().menu().title()));
            ui.separator();
            ui.label(format!("({}, {})", fmt(self.app.cursor.0), fmt(self.app.cursor.1)));
            if !self.app.sel.is_empty() {
                ui.separator();
                ui.label(format!("{} selected", self.app.sel.len()));
            }
            ui.separator();
            let red = Color32::from_rgb(200, 30, 30);
            match (&self.typst_error, &self.app.save_error) {
                (Some(e), _) => ui.label(egui::RichText::new(format!("Typst: {e}")).color(red)),
                (None, Some(e)) => ui.label(egui::RichText::new(e).color(red)),
                (None, None) => ui.label(&self.app.message),
            };
        });
    }

    fn canvas(&mut self, ui: &mut egui::Ui, canvas: Rect, response: &egui::Response) {
        let painter = ui.painter_at(canvas);
        if self.centre {
            let json = self.app.fig.to_json();
            let current = self.shown.as_ref().filter(|s| s.json == json && (s.zoom - self.view.zoom).abs() < 1e-3);
            if let Some(s) = current {
                let dpr = ui.ctx().pixels_per_point();
                let img = Vec2::new(s.size.0 as f32, s.size.1 as f32) / dpr;
                let origin = Vec2::new(s.transform.origin.0, s.transform.origin.1) / dpr;
                self.view.pan = Some((canvas.size() - img) / 2.0 + origin);
                self.centre = false;
            }
        }
        self.mouse(ui, canvas, response);
        self.grid(&painter, canvas);

        // The render, placed by its own grid transform.
        match &self.shown {
            Some(s) => {
                let (tl, br) = (s.transform.to_grid(0.0, 0.0), s.transform.to_grid(s.size.0 as f32, s.size.1 as f32));
                let rect = Rect::from_two_pos(self.view.page_to_screen(canvas, Pt(tl.0, tl.1)), self.view.page_to_screen(canvas, Pt(br.0, br.1)));
                painter.rect_filled(rect.expand(1.0), 2.0, Color32::from_gray(210));
                painter.image(s.texture.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
            }
            None => {
                let text = "rendering … (the first render loads fonts and packages)";
                painter.text(canvas.center(), egui::Align2::CENTER_CENTER, text, egui::FontId::proportional(16.0), Color32::GRAY);
            }
        }
        self.overlay(&painter, canvas);
    }

    /// Dots on whole figure coordinates (grid points, block-diagram cells).
    fn grid(&self, painter: &egui::Painter, canvas: Rect) {
        let corners = [canvas.left_top(), canvas.right_top(), canvas.left_bottom(), canvas.right_bottom()].map(|c| self.view.to_figure(canvas, c));
        let (mut lo, mut hi) = (corners[0], corners[0]);
        for c in corners {
            lo = Pt(lo.0.min(c.0), lo.1.min(c.1));
            hi = Pt(hi.0.max(c.0), hi.1.max(c.1));
        }
        let (nx, ny) = ((hi.0 - lo.0).ceil() + 1.0, (hi.1 - lo.1).ceil() + 1.0);
        if self.view.unit() < 12.0 || nx * ny > 40_000.0 {
            return;
        }
        for x in (lo.0.floor() as i64)..=(hi.0.ceil() as i64) {
            for y in (lo.1.floor() as i64)..=(hi.1.ceil() as i64) {
                painter.circle_filled(self.view.to_screen(canvas, Pt(x as f64, y as f64)), 1.2, Color32::from_gray(185));
            }
        }
    }

    fn overlay(&self, painter: &egui::Painter, canvas: Rect) {
        let doc = self.app.doc();
        let at = |p: Pt| self.view.to_screen(canvas, p);
        // What a key would act on, while nothing is selected.
        if matches!(self.app.mode, Mode::Normal) && self.app.sel.is_empty()
            && let Some(o) = doc.items_at(self.app.cursor).first().and_then(|it| doc.outline(*it)) {
                self.outline(painter, canvas, &o, false);
            }
        for it in &self.app.sel {
            if let Some(o) = doc.outline(*it) {
                self.outline(painter, canvas, &o, true);
            }
        }
        let marks = match &self.app.fig {
            Figure::Circuit(_) => circuit::marks(&self.app),
            Figure::Block(_) => block::marks(&self.app),
            Figure::Magnetic(_) => magnetic::marks(&self.app),
        };
        for m in marks {
            match m {
                Mark::Pin(p) => {
                    painter.circle_stroke(at(p), 2.5, Stroke::new(1.0, PIN));
                }
                Mark::HotPin(p) => {
                    painter.circle_filled(at(p), 4.0, translucent(ACCENT, 120));
                }
                Mark::Path(pts, style) => {
                    let color = if style == Style::Accent { ACCENT } else { translucent(ACCENT, 150) };
                    let screen: Vec<Pos2> = pts.into_iter().map(at).collect();
                    for s in screen.windows(2) {
                        painter.line_segment([s[0], s[1]], Stroke::new(2.0, color));
                    }
                }
                Mark::Arrow(a, b) => {
                    painter.arrow(at(a), at(b) - at(a), Stroke::new(1.0, translucent(CURSOR, 120)));
                }
                Mark::Cell(p) => {
                    let r = Rect::from_center_size(at(p), egui::vec2(34.0, 26.0));
                    painter.rect_stroke(r, 4.0, Stroke::new(1.0, translucent(CURSOR, 140)), egui::StrokeKind::Outside);
                }
            }
        }
        // The cursor.
        let c = at(self.app.cursor);
        let r = 7.0;
        painter.line_segment([c - Vec2::X * r, c + Vec2::X * r], Stroke::new(1.5, CURSOR));
        painter.line_segment([c - Vec2::Y * r, c + Vec2::Y * r], Stroke::new(1.5, CURSOR));
        painter.circle_stroke(c, 3.5, Stroke::new(1.0, CURSOR));
    }

    /// An item's outline: blue when selected, faint red when only under the cursor.
    fn outline(&self, painter: &egui::Painter, canvas: Rect, o: &Outline, selected: bool) {
        let at = |p: Pt| self.view.to_screen(canvas, p);
        let color = if selected { ACCENT } else { translucent(CURSOR, 140) };
        match o {
            Outline::Box(lo, hi) => {
                let r = Rect::from_two_pos(at(*lo), at(*hi));
                if selected {
                    painter.rect_filled(r, 3.0, translucent(ACCENT, 28));
                }
                painter.rect_stroke(r, 3.0, Stroke::new(if selected { 1.2 } else { 1.0 }, color), egui::StrokeKind::Outside);
            }
            Outline::Path(pts) => {
                let line = if selected { translucent(ACCENT, 110) } else { translucent(CURSOR, 70) };
                let screen: Vec<Pos2> = pts.iter().map(|p| at(*p)).collect();
                for s in screen.windows(2) {
                    painter.line_segment([s[0], s[1]], Stroke::new(3.0, line));
                }
            }
            Outline::Ring(p) => {
                painter.circle_stroke(at(*p), 12.0, Stroke::new(if selected { 2.0 } else { 1.0 }, color));
            }
        }
    }

    fn popups(&mut self, ctx: &egui::Context) {
        // Pickers (which-key style).
        if let Mode::Menu(menu) = self.app.mode {
            egui::Window::new(menu.title())
                .id(egui::Id::new("lecfig-picker"))
                .anchor(egui::Align2::LEFT_BOTTOM, Vec2::new(12.0, -40.0))
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    egui::Grid::new("picker").num_columns(2).spacing([14.0, 3.0]).show(ui, |ui| {
                        for e in menu.entries() {
                            ui.label(egui::RichText::new(e.key.to_string()).monospace().strong().color(ACCENT));
                            ui.label(e.label.as_ref());
                            ui.end_row();
                        }
                    });
                });
        }

        // INSERT: Typst source, shown live; Shift+Enter adds a line, Enter and Esc keep it.
        let mut finish = false;
        if let Mode::Insert(ins) = &mut self.app.mode {
            egui::Window::new(insert_title(ins.target))
                .id(egui::Id::new("lecfig-insert"))
                .anchor(egui::Align2::CENTER_TOP, Vec2::new(0.0, 16.0))
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    let out = egui::TextEdit::multiline(&mut ins.text)
                        .desired_width(360.0)
                        .desired_rows(1)
                        .font(egui::TextStyle::Monospace)
                        .return_key(egui::KeyboardShortcut::new(egui::Modifiers::SHIFT, Key::Enter))
                        .show(ui);
                    if ins.focus {
                        // First frame: focus and select everything, so typing replaces a
                        // default label. Keys of this frame (e.g. the Enter that placed the
                        // part) are not meant for this field.
                        out.response.request_focus();
                        let mut state = out.state;
                        let all = egui::text_selection::CCursorRange::two(
                            egui::text::CCursor::new(0),
                            egui::text::CCursor::new(ins.text.chars().count()),
                        );
                        state.cursor.set_char_range(Some(all));
                        state.store(ui.ctx(), out.response.id);
                        ins.focus = false;
                    } else if ui.input(|i| (i.key_pressed(Key::Enter) && !i.modifiers.shift) || i.key_pressed(Key::Escape)) {
                        finish = true;
                    }
                });
        }
        self.app.preview_insert();
        if finish {
            self.app.finish_insert();
        }
    }
}

fn insert_title(target: InsertTarget) -> &'static str {
    match target {
        InsertTarget::Expr => "expression (Enter or Esc regenerates)",
        InsertTarget::Text(TextRef { field: Field::Voltage, .. }) => "voltage (Typst: text, $math$)",
        InsertTarget::Text(TextRef { field: Field::Current, .. } | TextRef { item: ItemRef::Wire(_), .. }) => "current (Typst: text, $math$)",
        InsertTarget::Text(_) => "label (Typst: text, $math$)",
    }
}

/// The editor's key for a key press that is not text; arrow keys move like `h j k l`.
fn to_key(key: Key, mods: egui::Modifiers) -> Option<K> {
    if mods.command {
        return match key {
            Key::Z if mods.shift => Some(K::Redo),
            Key::Z => Some(K::Undo),
            Key::Y => Some(K::Redo),
            _ => None,
        };
    }
    let arrow = |c: char| Some(K::Char(if mods.shift { c.to_ascii_uppercase() } else { c }));
    match key {
        Key::Escape => Some(K::Esc),
        Key::Enter => Some(K::Enter),
        Key::Tab => Some(K::Tab),
        Key::Delete => Some(K::Delete),
        Key::Backspace => Some(K::Backspace),
        Key::ArrowLeft => arrow('h'),
        Key::ArrowDown => arrow('j'),
        Key::ArrowUp => arrow('k'),
        Key::ArrowRight => arrow('l'),
        _ => None,
    }
}

/// The keys that work right now, for the current mode and selection.
fn keys_panel(ui: &mut egui::Ui, panel: &Panel) {
    ui.add_space(8.0);
    ui.label(egui::RichText::new(&panel.title).strong().size(15.0).color(ACCENT));
    if let Some(n) = &panel.note {
        ui.add(egui::Label::new(egui::RichText::new(n).weak().size(12.0)).wrap());
    }
    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.add_space(6.0);
        // One grid for all groups, so the descriptions line up.
        egui::Grid::new("keys").num_columns(2).spacing([8.0, 4.0]).min_col_width(0.0).show(ui, |ui| {
            for (name, rows) in &panel.groups {
                if !name.is_empty() {
                    ui.label(egui::RichText::new(name.to_uppercase()).size(10.5).strong().weak());
                    ui.end_row();
                }
                for (k, t) in rows {
                    egui::Frame::NONE
                        .fill(ui.visuals().widgets.inactive.bg_fill)
                        .corner_radius(3.0)
                        .inner_margin(egui::Margin::symmetric(5, 1))
                        .show(ui, |ui| ui.label(egui::RichText::new(k).monospace().strong()));
                    ui.add(egui::Label::new(t.as_str()).wrap());
                    ui.end_row();
                }
            }
        });
        ui.add_space(8.0);
    });
}

fn fmt(x: f64) -> String {
    let r = (x * 100.0).round() / 100.0;
    if r.fract() == 0.0 { format!("{}", r as i64) } else { format!("{r}") }
}

impl eframe::App for Editor {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.app.close();
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.receive(&ctx);
        self.handle_events(&ctx);
        self.handle_request(&ctx);

        egui::Panel::bottom("status").show(ui, |ui| self.status_bar(ui));
        if self.app.show_keys {
            let panel = commands::panel(&self.app);
            egui::Panel::right("keys").resizable(false).exact_size(310.0).show(ui, |ui| keys_panel(ui, &panel));
        }
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(Color32::from_gray(236))).show(ui, |ui| {
            let (canvas, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
            self.canvas(ui, canvas, &response);
        });
        self.popups(&ctx);

        self.app.save_if_changed();
        self.request_render(ctx.pixels_per_point());
        self.run_script(&ctx);
    }
}
