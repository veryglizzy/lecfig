//! The editor driven by keys, as the window feeds them, for every figure kind; and the
//! promise of the command tables: in every state, each key does at most one thing, and
//! everything the panel lists runs.

use lecfig_core::generators;
use lecfig_core::model::*;
use lecfig_core::presets;
use serde_json::Map;

use super::app::{App, InsertTarget, Mode};
use super::circuit::wire_points;
use super::commands::{self, K};
use super::doc::{Field, ItemRef, TextRef};

/// Feeds keys: characters as typed, `<Enter>`, `<Esc>`, `<Tab>`, `<Del>`, `<BS>`.
fn keys(app: &mut App, seq: &str) {
    let mut chars = seq.chars();
    while let Some(c) = chars.next() {
        if c != '<' {
            app.key(K::Char(c));
            continue;
        }
        let name: String = chars.by_ref().take_while(|c| *c != '>').collect();
        app.key(match name.as_str() {
            "Enter" => K::Enter,
            "Esc" => K::Esc,
            "Tab" => K::Tab,
            "Del" => K::Delete,
            "BS" => K::Backspace,
            other => panic!("unknown key <{other}>"),
        });
    }
}

/// Replaces the text being typed, as typing in the label input would.
fn type_text(app: &mut App, text: &str) {
    let Mode::Insert(ins) = &mut app.mode else { panic!("not typing") };
    ins.text = text.into();
    app.preview_insert();
}

fn app(fig: Figure) -> App {
    // Tests never save; the path only has to look like a figure file.
    App::new(std::env::temp_dir().join("lecfig-editor-test.json"), fig)
}

fn circuit(a: &App) -> &Circuit {
    let Figure::Circuit(c) = &a.fig else { panic!("not a circuit") };
    c
}

fn block(a: &App) -> &Block {
    let Figure::Block(b) = &a.fig else { panic!("not a block diagram") };
    b
}

fn magnetic(a: &App) -> &Magnetic {
    let Figure::Magnetic(m) = &a.fig else { panic!("not a magnetic figure") };
    m
}

// ---------------------------------------------------------------- circuits

/// Source up, resistor right, capacitor down, a wire back.
fn rc_loop() -> App {
    let mut a = app(Figure::Circuit(Circuit::default()));
    keys(&mut a, " ur<Enter> rR<Enter> cR<Enter>");
    keys(&mut a, "<Esc>whh<Enter>");
    a
}

#[test]
fn draw_an_rc_loop_by_keyboard() {
    let mut a = rc_loop();
    keys(&mut a, " g<Enter>");
    let c = circuit(&a);
    let get = |k: &str| c.elements.iter().find(|e| e.kind == k).unwrap();
    assert_eq!((get("vsource").from, get("vsource").to), (Some(Pt(0.0, 0.0)), Some(Pt(0.0, 2.0))));
    assert_eq!((get("resistor").from, get("resistor").to), (Some(Pt(0.0, 2.0)), Some(Pt(2.0, 2.0))));
    assert_eq!((get("capacitor").from, get("capacitor").to), (Some(Pt(2.0, 2.0)), Some(Pt(2.0, 0.0))));
    assert_eq!(get("resistor").label, "$R_1$", "labels are markup with math");
    assert_eq!(get("vsource").u, Some(Deco::Text("$U_1$".into())));
    assert_eq!(get("ground").at, Some(Pt(0.0, 0.0)));
    assert_eq!(c.wires.len(), 1);
    assert_eq!(wire_points(c, &c.wires[0]), vec![Pt(2.0, 0.0), Pt(0.0, 0.0)]);
}

#[test]
fn move_undo_redo() {
    let mut a = app(Figure::Circuit(Circuit::default()));
    keys(&mut a, " r<Enter>");
    keys(&mut a, "mkk<Enter>");
    assert_eq!(circuit(&a).elements[0].from, Some(Pt(0.0, 2.0)));
    keys(&mut a, "u");
    assert_eq!(circuit(&a).elements[0].from, Some(Pt(0.0, 0.0)));
    keys(&mut a, "uU");
    assert_eq!(circuit(&a).elements.len(), 1);
    // Esc while moving puts everything back, cursor included.
    keys(&mut a, "<Tab>mll<Esc>");
    assert_eq!(circuit(&a).elements[0].from, Some(Pt(0.0, 0.0)));
    assert_eq!(a.cursor, Pt(0.0, 0.0));
}

#[test]
fn part_follows_the_cursor_until_put_down() {
    let mut a = app(Figure::Circuit(Circuit::default()));
    keys(&mut a, " r");
    assert!(matches!(a.mode, Mode::Place { .. }));
    keys(&mut a, "llk");
    assert_eq!(circuit(&a).elements[0].from, Some(Pt(2.0, 1.0)), "preview follows the cursor");
    assert!(a.undo.is_empty(), "nothing committed while placing");
    keys(&mut a, "<Esc>");
    assert!(circuit(&a).elements.is_empty(), "Esc drops the part");
    keys(&mut a, " eor<Enter>");
    assert_eq!(circuit(&a).elements[0].rot, 90, "r turns a point part while placing");
    assert_eq!(a.undo.len(), 1);
    keys(&mut a, ".<Enter>");
    assert_eq!(circuit(&a).elements.len(), 2, ". picks the same part again");
}

#[test]
fn turning_keeps_the_chain_going() {
    let mut a = app(Figure::Circuit(Circuit::default()));
    keys(&mut a, " r<Enter>r");
    assert_eq!(circuit(&a).elements[0].to, Some(Pt(0.0, 2.0)));
    assert_eq!((a.cursor, a.dir), (Pt(0.0, 2.0), Pt(0.0, 1.0)), "the cursor follows the turned end");
    keys(&mut a, " r<Enter>");
    assert_eq!(circuit(&a).elements[1].to, Some(Pt(0.0, 4.0)));
}

#[test]
fn panel_follows_mode_and_selection() {
    let mut a = app(Figure::Circuit(Circuit::default()));
    assert_eq!(commands::panel(&a).title, "Normal");
    keys(&mut a, " r");
    assert_eq!(commands::panel(&a).title, "Placing: resistor");
    keys(&mut a, "<Enter>");
    let p = commands::panel(&a);
    assert_eq!(p.title, "Selected: resistor $R_1$");
    assert!(p.rows().any(|(k, _)| k == "+ / -"));
    keys(&mut a, "<Esc>w");
    assert_eq!(commands::panel(&a).title, "Drawing a wire");
    keys(&mut a, "<Esc> b<Enter>");
    assert_eq!(commands::panel(&a).title, "Typing a label");
}

#[test]
fn v_cycles_through_overlapping_items() {
    // A dot at the end of a 1-unit wire that meets a longer wire: the short wire has
    // no grid point of its own.
    let fig = Figure::from_json(
        r#"{"kind": "circuit", "version": 3,
            "elements": [{"id": "n3", "type": "node", "at": [-1, -2]}],
            "wires": [{"points": [[3, -2], [0, -2]]}, {"points": [[0, -2], [-1, -2]]}]}"#,
    )
    .unwrap();
    let mut a = app(fig);
    a.cursor = Pt(0.0, -2.0);
    keys(&mut a, "v");
    assert_eq!(a.sel.len(), 1);
    let first = a.sel[0];
    keys(&mut a, "v");
    assert_ne!(a.sel[0], first);
    assert!(a.sel == vec![ItemRef::Wire(0)] || a.sel == vec![ItemRef::Wire(1)]);
    // x adds the items lying here one after another, then takes them out again.
    a.sel.clear();
    keys(&mut a, "xx");
    assert_eq!(a.sel.len(), 2, "both wires at this point are selected");
    keys(&mut a, "x");
    assert_eq!(a.sel.len(), 1);
    // On the dot: F turns it into an open circle and back.
    a.sel.clear();
    a.cursor = Pt(-1.0, -2.0);
    keys(&mut a, "vF");
    assert_eq!(circuit(&a).elements[0].extra.get("open"), Some(&serde_json::Value::Bool(true)));
    keys(&mut a, "F");
    assert!(circuit(&a).elements[0].extra.get("open").is_none());
}

#[test]
fn arrows_get_formula_defaults_and_empty_removes_them() {
    let mut a = app(Figure::Circuit(Circuit::default()));
    keys(&mut a, " r<Enter>au");
    let Mode::Insert(ins) = &a.mode else { panic!("a u asks for the voltage") };
    assert_eq!(ins.target, InsertTarget::Text(TextRef { item: ItemRef::Part(0), field: Field::Voltage }));
    assert_eq!(ins.text, "$U_1$");
    keys(&mut a, "<Enter>");
    assert_eq!(circuit(&a).elements[0].u, Some(Deco::Text("$U_1$".into())));
    keys(&mut a, "ai");
    type_text(&mut a, "");
    keys(&mut a, "<Enter>");
    assert_eq!(circuit(&a).elements[0].i, None);
    // A text annotation at the cursor.
    keys(&mut a, "<Esc>a.");
    type_text(&mut a, "Last $R_L$");
    keys(&mut a, "<Esc>");
    assert!(matches!(&circuit(&a).annotations[0], Annotation::Text { content, .. } if content == "Last $R_L$"));
}

#[test]
fn voltage_between_two_nodes() {
    // R1 and R2 in series, upwards; the voltage across both, from node to node.
    let mut a = app(Figure::Circuit(Circuit::default()));
    keys(&mut a, " rr<Enter> r<Enter><Esc>");
    assert_eq!(a.cursor, Pt(0.0, 4.0));
    keys(&mut a, "aujjjj<Enter>");
    type_text(&mut a, "$U_(1 2)$");
    keys(&mut a, "<Enter>");
    let c = circuit(&a);
    assert!(c.elements.iter().all(|e| e.u.is_none()), "not a part's own voltage");
    let Annotation::Voltage { from, to, content, invert, .. } = &c.annotations[0] else { panic!("a voltage arrow") };
    assert_eq!((from, to), (&Target::Anchor("r2.out".into()), &Target::Anchor("r1.in".into())));
    assert_eq!((content.as_str(), *invert), ("$U_(1 2)$", false));
    // F turns it around; on the part itself, a u gives the part's own voltage.
    a.sel = vec![ItemRef::Note(0)];
    keys(&mut a, "F<Esc>");
    assert!(matches!(circuit(&a).annotations[0], Annotation::Voltage { invert: true, .. }));
    a.cursor = Pt(0.0, 1.0);
    keys(&mut a, "au<Enter>");
    assert_eq!(circuit(&a).elements[0].u, Some(Deco::Text("$U_1$".into())));
}

#[test]
fn typing_shows_live_and_is_one_undo_step() {
    let mut a = app(Figure::Circuit(Circuit::default()));
    keys(&mut a, " r<Enter>c");
    type_text(&mut a, "$R_\"v\"$");
    assert_eq!(circuit(&a).elements[0].label, "$R_\"v\"$", "shown while typing");
    keys(&mut a, "<Enter>");
    let steps = a.undo.len();
    keys(&mut a, "u");
    assert_eq!(circuit(&a).elements[0].label, "$R_1$");
    assert_eq!(a.undo.len(), steps - 1);
}

#[test]
fn drag_moves_the_selection_in_one_step() {
    let mut a = app(Figure::Circuit(Circuit::default()));
    keys(&mut a, " r<Enter>");
    let original = a.fig.clone();
    a.drag_to(&original, Pt(1.0, 0.0));
    a.drag_to(&original, Pt(3.0, 1.0));
    a.keep(original);
    assert_eq!(circuit(&a).elements[0].from, Some(Pt(3.0, 1.0)));
    keys(&mut a, "u");
    assert_eq!(circuit(&a).elements[0].from, Some(Pt(0.0, 0.0)));
}

#[test]
fn regenerating_from_the_expression() {
    let fig = generators::generate("sp", "R_1 + R_2", &Map::new()).unwrap();
    let mut a = app(fig);
    keys(&mut a, "e");
    type_text(&mut a, "R_1 + R_2 + R_3");
    keys(&mut a, "<Enter>");
    assert_eq!(circuit(&a).elements.iter().filter(|e| e.kind == "resistor").count(), 3);
    keys(&mut a, "e");
    type_text(&mut a, "R_1 +");
    keys(&mut a, "<Enter>");
    assert_eq!(circuit(&a).elements.iter().filter(|e| e.kind == "resistor").count(), 3, "a bad expression changes nothing");
    keys(&mut a, "u");
    assert_eq!(circuit(&a).elements.iter().filter(|e| e.kind == "resistor").count(), 2);
}

// ---------------------------------------------------------------- block diagrams

#[test]
fn block_chain_connects() {
    let mut a = app(Figure::Block(Block::default()));
    keys(&mut a, " e<Enter><Enter> s<Enter> k<Enter><Esc> i<Enter> e<Enter><Enter>");
    assert_eq!(block(&a).nodes.len(), 5);
    assert_eq!(block(&a).edges.len(), 4);
    // A feedback line from the integrator back to the sum, below the row; from the end
    // of the row onto the integrator, with one stop on the arrow on the way.
    keys(&mut a, "hhhwj<Enter>hh<Enter>k<Enter><Tab>");
    let b = block(&a);
    assert_eq!(b.edges.len(), 5);
    assert_eq!(b.edges[4].bends, vec![Pt(3.0, 1.0), Pt(1.0, 1.0)]);
}

#[test]
fn lines_under_the_cursor_and_per_node() {
    let mut a = app(Figure::Block(Block::default()));
    // Two blocks, then a feedback line from the second back to the first, one row down.
    keys(&mut a, " k<Enter><Enter> k<Enter><Enter>hwj<Enter>h<Enter>k<Enter>");
    assert_eq!(block(&a).edges.len(), 2);
    // Cursor onto the feedback line's lower row: keys act on that line.
    keys(&mut a, "<Esc>j");
    assert_eq!(a.targets(), vec![ItemRef::Line(1)]);
    keys(&mut a, "-");
    assert_eq!(block(&a).edges[1].sign, "-");
    // Between the two adjacent blocks the cursor stops on the arrow.
    keys(&mut a, "kl");
    assert_eq!(a.cursor, Pt(0.5, 0.0));
    assert_eq!(a.targets(), vec![ItemRef::Line(0)]);
    keys(&mut a, "l");
    assert_eq!(a.cursor, Pt(1.0, 0.0));
    keys(&mut a, "h");
    assert_eq!(a.cursor, Pt(0.5, 0.0));
    // Along a long line there are no extra stops.
    keys(&mut a, "hjl");
    assert_eq!(a.cursor, Pt(1.0, 1.0));
    // On the first block, Tab walks only its lines.
    keys(&mut a, "hk<Tab>");
    assert_eq!(a.cursor, Pt(0.0, 0.0));
    assert_eq!(a.sel, vec![ItemRef::Line(0)]);
    keys(&mut a, "<Tab>");
    assert_eq!(a.sel, vec![ItemRef::Line(1)]);
    keys(&mut a, "<Tab>");
    assert_eq!(a.sel, vec![ItemRef::Line(0)]);
}

#[test]
fn placing_on_a_line_forks_it() {
    // System at column 0, output two cells to the right: a free cell between them.
    let fig = Figure::from_json(
        r#"{"kind": "block", "version": 3, "nodes": [
            {"id": "sys", "type": "box", "at": [0, 0], "label": "Regelstrecke"},
            {"id": "y", "type": "io", "at": [2, 0], "label": "Regelgröße"}],
            "edges": [{"from": "sys", "to": "y", "label": "$x$"}]}"#,
    )
    .unwrap();
    let mut a = app(fig);
    keys(&mut a, "l");
    assert_eq!(a.targets(), vec![ItemRef::Line(0)]);
    keys(&mut a, " b<Enter>");
    let b = block(&a);
    let br = b.nodes.iter().find(|n| n.kind == "branch").unwrap().id.clone();
    assert_eq!(b.edges.len(), 2);
    assert_eq!((b.edges[0].from.as_str(), b.edges[0].to.as_str(), b.edges[0].label.as_str()), ("sys", br.as_str(), "$x$"));
    assert_eq!((b.edges[1].from.as_str(), b.edges[1].to.as_str()), (br.as_str(), "y"));
    // The fork: a new output two rows below, then a line from the branch point to it.
    keys(&mut a, "<Esc>hhjj e<Enter><Esc>");
    keys(&mut a, "hkkwjj<Enter>");
    let b = block(&a);
    let out = b.nodes.last().unwrap();
    assert_eq!((out.kind.as_str(), out.at), ("io", Pt(1.0, 2.0)));
    assert_eq!(b.edges.len(), 3);
    assert_eq!((b.edges[2].from.as_str(), b.edges[2].to.as_str()), (br.as_str(), out.id.as_str()));
}

#[test]
fn minus_as_line_name_into_a_sum_becomes_the_sign() {
    let fig = Figure::from_json(
        r#"{"kind": "block", "version": 3, "nodes": [
            {"id": "k", "type": "gain", "at": [0, 1], "label": "$K$"},
            {"id": "s", "type": "sum", "at": [0, 0]}],
            "edges": [{"from": "k", "to": "s"}]}"#,
    )
    .unwrap();
    let mut a = app(fig);
    a.sel = vec![ItemRef::Line(0)];
    keys(&mut a, "c");
    type_text(&mut a, "-");
    keys(&mut a, "<Enter>");
    let e = &block(&a).edges[0];
    assert_eq!((e.sign.as_str(), e.label.as_str()), ("-", ""));
}

#[test]
fn esc_keeps_the_label_and_u_undoes_it() {
    let mut a = app(Figure::Block(Block::default()));
    keys(&mut a, " e<Enter>");
    assert!(matches!(a.mode, Mode::Insert(_)), "input/output asks for its label");
    type_text(&mut a, "Führungsgrößen\n• Soll-Lage");
    keys(&mut a, "<Esc>");
    assert_eq!(block(&a).nodes[0].label, "Führungsgrößen\n• Soll-Lage");
    keys(&mut a, "u");
    assert_eq!(block(&a).nodes[0].label, "$u$", "u goes back to the default label");
}

#[test]
fn generic_block_asks_for_its_label() {
    let mut a = app(Figure::Block(Block::default()));
    keys(&mut a, " g<Enter>");
    assert!(matches!(a.mode, Mode::Insert(_)), "label input opens after placing");
    assert_eq!(commands::panel(&a).title, "Typing a label");
    assert_eq!((block(&a).nodes[0].kind.as_str(), block(&a).nodes[0].label.as_str()), ("box", "Block"));
}

#[test]
fn block_nodes_select_move_and_delete_like_parts() {
    let mut a = app(Figure::Block(Block::default()));
    keys(&mut a, " s<Enter> k<Enter><Esc>h");
    assert_eq!(a.cursor, Pt(1.0, 0.0));
    // x adds what lies here: the gain, then its line.
    keys(&mut a, "<Esc>xx");
    assert_eq!(a.sel, vec![ItemRef::Node(1), ItemRef::Line(0)]);
    keys(&mut a, "<Esc>mj<Enter>");
    assert_eq!(block(&a).nodes[1].at, Pt(1.0, 1.0));
    keys(&mut a, "d");
    assert_eq!((block(&a).nodes.len(), block(&a).edges.len()), (1, 0), "a node goes with its lines");
    keys(&mut a, "u");
    assert_eq!((block(&a).nodes.len(), block(&a).edges.len()), (2, 1));
}

// ---------------------------------------------------------------- magnetic figures

#[test]
fn magnetic_flip_and_turns() {
    let mut a = app(presets::build_named("transformer").unwrap());
    keys(&mut a, "<Tab><Tab><Tab>F++");
    let m = magnetic(&a);
    assert_eq!(m.windings[1].sense, "ccw");
    assert_eq!(m.windings[1].turns, 5);
}

#[test]
fn magnetic_items_move_delete_and_label() {
    let mut a = app(presets::build_named("transformer").unwrap());
    keys(&mut a, "<Tab>");
    assert_eq!(a.sel, vec![ItemRef::Core]);
    assert!(commands::panel(&a).rows().all(|(k, _)| k != "d / Del"), "the core stays");
    let width = magnetic(&a).core.size.0;
    keys(&mut a, "mll<Enter>");
    assert!((magnetic(&a).core.size.0 - width - 1.0).abs() < 1e-9, "two steps right: 1 cm wider");
    keys(&mut a, "<Tab>c");
    type_text(&mut a, "$N_\"p\"$");
    keys(&mut a, "<Enter>");
    assert_eq!(magnetic(&a).windings[0].label, "$N_\"p\"$");
    let n = magnetic(&a).windings.len();
    keys(&mut a, "d");
    assert_eq!(magnetic(&a).windings.len(), n - 1);
    keys(&mut a, " w");
    assert_eq!(magnetic(&a).windings.len(), n, "space w adds a winding at once");
}

// ---------------------------------------------------------------- the command tables

/// Editor states covering every mode and kind, with and without a selection.
fn states() -> Vec<(&'static str, App)> {
    let mut out = vec![];
    let mut add = |name: &'static str, a: App| out.push((name, a));

    add("circuit, empty", app(Figure::Circuit(Circuit::default())));
    let mut a = rc_loop();
    a.cursor = Pt(1.0, 2.0);
    add("circuit, cursor on a part", a);
    let mut a = rc_loop();
    keys(&mut a, "<Tab>");
    add("circuit, part selected", a);
    let mut a = rc_loop();
    a.cursor = Pt(1.0, 0.0);
    keys(&mut a, "v");
    add("circuit, wire selected", a);
    let mut a = rc_loop();
    a.cursor = Pt(1.0, 0.0);
    keys(&mut a, "x<Tab>");
    keys(&mut a, "x");
    add("circuit, several selected", a);
    let mut a = rc_loop();
    keys(&mut a, " r");
    add("circuit, placing", a);
    let mut a = rc_loop();
    keys(&mut a, " b");
    add("circuit, placing a block", a);
    let mut a = rc_loop();
    keys(&mut a, "<Tab>m");
    add("circuit, moving", a);
    let mut a = rc_loop();
    keys(&mut a, "wk<Enter>");
    add("circuit, wire", a);
    let mut a = rc_loop();
    a.cursor = Pt(5.0, 5.0);
    keys(&mut a, "au");
    add("circuit, voltage arrow", a);
    let mut a = app(Figure::Circuit(Circuit::default()));
    keys(&mut a, " b<Enter><Esc>");
    add("circuit, labeled block", a);

    let mut a = app(Figure::Block(Block::default()));
    keys(&mut a, " s<Enter> k<Enter><Esc>");
    add("block, after placing", a);
    let mut a = app(Figure::Block(Block::default()));
    keys(&mut a, " s<Enter> k<Enter><Esc><Esc>h");
    add("block, cursor on a node", a);
    let mut a = app(Figure::Block(Block::default()));
    keys(&mut a, " s<Enter> k<Enter><Esc><Esc>hh");
    add("block, cursor on a line", a);
    let mut a = app(Figure::Block(Block::default()));
    keys(&mut a, " s<Enter> k<Enter><Esc><Esc>hwj<Enter>");
    add("block, drawing a line", a);
    let mut a = app(Figure::Block(Block::default()));
    keys(&mut a, " s");
    add("block, placing", a);

    let mut a = app(presets::build_named("transformer").unwrap());
    add("magnetic, nothing selected", app(presets::build_named("transformer").unwrap()));
    for name in ["magnetic, core", "magnetic, winding", "magnetic, second winding"] {
        keys(&mut a, "<Tab>");
        let mut b = app(a.fig.clone());
        b.sel = a.sel.clone();
        add(name, b);
    }
    let mut a = app(presets::build_named("transformer").unwrap());
    keys(&mut a, "<Tab>m");
    add("magnetic, moving", a);
    let mut a = app(generators::generate("ode", "m y'' + d y' + c y = F", &Map::new()).unwrap());
    keys(&mut a, "<Tab>");
    add("generated block diagram", a);
    out
}

/// Every key the editor knows, for probing.
fn all_keys() -> Vec<K> {
    let mut v: Vec<K> = (' '..='~').map(K::Char).collect();
    v.extend([K::Enter, K::Esc, K::Tab, K::Backspace, K::Delete]);
    v
}

#[test]
fn a_key_never_means_two_things_at_once() {
    for (name, a) in states() {
        for k in all_keys() {
            let applicable: Vec<&str> =
                commands::table(&a).into_iter().filter(|c| c.keys.contains(&k) && (c.help)(&a).is_some()).map(|c| c.shown).collect();
            assert!(applicable.len() <= 1, "{name}: {k:?} is {applicable:?}");
        }
    }
}

#[test]
fn the_panel_lists_exactly_the_keys_that_act() {
    for (name, a) in states() {
        let panel = commands::panel(&a);
        // The panel groups the rows; compare them as sets.
        let mut listed: Vec<&str> = panel.rows().map(|(k, _)| k.as_str()).collect();
        let mut acting: Vec<&str> = commands::table(&a).into_iter().filter(|c| (c.help)(&a).is_some()).map(|c| c.shown).collect();
        listed.sort_unstable();
        acting.sort_unstable();
        assert_eq!(listed, acting, "{name}");
        assert!(!listed.is_empty(), "{name}: no keys listed");
    }
}

#[test]
fn every_listed_key_runs() {
    // Each acting key, pressed in a fresh copy of each state, must not panic; keys that
    // do not act must leave the figure alone.
    for (name, a) in states() {
        let json = a.fig.to_json();
        for k in all_keys() {
            let acts = commands::table(&a).into_iter().any(|c| c.keys.contains(&k) && (c.help)(&a).is_some());
            let mut b = rebuild(&a);
            let ran = commands::run(&mut b, k);
            assert_eq!(ran, acts, "{name}: {k:?}");
            if !acts {
                assert_eq!(b.fig.to_json(), json, "{name}: {k:?} changed the figure without acting");
            }
        }
    }
}

/// A copy of an app in the same state (the app itself holds no clone of the history).
fn rebuild(a: &App) -> App {
    let mut b = app(a.fig.clone());
    b.cursor = a.cursor;
    b.sel = a.sel.clone();
    b.dir = a.dir;
    b.again = a.again.clone();
    b.chain = a.chain.clone();
    b.clipboard = a.clipboard.clone();
    b.fine = a.fine;
    b.vertical_first = a.vertical_first;
    b.mode = match &a.mode {
        Mode::Normal => Mode::Normal,
        Mode::Menu(m) => Mode::Menu(*m),
        Mode::Place { kind, original, rot } => Mode::Place { kind, original: original.clone(), rot: *rot },
        Mode::Move { original, delta } => Mode::Move { original: original.clone(), delta: *delta },
        Mode::Wire { points } => Mode::Wire { points: points.clone() },
        Mode::Voltage { from } => Mode::Voltage { from: *from },
        Mode::Line { from, bends } => Mode::Line { from: from.clone(), bends: bends.clone() },
        Mode::Insert(_) => panic!("typing is not a command state"),
    };
    b
}
