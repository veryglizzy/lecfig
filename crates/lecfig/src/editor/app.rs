//! Editor state and the actions every figure kind shares: selecting, moving, deleting,
//! labelling, turning, placing, undo. Kind specifics come from [`Doc`]; the window
//! (`ui.rs`) only draws this state and feeds it keys and clicks.

use std::collections::VecDeque;
use std::path::PathBuf;

use lecfig_core::generators;
use lecfig_core::model::{Block, Element, Figure, Pt};

use super::circuit;
use super::commands::{self, K};
use super::doc::{self, Doc, ItemRef, PlaceCtx, TextRef, same};
use super::menu::{Action, Menu};

/// How many steps `u` goes back.
const UNDO_DEPTH: usize = 500;

/// What an INSERT edit writes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InsertTarget {
    Text(TextRef),
    /// The generator expression; keeping it regenerates the figure.
    Expr,
}

/// Typing a text: shown live, kept with Enter or Esc as one undo step.
pub struct Insert {
    pub target: InsertTarget,
    pub text: String,
    /// The figure before typing.
    pub original: Figure,
    /// The text field still has to take the keyboard focus (first frame).
    pub focus: bool,
}

pub enum Mode {
    Normal,
    /// A picker is open; the next key picks an entry.
    Menu(Menu),
    Insert(Insert),
    /// A new part hangs on the cursor until Enter or a click puts it down.
    Place {
        kind: &'static str,
        original: Figure,
        rot: i32,
    },
    /// The selection follows the cursor keys.
    Move {
        original: Figure,
        delta: Pt,
    },
    /// Circuits: a wire with its points so far.
    Wire {
        points: Vec<Pt>,
    },
    /// Circuits: the second point of a voltage arrow.
    Voltage {
        from: Pt,
    },
    /// Block diagrams: a line from node `from` with its bends so far.
    Line {
        from: String,
        bends: Vec<Pt>,
    },
}

/// Something only the window can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    ResetView,
    Quit,
}

pub struct App {
    path: PathBuf,
    pub fig: Figure,
    pub(super) undo: VecDeque<Figure>,
    redo: Vec<Figure>,
    pub mode: Mode,
    /// In figure coordinates (see [`super::doc`]).
    pub cursor: Pt,
    pub sel: Vec<ItemRef>,
    /// Direction of the next two-terminal part.
    pub dir: Pt,
    /// What `.` repeats: the last part placed.
    pub again: Option<Action>,
    /// Block diagrams: the node placed last; the next one right of it connects to it.
    pub chain: Option<String>,
    pub clipboard: Vec<Element>,
    /// Wires: the corner goes vertical first.
    pub vertical_first: bool,
    /// Half grid steps.
    pub fine: bool,
    pub message: String,
    pub save_error: Option<String>,
    /// The JSON last written to the file.
    saved: String,
    /// The side panel with the keys (`?`).
    pub show_keys: bool,
    pub request: Option<Request>,
}

impl App {
    pub fn new(path: PathBuf, fig: Figure) -> App {
        let saved = fig.to_json();
        App {
            path,
            fig,
            undo: VecDeque::new(),
            redo: vec![],
            mode: Mode::Normal,
            cursor: Pt(0.0, 0.0),
            sel: vec![],
            dir: Pt(1.0, 0.0),
            again: None,
            chain: None,
            clipboard: vec![],
            vertical_first: false,
            fine: false,
            message: String::new(),
            save_error: None,
            saved,
            show_keys: true,
            request: None,
        }
    }

    pub fn doc(&self) -> &dyn Doc {
        doc::doc(&self.fig)
    }

    pub fn doc_mut(&mut self) -> &mut dyn Doc {
        doc::doc_mut(&mut self.fig)
    }

    pub fn move_step(&self) -> f64 {
        self.doc().move_step(self.fine)
    }

    /// What the next command acts on: the selection, else what is under the cursor.
    pub fn targets(&self) -> Vec<ItemRef> {
        if !self.sel.is_empty() {
            return self.sel.clone();
        }
        self.doc().items_at(self.cursor).into_iter().take(1).collect()
    }

    // ------------------------------------------------------------ undo

    /// Saves the current state for undo. Call before a change.
    pub fn checkpoint(&mut self) {
        let now = self.fig.clone();
        self.push_undo(now);
    }

    /// Makes the change from `original` to the current figure one undo step.
    pub fn keep(&mut self, original: Figure) {
        if original != self.fig {
            self.push_undo(original);
        }
    }

    fn push_undo(&mut self, fig: Figure) {
        self.undo.push_back(fig);
        if self.undo.len() > UNDO_DEPTH {
            self.undo.pop_front();
        }
        self.redo.clear();
    }

    pub fn undo(&mut self) {
        if let Some(prev) = self.undo.pop_back() {
            self.redo.push(std::mem::replace(&mut self.fig, prev));
            self.sel.clear();
            self.message = "undone".into();
        }
    }

    pub fn redo(&mut self) {
        if let Some(next) = self.redo.pop() {
            self.undo.push_back(std::mem::replace(&mut self.fig, next));
            self.sel.clear();
            self.message = "redone".into();
        }
    }

    // ------------------------------------------------------------ keys

    pub fn key(&mut self, k: K) {
        // The label input has its own undo (Ctrl+Z inside the text).
        if matches!(k, K::Undo | K::Redo) && !matches!(self.mode, Mode::Insert(_)) {
            self.leave_mode();
            if k == K::Undo {
                self.undo()
            } else {
                self.redo()
            }
            return;
        }
        match &self.mode {
            Mode::Insert(_) => {
                if matches!(k, K::Enter | K::Esc) {
                    self.finish_insert();
                }
            }
            Mode::Menu(menu) => {
                // Any key closes the picker; an entry's key also picks it.
                let entries = menu.entries();
                self.mode = Mode::Normal;
                if let K::Char(c) = k
                    && let Some(e) = entries.into_iter().find(|e| e.key == c)
                {
                    self.pick(e.action);
                }
            }
            _ => {
                commands::run(self, k);
            }
        }
    }

    /// Back to normal mode without keeping what was in progress.
    fn leave_mode(&mut self) {
        match self.mode {
            Mode::Place { .. } => self.cancel_place(),
            Mode::Move { .. } => self.cancel_move(),
            Mode::Insert(_) => self.finish_insert(),
            _ => self.mode = Mode::Normal,
        }
    }

    /// Cursor keys `h j k l` (`H J K L`: five steps), in every mode that has a cursor.
    pub fn arrow(&mut self, k: K) {
        let K::Char(c) = k else { return };
        let big = c.is_ascii_uppercase();
        let down = if self.doc().y_down() { 1.0 } else { -1.0 };
        let d = match c.to_ascii_lowercase() {
            'h' => Pt(-1.0, 0.0),
            'l' => Pt(1.0, 0.0),
            'j' => Pt(0.0, down),
            'k' => Pt(0.0, -down),
            _ => return,
        };
        let (cursor, fine) = (self.cursor, self.fine);
        match self.mode {
            Mode::Normal => {
                self.cursor = self.doc().nav_step(cursor, d, big, fine);
                self.chain = None;
            }
            Mode::Place { .. } => {
                self.cursor = self.doc().step(cursor, d, big, fine);
                self.update_place();
            }
            Mode::Move { .. } => {
                // Whole steps, wherever the cursor sits.
                let step = d.scale(self.move_step() * if big { 5.0 } else { 1.0 });
                self.cursor = cursor + step;
                self.preview_move(step);
            }
            Mode::Wire { .. } | Mode::Voltage { .. } | Mode::Line { .. } => {
                self.cursor = self.doc().step(cursor, d, big, fine);
                self.chain = None;
            }
            Mode::Menu(_) | Mode::Insert(_) => {}
        }
    }

    // ------------------------------------------------------------ selection

    /// `v`: selects what is under the cursor; again, the next item lying there.
    pub fn select_here(&mut self) {
        let all = self.doc().items_at(self.cursor);
        let next = match self.sel.as_slice() {
            [cur] => all.iter().position(|x| x == cur).map(|k| all[(k + 1) % all.len()]),
            _ => None,
        };
        let Some(item) = next.or(all.first().copied()) else { return };
        self.sel = vec![item];
        self.message = match all.len() {
            1 => self.doc().describe(item),
            n => {
                let k = all.iter().position(|x| *x == item).unwrap_or(0);
                format!("{} of {n} items here · v again selects the next", k + 1)
            }
        };
    }

    /// `x`: adds the next item here that is not selected yet; when all of them are, takes
    /// them out again one by one.
    pub fn add_here(&mut self) {
        let all = self.doc().items_at(self.cursor);
        match all.iter().find(|it| !self.sel.contains(it)) {
            Some(it) => self.sel.push(*it),
            None => {
                if let Some(k) = self.sel.iter().rposition(|s| all.contains(s)) {
                    self.sel.remove(k);
                }
            }
        }
    }

    /// A click: selects the best item at `p` (with shift: adds or removes it).
    pub fn click(&mut self, p: Pt, shift: bool) {
        let hit = self.doc().items_at(p).first().copied();
        self.cursor = self.doc().click_point(p, self.fine);
        self.chain = None;
        match (hit, shift) {
            (Some(it), true) => match self.sel.iter().position(|s| *s == it) {
                Some(k) => {
                    self.sel.remove(k);
                }
                None => self.sel.push(it),
            },
            (Some(it), false) => {
                self.sel = vec![it];
                self.message = self.doc().describe(it);
            }
            (None, _) => self.sel.clear(),
        }
    }

    /// `Tab`: the next item in the kind's order.
    pub fn tab(&mut self) {
        let order = self.doc().tab_order(self.cursor);
        if order.is_empty() {
            return;
        }
        let next = self.sel.first().and_then(|c| order.iter().position(|x| x == c)).map(|k| (k + 1) % order.len()).unwrap_or(0);
        let item = order[next];
        self.sel = vec![item];
        if let Some(p) = self.doc().focus(item) {
            self.cursor = p;
        }
        self.message = self.doc().describe(item);
    }

    // ------------------------------------------------------------ editing

    /// `c`: types the label of what the command acts on.
    pub fn start_label(&mut self) {
        let Some(&item) = self.targets().first() else { return };
        let r = TextRef::label(item);
        if self.doc().text(r).is_some() {
            self.start_insert(InsertTarget::Text(r));
        }
    }

    pub fn start_move(&mut self) {
        let items = self.targets();
        if self.doc().move_help(&items).is_none() {
            return;
        }
        self.sel = items;
        self.mode = Mode::Move { original: self.fig.clone(), delta: Pt(0.0, 0.0) };
        self.message = "moving · h j k l · Enter drops · Esc cancels".into();
    }

    /// Moving: shows the selection moved by the total so far plus `step`.
    fn preview_move(&mut self, step: Pt) {
        let Mode::Move { original, delta } = &mut self.mode else { return };
        *delta += step;
        let mut fig = original.clone();
        let total = *delta;
        doc::doc_mut(&mut fig).move_by(&self.sel, total);
        self.fig = fig;
    }

    pub fn finish_move(&mut self) {
        if let Mode::Move { original, .. } = std::mem::replace(&mut self.mode, Mode::Normal) {
            self.keep(original);
            self.message = "moved".into();
        }
    }

    pub fn cancel_move(&mut self) {
        if let Mode::Move { original, delta } = std::mem::replace(&mut self.mode, Mode::Normal) {
            self.fig = original;
            self.cursor -= delta;
        }
    }

    /// Dragging with the mouse: the selection moved by `d` from `original`.
    pub fn drag_to(&mut self, original: &Figure, d: Pt) {
        let mut fig = original.clone();
        doc::doc_mut(&mut fig).move_by(&self.sel, d);
        self.fig = fig;
    }

    pub fn delete(&mut self) {
        let items = self.targets();
        if self.doc().delete_help(&items).is_none() {
            return;
        }
        self.checkpoint();
        self.doc_mut().delete(&items);
        self.sel.clear();
        self.message = format!("deleted {}", items.len());
    }

    /// `r` / `R`: turns the selection by 90° (ccw / cw).
    pub fn turn(&mut self, ccw: bool) {
        let items = self.sel.clone();
        if self.doc().turn_help(&items).is_none() {
            return;
        }
        let pivot = self.cursor;
        self.checkpoint();
        if let Some(t) = self.doc_mut().turn(&items, pivot, ccw) {
            // Keep chaining from the end of the part the cursor sat on.
            if same(t.old_end, self.cursor) {
                self.cursor = t.new_end;
            }
            self.dir = t.dir;
        }
    }

    pub fn flip(&mut self) {
        let items = self.targets();
        if self.doc().flip_help(&items).is_none() {
            return;
        }
        self.checkpoint();
        self.doc_mut().flip(&items);
    }

    // ------------------------------------------------------------ adding

    pub fn open_menu(&mut self, menu: Menu) {
        self.mode = Mode::Menu(menu);
    }

    pub fn pick(&mut self, action: Action) {
        match action.clone() {
            Action::Place(kind) => {
                self.again = Some(action);
                self.start_place(kind);
            }
            Action::Put(kind) => {
                self.again = Some(action);
                self.put(kind);
            }
            Action::Menu(m) => self.mode = Mode::Menu(m),
            Action::Preset(name) => self.apply_preset(&name),
            Action::ToBlock => self.make_block_diagram(),
            Action::Note(note) => {
                if matches!(self.fig, Figure::Circuit(_)) {
                    circuit::annotate(self, note);
                }
            }
        }
    }

    /// The part `.` places again.
    pub fn again_name(&self) -> Option<String> {
        match &self.again {
            Some(Action::Place(kind) | Action::Put(kind)) => Some(self.doc().part_name(kind)),
            _ => None,
        }
    }

    pub fn again(&mut self) {
        if let Some(a) = self.again.clone() {
            self.pick(a);
        }
    }

    /// Picks up a new part: it follows the cursor until it is put down.
    pub fn start_place(&mut self, kind: &'static str) {
        self.cursor = self.doc().place_at(self.cursor);
        self.mode = Mode::Place { kind, original: self.fig.clone(), rot: 0 };
        self.sel.clear();
        self.update_place();
        self.message = "move it with h j k l or the mouse · Enter or click puts it down · Esc drops it".into();
    }

    /// Shows the part where it would go (nothing, where it cannot go).
    pub fn update_place(&mut self) {
        let Mode::Place { kind, original, rot } = &self.mode else { return };
        let mut fig = original.clone();
        let how = PlaceCtx { dir: self.dir, rot: *rot, chain: self.chain.clone() };
        let _ = doc::doc_mut(&mut fig).place(kind, self.cursor, &how);
        self.fig = fig;
    }

    pub fn turn_placing(&mut self, ccw: bool) {
        let deg = if ccw { 90 } else { 270 };
        if let Mode::Place { rot, .. } = &mut self.mode {
            *rot += deg;
            self.dir = self.dir.rot90(deg);
            self.update_place();
        }
    }

    pub fn commit_place(&mut self) {
        let Mode::Place { kind, original, rot } = std::mem::replace(&mut self.mode, Mode::Normal) else { return };
        self.fig = original;
        self.put_down(kind, rot);
    }

    pub fn cancel_place(&mut self) {
        if let Mode::Place { original, .. } = std::mem::replace(&mut self.mode, Mode::Normal) {
            self.fig = original;
            self.message = "dropped".into();
        }
    }

    /// Puts a part down at the cursor at once.
    pub fn put(&mut self, kind: &'static str) {
        self.cursor = self.doc().place_at(self.cursor);
        self.put_down(kind, 0);
    }

    fn put_down(&mut self, kind: &str, rot: i32) {
        let original = self.fig.clone();
        let (at, how) = (self.cursor, PlaceCtx { dir: self.dir, rot, chain: self.chain.clone() });
        match self.doc_mut().place(kind, at, &how) {
            Err(e) => self.message = e,
            Ok(placed) => {
                self.keep(original);
                self.sel = vec![placed.item];
                self.cursor = placed.cursor;
                self.chain = placed.chain;
                self.message = placed.message;
                if let Some(r) = placed.ask {
                    self.start_insert(InsertTarget::Text(r));
                }
            }
        }
    }

    pub fn apply_preset(&mut self, name: &str) {
        match crate::user_presets::build(name) {
            Ok(fig) => {
                self.checkpoint();
                self.fig = fig;
                self.sel.clear();
                self.chain = None;
                self.request = Some(Request::ResetView);
                self.message = format!("preset {name}");
            }
            Err(e) => self.message = e,
        }
    }

    pub fn make_block_diagram(&mut self) {
        if !matches!(self.fig, Figure::Circuit(_)) {
            return;
        }
        if !self.doc().is_empty() {
            self.message = "only an empty figure can become a block diagram".into();
            return;
        }
        self.checkpoint();
        self.fig = Figure::Block(Block::default());
        self.cursor = Pt(0.0, 0.0);
        self.sel.clear();
        self.message = "block diagram: space opens the block picker".into();
    }

    // ------------------------------------------------------------ typing

    pub fn start_insert(&mut self, target: InsertTarget) {
        let text = match target {
            InsertTarget::Text(r) => self.doc().text(r).unwrap_or_default(),
            InsertTarget::Expr => match self.fig.source() {
                Some(s) => s.expr.clone(),
                None => return,
            },
        };
        self.mode = Mode::Insert(Insert { target, text, original: self.fig.clone(), focus: true });
    }

    /// Shows the text typed so far in the figure.
    pub fn preview_insert(&mut self) {
        let Mode::Insert(ins) = &self.mode else { return };
        if let InsertTarget::Text(r) = ins.target {
            let mut fig = ins.original.clone();
            doc::doc_mut(&mut fig).set_text(r, &ins.text);
            self.fig = fig;
        }
    }

    /// Keeps what was typed (Enter or Esc): one undo step, or a regeneration.
    pub fn finish_insert(&mut self) {
        let Mode::Insert(ins) = std::mem::replace(&mut self.mode, Mode::Normal) else { return };
        match ins.target {
            InsertTarget::Expr => match self.regenerated(&ins.text) {
                Ok(fig) => {
                    self.fig = fig;
                    self.sel.clear();
                    self.keep(ins.original);
                    self.message = "regenerated".into();
                }
                Err(e) => {
                    self.fig = ins.original;
                    self.message = e;
                }
            },
            InsertTarget::Text(r) => {
                let mut fig = ins.original.clone();
                let d = doc::doc_mut(&mut fig);
                d.set_text(r, &ins.text);
                if let Some(m) = d.after_text(r) {
                    self.message = m;
                }
                self.fig = fig;
                self.keep(ins.original);
            }
        }
    }

    /// The figure generated from its source with a new expression.
    fn regenerated(&self, expr: &str) -> Result<Figure, String> {
        let src = self.fig.source().cloned().ok_or("this figure was not generated")?;
        let mut options = src.options.clone();
        options.remove("steps");
        generators::generate(&src.generator, expr, &options).map_err(|e| e.0)
    }

    // ------------------------------------------------------------ file

    /// Writes the figure when it changed (or the file vanished). A part hanging on the
    /// cursor is not part of the figure yet.
    pub fn save_if_changed(&mut self) {
        if matches!(self.mode, Mode::Place { .. }) {
            return;
        }
        let json = self.fig.to_json();
        if json != self.saved || !self.path.exists() {
            match crate::course::write_figure(&self.path, &self.fig) {
                Ok(()) => {
                    self.saved = json;
                    self.save_error = None;
                }
                Err(e) => self.save_error = Some(format!("save failed: {e}")),
            }
        }
    }

    /// The window closes: keeps typed text, drops a part on the cursor, and deletes the
    /// file of a figure with nothing in it, so no empty figures pile up.
    pub fn close(&mut self) {
        if matches!(self.mode, Mode::Insert(_)) {
            self.finish_insert();
        }
        self.cancel_place();
        if self.doc().is_empty() {
            let _ = std::fs::remove_file(&self.path);
        } else {
            self.save_if_changed();
        }
    }

    /// For the status bar.
    pub fn mode_name(&self) -> &'static str {
        match self.mode {
            Mode::Normal => "NORMAL",
            Mode::Menu(_) => "PICK",
            Mode::Insert(_) => "INSERT",
            Mode::Place { .. } => "PLACE",
            Mode::Move { .. } => "MOVE",
            Mode::Wire { .. } => "WIRE",
            Mode::Voltage { .. } => "VOLTAGE",
            Mode::Line { .. } => "LINE",
        }
    }
}
