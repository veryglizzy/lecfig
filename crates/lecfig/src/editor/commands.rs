//! Keys. Each mode has one table of commands; the same table runs a key and fills the
//! side panel, so the panel always lists exactly the keys that do something right now.
//!
//! A command applies when its `help` returns `Some`: that text is what the panel shows,
//! and only then does the key run. Pickers and the label input take keys differently
//! (see [`App::key`]).

use lecfig_core::model::Figure;

use super::app::{App, InsertTarget, Mode};
use super::doc::{Field, ItemRef, TextRef};
use super::{block, circuit, magnetic};

/// A key as the editor sees it. Arrow keys arrive as `h j k l`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum K {
    Char(char),
    Enter,
    Esc,
    Tab,
    Backspace,
    Delete,
    /// Ctrl+Z.
    Undo,
    /// Ctrl+Shift+Z or Ctrl+Y.
    Redo,
}

pub struct Command {
    pub keys: &'static [K],
    /// The keys as the panel shows them, e.g. "r / R" or "v / click".
    pub shown: &'static str,
    /// Panel group; groups appear in the order of their first command.
    pub group: &'static str,
    /// What the command does right now; `None` if it does not apply.
    pub help: fn(&App) -> Option<String>,
    pub run: fn(&mut App, K),
}

const MOVE_KEYS: &[K] = &[
    K::Char('h'),
    K::Char('j'),
    K::Char('k'),
    K::Char('l'),
    K::Char('H'),
    K::Char('J'),
    K::Char('K'),
    K::Char('L'),
];

fn count(n: usize, one: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") }
}

/// Normal mode, every kind. Kind tables add to these groups.
static NORMAL: &[Command] = &[
    Command {
        keys: &[K::Char(' ')],
        shown: "space",
        group: "add",
        help: |app| Some(app.doc().menu().help().into()),
        run: |app, _| app.open_menu(app.doc().menu()),
    },
    Command {
        keys: &[K::Char('.')],
        shown: ".",
        group: "add",
        help: |app| app.again_name().map(|n| format!("again: {n}")),
        run: |app, _| app.again(),
    },
    Command {
        keys: MOVE_KEYS,
        shown: "h j k l",
        group: "select & navigate",
        help: |_| Some("move the cursor (H J K L: five)".into()),
        run: App::arrow,
    },
    Command {
        keys: &[K::Char('v')],
        shown: "v / click",
        group: "select & navigate",
        help: |app| match app.doc().items_at(app.cursor).len() {
            0 => None,
            1 => Some("select what is under the cursor".into()),
            n => Some(format!("select what is under the cursor ({n} items here: v again for the next)")),
        },
        run: |app, _| app.select_here(),
    },
    Command {
        keys: &[K::Char('x')],
        shown: "x / shift-click",
        group: "select & navigate",
        help: |app| (!app.doc().items_at(app.cursor).is_empty()).then(|| "add what is under the cursor to the selection (again: the next)".into()),
        run: |app, _| app.add_here(),
    },
    Command {
        keys: &[K::Tab],
        shown: "Tab",
        group: "select & navigate",
        help: |app| app.doc().tab_help(app.cursor),
        run: |app, _| app.tab(),
    },
    Command {
        keys: &[K::Esc],
        shown: "Esc",
        group: "select & navigate",
        help: |app| (!app.sel.is_empty()).then(|| "deselect".into()),
        run: |app, _| app.sel.clear(),
    },
    Command {
        keys: &[K::Char('c')],
        shown: "c",
        group: "edit",
        help: |app| {
            let item = *app.targets().first()?;
            app.doc().text(TextRef::label(item))?;
            Some(if app.sel.is_empty() { format!("label what the cursor is on ({})", app.doc().describe(item)) } else { "change the label".into() })
        },
        run: |app, _| app.start_label(),
    },
    Command {
        keys: &[K::Char('m')],
        shown: "m / drag",
        group: "edit",
        help: |app| app.doc().move_help(&app.targets()),
        run: |app, _| app.start_move(),
    },
    Command {
        keys: &[K::Char('d'), K::Delete, K::Backspace],
        shown: "d / Del",
        group: "edit",
        help: |app| app.doc().delete_help(&app.targets()),
        run: |app, _| app.delete(),
    },
    Command {
        keys: &[K::Char('r'), K::Char('R')],
        shown: "r / R",
        group: "edit",
        help: |app| app.doc().turn_help(&app.sel),
        run: |app, k| app.turn(k == K::Char('r')),
    },
    Command {
        keys: &[K::Char('F')],
        shown: "F",
        group: "edit",
        help: |app| app.doc().flip_help(&app.targets()),
        run: |app, _| app.flip(),
    },
];

/// Normal mode, after the kind's own commands.
static GENERAL: &[Command] = &[
    Command { keys: &[K::Char('u'), K::Char('U')], shown: "u / U", group: "general", help: |_| Some("undo / redo".into()), run: |app, k| {
        if k == K::Char('u') { app.undo() } else { app.redo() }
    } },
    Command {
        keys: &[K::Char('e')],
        shown: "e",
        group: "general",
        help: |app| app.fig.source().map(|_| "edit the generator expression".into()),
        run: |app, _| app.start_insert(InsertTarget::Expr),
    },
    Command {
        keys: &[K::Char('z')],
        shown: "z",
        group: "general",
        help: |_| Some("reset the view (wheel zooms, right-drag pans)".into()),
        run: |app, _| app.request = Some(super::app::Request::ResetView),
    },
    Command {
        keys: &[K::Char('q')],
        shown: "q",
        group: "general",
        help: |_| Some("quit (all saved; an empty figure is deleted)".into()),
        run: |app, _| app.request = Some(super::app::Request::Quit),
    },
    Command {
        keys: &[K::Char('?')],
        shown: "?",
        group: "general",
        help: |app| Some(if app.show_keys { "hide this panel" } else { "show the keys" }.into()),
        run: |app, _| app.show_keys = !app.show_keys,
    },
];

/// While a part hangs on the cursor.
static PLACE: &[Command] = &[
    Command {
        keys: MOVE_KEYS,
        shown: "h j k l",
        group: "move",
        help: |_| Some("move it (H J K L: five; or with the mouse)".into()),
        run: App::arrow,
    },
    Command {
        keys: &[K::Char('r'), K::Char('R')],
        shown: "r / R",
        group: "finish",
        help: |app| match &app.mode {
            Mode::Place { kind, .. } => app.doc().place_turn_help(kind),
            _ => None,
        },
        run: |app, k| app.turn_placing(k == K::Char('r')),
    },
    Command { keys: &[K::Enter], shown: "Enter / click", group: "finish", help: |_| Some("put it down".into()), run: |app, _| app.commit_place() },
    Command { keys: &[K::Esc], shown: "Esc", group: "finish", help: |_| Some("drop it".into()), run: |app, _| app.cancel_place() },
];

/// While moving the selection.
static MOVE: &[Command] = &[
    Command { keys: MOVE_KEYS, shown: "h j k l", group: "", help: |_| Some("move by one step (H J K L: five)".into()), run: App::arrow },
    Command { keys: &[K::Enter], shown: "Enter", group: "", help: |_| Some("drop here".into()), run: |app, _| app.finish_move() },
    Command { keys: &[K::Esc], shown: "Esc", group: "", help: |_| Some("cancel".into()), run: |app, _| app.cancel_move() },
];

/// Cursor keys while drawing (wires, lines, voltage arrows); the kind adds the rest.
static DRAW: &[Command] = &[Command {
    keys: MOVE_KEYS,
    shown: "h j k l",
    group: "route",
    help: |_| Some("move the cursor (H J K L: five)".into()),
    run: App::arrow,
}];

/// The commands of the current mode, in panel order.
pub fn table(app: &App) -> Vec<&'static Command> {
    let kind = |c: &'static [Command], b: &'static [Command], m: &'static [Command]| match &app.fig {
        Figure::Circuit(_) => c,
        Figure::Block(_) => b,
        Figure::Magnetic(_) => m,
    };
    let tables: Vec<&'static [Command]> = match &app.mode {
        Mode::Normal => vec![NORMAL, kind(circuit::NORMAL, block::NORMAL, magnetic::NORMAL), GENERAL],
        Mode::Place { .. } => vec![PLACE],
        Mode::Move { .. } => vec![MOVE],
        Mode::Wire { .. } => vec![DRAW, circuit::WIRE],
        Mode::Voltage { .. } => vec![DRAW, circuit::VOLTAGE],
        Mode::Line { .. } => vec![DRAW, block::LINE],
        Mode::Menu(_) | Mode::Insert(_) => vec![],
    };
    tables.into_iter().flatten().collect()
}

/// Runs the command that applies to `k`; false if none does.
pub fn run(app: &mut App, k: K) -> bool {
    let command = table(app).into_iter().find(|c| c.keys.contains(&k) && (c.help)(app).is_some());
    match command {
        Some(c) => {
            (c.run)(app, k);
            true
        }
        None => false,
    }
}

/// The side panel: what the user is doing and what the keys do now.
pub struct Panel {
    pub title: String,
    pub note: Option<String>,
    pub groups: Vec<(&'static str, Vec<(String, String)>)>,
}

impl Panel {
    /// All (keys, help) rows.
    #[cfg(test)]
    pub fn rows(&self) -> impl Iterator<Item = &(String, String)> {
        self.groups.iter().flat_map(|(_, rows)| rows)
    }
}

fn rows(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter().map(|(k, t)| (k.to_string(), t.to_string())).collect()
}

pub fn panel(app: &App) -> Panel {
    let doc = app.doc();
    let (title, note) = match &app.mode {
        Mode::Menu(_) => {
            return Panel {
                title: "Choosing".into(),
                note: Some("the list at the bottom left shows what each key picks".into()),
                groups: vec![("", rows(&[("key", "pick the entry"), ("other key", "close the list")]))],
            };
        }
        Mode::Insert(ins) => return insert_panel(ins.target),
        Mode::Normal => match app.sel.as_slice() {
            [] => (
                "Normal".to_string(),
                Some(match &app.fig {
                    Figure::Circuit(_) => circuit::note(app),
                    Figure::Block(_) => block::NOTE.into(),
                    Figure::Magnetic(_) => magnetic::NOTE.into(),
                }),
            ),
            [one] => (format!("Selected: {}", doc.describe(*one)), doc.details(*one)),
            many => (format!("Selected: {} items", many.len()), None),
        },
        Mode::Place { kind, .. } => (format!("Placing: {}", doc.part_name(kind)), Some("the part hangs on the cursor until you put it down".into())),
        Mode::Move { .. } => ("Moving".into(), doc.move_help(&app.sel)),
        Mode::Wire { points } => ("Drawing a wire".into(), Some(format!("{} so far; the light line shows the next stretch", count(points.len(), "point")))),
        Mode::Voltage { .. } => ("Voltage arrow".into(), Some("from the first point to the cursor".into())),
        Mode::Line { bends, .. } => ("Drawing a line".into(), Some(format!("{} so far", count(bends.len(), "bend")))),
    };
    let mut groups: Vec<(&'static str, Vec<(String, String)>)> = vec![];
    for c in table(app) {
        let Some(help) = (c.help)(app) else { continue };
        let row = (c.shown.to_string(), help);
        match groups.iter_mut().find(|g| g.0 == c.group) {
            Some(g) => g.1.push(row),
            None => groups.push((c.group, vec![row])),
        }
    }
    Panel { title, note, groups }
}

fn insert_panel(target: InsertTarget) -> Panel {
    let r = match target {
        InsertTarget::Expr => {
            return Panel {
                title: "Editing the expression".into(),
                note: Some("the figure is regenerated from it; changes made by hand are lost".into()),
                groups: vec![("", rows(&[("Enter / Esc", "regenerate (u undoes it)")]))],
            };
        }
        InsertTarget::Text(r) => r,
    };
    let mut keys = rows(&[("Enter / Esc", "keep it (u undoes it)"), ("Shift+Enter", "new line")]);
    if arrow_text(r) {
        keys.push(("empty + Enter".into(), "remove the arrow".into()));
    }
    Panel {
        title: "Typing a label".into(),
        note: Some("Typst markup, shown live: text as typed, math between dollars".into()),
        groups: vec![
            ("keys", keys),
            (
                "Typst markup",
                rows(&[
                    ("Regler", "plain text"),
                    ("$R_1$", "math (R_(a b) for longer subscripts)"),
                    ("Führungsgröße $w$", "text with math"),
                    ("$x^2$  $alpha$  $Phi$", "superscript, Greek letters by name"),
                    ("$dot(x)$  $x'$", "derivatives"),
                    ("$underline(I)$", "phasor / complex quantity"),
                    ("$1/(j omega C)$", "fraction"),
                    ("• Soll-Lage", "bullet point"),
                    ("*fett* _kursiv_", "bold / italic"),
                ]),
            ),
        ],
    }
}

/// The text of a voltage or current arrow (empty removes the arrow).
pub fn arrow_text(r: TextRef) -> bool {
    r.field != Field::Label || matches!(r.item, ItemRef::Wire(_))
}
