//! Block diagrams: nodes on fletcher cells (column, row; rows grow downwards) and lines
//! between them, behind [`Doc`]; plus what only block diagrams have: signs at sum
//! points, drawing lines, the integrator style.
//!
//! Placing nodes in a row chains them: a node placed right after another, directly to
//! its right, is connected to it. A node placed on a line goes into that line.

use lecfig_core::labels;
use lecfig_core::model::*;
use serde_json::Map;

use super::app::{App, Mode};
use super::commands::{Command, K};
use super::doc::*;
use super::menu::Menu;
use super::view::{Mark, Style};

/// The side panel's note in normal mode with nothing selected.
pub const NOTE: &str = "a node placed right of the last one connects to it";

fn node_at(b: &Block, cell: Pt) -> Option<usize> {
    b.nodes.iter().position(|n| same(n.at, cell))
}

fn id_prefix(kind: &str) -> &'static str {
    match kind {
        "sum" => "s",
        "gain" => "k",
        "integrator" => "i",
        "tf" => "g",
        "function" => "f",
        "branch" => "b",
        "box" => "bx",
        _ => "io",
    }
}

fn block_name(kind: &str) -> &'static str {
    match kind {
        "sum" => "sum",
        "gain" => "gain",
        "integrator" => "integrator",
        "tf" => "transfer function",
        "function" => "function",
        "branch" => "branch point",
        "box" => "block",
        _ => "input / output",
    }
}

fn default_label(b: &Block, kind: &str) -> String {
    match kind {
        "gain" => labels::math("K"),
        "tf" => labels::math("G(s)"),
        "function" => labels::math("f(dot)"),
        "box" => "Block".into(),
        "io" => labels::math(if b.nodes.iter().any(|n| n.kind == "io") { "y" } else { "u" }),
        _ => String::new(),
    }
}

/// A line's path in cells: from-node, bends, to-node.
fn edge_path(b: &Block, e: &BEdge) -> Vec<Pt> {
    let pos = |id: &str| b.nodes.iter().find(|n| n.id == id).map(|n| n.at);
    let mut pts = vec![];
    pts.extend(pos(&e.from));
    pts.extend(e.bends.iter().copied());
    pts.extend(pos(&e.to));
    pts
}

fn line_dist(b: &Block, e: &BEdge, p: Pt) -> f64 {
    edge_path(b, e).windows(2).map(|s| seg_dist(p, s[0], s[1])).fold(f64::MAX, f64::min)
}

/// Lines connected to node `i`.
fn node_lines(b: &Block, i: usize) -> Vec<usize> {
    let id = &b.nodes[i].id;
    (0..b.edges.len()).filter(|&k| &b.edges[k].from == id || &b.edges[k].to == id).collect()
}

/// Splits line `k` at `cell` into two lines through node `id`. The signal name stays on
/// the first part, the sign (drawn at the arrow head) on the second.
fn split_edge(b: &mut Block, k: usize, id: &str, cell: Pt) {
    let path = edge_path(b, &b.edges[k]);
    let e = b.edges.remove(k);
    // Segment s runs from path[s] to path[s + 1]; path[1..len-1] are the bends.
    let s = path.windows(2).position(|w| seg_dist(cell, w[0], w[1]) < EPS).unwrap_or(0).min(e.bends.len());
    let before: Vec<Pt> = e.bends[..s].iter().copied().filter(|p| !same(*p, cell)).collect();
    let after: Vec<Pt> = e.bends[s..].iter().copied().filter(|p| !same(*p, cell)).collect();
    b.edges.insert(k, BEdge { from: e.from.clone(), to: id.into(), label: e.label.clone(), bends: before, ..Default::default() });
    b.edges.insert(k + 1, BEdge { from: id.into(), to: e.to, sign: e.sign, bends: after, extra: e.extra, ..Default::default() });
}

/// The cell a (possibly half-way) cursor belongs to.
fn whole(p: Pt) -> Pt {
    Pt(p.0.floor(), p.1.floor())
}

fn is_half(p: Pt) -> bool {
    p.0.fract() != 0.0 || p.1.fract() != 0.0
}

/// "+" or "-" typed as the name of a line into a sum point is meant as its sign.
fn sign_typed(text: &str) -> Option<&'static str> {
    match labels::as_math(text).unwrap_or(text).trim() {
        "+" => Some("+"),
        "-" | "−" => Some("-"),
        _ => None,
    }
}

impl Doc for Block {
    fn items_at(&self, p: Pt) -> Vec<ItemRef> {
        let mut nodes: Vec<(f64, ItemRef)> = (self.nodes.iter().enumerate())
            .filter(|(_, n)| (n.at.0 - p.0).abs() < 0.4 && (n.at.1 - p.1).abs() < 0.4)
            .map(|(i, n)| (n.at.dist(p), ItemRef::Node(i)))
            .collect();
        let mut lines: Vec<(f64, ItemRef)> =
            (self.edges.iter().enumerate()).map(|(k, e)| (line_dist(self, e, p), ItemRef::Line(k))).filter(|(d, _)| *d < 0.2).collect();
        nodes.sort_by(|a, b| a.0.total_cmp(&b.0));
        lines.sort_by(|a, b| a.0.total_cmp(&b.0));
        nodes.into_iter().chain(lines).map(|(_, it)| it).collect()
    }

    /// On a node: its own lines; elsewhere: all lines.
    fn tab_order(&self, cursor: Pt) -> Vec<ItemRef> {
        let lines = match node_at(self, cursor) {
            Some(i) => node_lines(self, i),
            None => (0..self.edges.len()).collect(),
        };
        lines.into_iter().map(ItemRef::Line).collect()
    }

    fn tab_help(&self, cursor: Pt) -> Option<String> {
        let n = self.tab_order(cursor).len();
        match node_at(self, cursor) {
            _ if n == 0 => None,
            Some(_) => Some(format!("select its lines ({n}) one by one")),
            None => Some("select the next line".into()),
        }
    }

    fn describe(&self, item: ItemRef) -> String {
        match item {
            ItemRef::Node(i) => {
                let n = &self.nodes[i];
                format!("{} {}", block_name(&n.kind), n.label).trim_end().to_string()
            }
            ItemRef::Line(k) => format!("line from {} to {}", self.edges[k].from, self.edges[k].to),
            _ => "annotation".into(),
        }
    }

    fn details(&self, item: ItemRef) -> Option<String> {
        match item {
            ItemRef::Line(k) if !self.edges[k].sign.is_empty() => Some(format!("sign {}", self.edges[k].sign)),
            _ => None,
        }
    }

    fn outline(&self, item: ItemRef) -> Option<Outline> {
        match item {
            ItemRef::Node(i) => {
                let at = self.nodes.get(i)?.at;
                Some(Outline::Box(at - Pt(0.3, 0.3), at + Pt(0.3, 0.3)))
            }
            ItemRef::Line(k) => Some(Outline::Path(edge_path(self, self.edges.get(k)?))),
            _ => None,
        }
    }

    fn move_help(&self, items: &[ItemRef]) -> Option<String> {
        let nodes = items.iter().any(|it| matches!(it, ItemRef::Node(_)));
        let bent = items.iter().any(|it| matches!(it, ItemRef::Line(k) if self.edges.get(*k).is_some_and(|e| !e.bends.is_empty())));
        if nodes {
            Some("move (lines follow)".into())
        } else if bent {
            Some("move the line's bends".into())
        } else {
            None
        }
    }

    /// Nodes move; the bends of selected lines, and of lines between two moved nodes,
    /// move along.
    fn move_by(&mut self, items: &[ItemRef], d: Pt) {
        let mut ids = vec![];
        for it in items {
            if let ItemRef::Node(i) = *it {
                let n = &mut self.nodes[i];
                n.at += d;
                ids.push(n.id.clone());
            }
        }
        for (k, e) in self.edges.iter_mut().enumerate() {
            if items.contains(&ItemRef::Line(k)) || (ids.contains(&e.from) && ids.contains(&e.to)) {
                for p in &mut e.bends {
                    *p += d;
                }
            }
        }
    }

    fn delete_help(&self, items: &[ItemRef]) -> Option<String> {
        match items {
            [] => None,
            [ItemRef::Node(_)] => Some("delete it and its lines".into()),
            [ItemRef::Line(_)] => Some("delete the line".into()),
            _ => Some(format!("delete all {} (nodes with their lines)", items.len())),
        }
    }

    fn delete(&mut self, items: &[ItemRef]) {
        let mut nodes: Vec<usize> = items.iter().filter_map(|it| if let ItemRef::Node(i) = it { Some(*i) } else { None }).collect();
        let mut lines: Vec<usize> = items.iter().filter_map(|it| if let ItemRef::Line(k) = it { Some(*k) } else { None }).collect();
        let mut notes: Vec<usize> = items.iter().filter_map(|it| if let ItemRef::Note(k) = it { Some(*k) } else { None }).collect();
        let ids: Vec<&String> = nodes.iter().map(|&i| &self.nodes[i].id).collect();
        lines.extend((0..self.edges.len()).filter(|&k| ids.contains(&&self.edges[k].from) || ids.contains(&&self.edges[k].to)));
        for v in [&mut nodes, &mut lines, &mut notes] {
            v.sort_unstable();
            v.dedup();
        }
        for k in lines.into_iter().rev() {
            self.edges.remove(k);
        }
        for i in nodes.into_iter().rev() {
            self.nodes.remove(i);
        }
        for k in notes.into_iter().rev() {
            if k < self.annotations.len() {
                self.annotations.remove(k);
            }
        }
    }

    fn text(&self, r: TextRef) -> Option<String> {
        if r.field != Field::Label {
            return None;
        }
        match r.item {
            ItemRef::Node(i) => self.nodes.get(i).map(|n| n.label.clone()),
            ItemRef::Line(k) => self.edges.get(k).map(|e| e.label.clone()),
            ItemRef::Note(k) => self.annotations.get(k).map(|a| match a {
                Annotation::Text { content, .. } | Annotation::Voltage { content, .. } | Annotation::Callout { content, .. } => content.clone(),
            }),
            _ => None,
        }
    }

    fn set_text(&mut self, r: TextRef, text: &str) {
        if r.field != Field::Label {
            return;
        }
        match r.item {
            ItemRef::Node(i) => {
                if let Some(n) = self.nodes.get_mut(i) {
                    n.label = text.into();
                }
            }
            ItemRef::Line(k) => {
                if let Some(e) = self.edges.get_mut(k) {
                    e.label = text.into();
                }
            }
            ItemRef::Note(k) => {
                if let Some(Annotation::Text { content, .. } | Annotation::Voltage { content, .. } | Annotation::Callout { content, .. }) =
                    self.annotations.get_mut(k)
                {
                    *content = text.into();
                }
            }
            _ => {}
        }
    }

    fn after_text(&mut self, r: TextRef) -> Option<String> {
        let ItemRef::Line(k) = r.item else { return None };
        let e = self.edges.get(k)?;
        let into_sum = self.nodes.iter().any(|n| n.id == e.to && n.kind == "sum");
        let sign = sign_typed(&e.label).filter(|_| into_sum)?;
        let e = &mut self.edges[k];
        e.sign = sign.into();
        e.label.clear();
        Some(format!("set as the sign at the sum point ({sign})"))
    }

    fn y_down(&self) -> bool {
        true
    }

    fn move_step(&self, _fine: bool) -> f64 {
        1.0
    }

    fn step(&self, cursor: Pt, d: Pt, big: bool, _fine: bool) -> Pt {
        whole(cursor) + d.scale(if big { 5.0 } else { 1.0 })
    }

    /// Between two adjacent nodes joined by a line there is no free cell, so the cursor
    /// stops half-way, on the line, before reaching the next node.
    fn nav_step(&self, c: Pt, d: Pt, big: bool, fine: bool) -> Pt {
        if big {
            return self.step(c, d, big, fine);
        }
        if is_half(c) {
            // Along the line: on to the next node; across it: back onto whole cells.
            let along = (c.0.fract() != 0.0 && d.0 != 0.0) || (c.1.fract() != 0.0 && d.1 != 0.0);
            return if along { c + d.scale(0.5) } else { whole(c) + d };
        }
        let mid = c + d.scale(0.5);
        let both_nodes = node_at(self, c).is_some() && node_at(self, c + d).is_some();
        let line_there = self.edges.iter().any(|e| line_dist(self, e, mid) < EPS);
        if both_nodes && line_there { mid } else { c + d }
    }

    fn snap(&self, p: Pt, _fine: bool) -> Pt {
        Pt(p.0.round(), p.1.round())
    }

    fn place_at(&self, p: Pt) -> Pt {
        whole(p)
    }

    fn menu(&self) -> Menu {
        Menu::Block
    }

    fn place(&mut self, kind: &str, cell: Pt, how: &PlaceCtx) -> Result<Placed, String> {
        if node_at(self, cell).is_some() {
            return Err("this cell already holds a node".into());
        }
        let base = id_prefix(kind);
        let id = (1..).map(|n| format!("{base}{n}")).find(|id| self.nodes.iter().all(|n| &n.id != id)).unwrap();
        let label = default_label(self, kind);
        // Chain: connect from the node placed just before, if it sits directly to the left.
        let chain_from = (how.chain.as_ref())
            .and_then(|id| self.nodes.iter().find(|n| &n.id == id))
            .filter(|n| same(n.at, Pt(cell.0 - 1.0, cell.1)))
            .map(|n| n.id.clone());
        // Placed on a line: the node goes into that line (e.g. a branch point for a fork).
        let split = self.edges.iter().position(|e| line_dist(self, e, cell) < EPS);
        self.nodes.push(BNode { id: id.clone(), kind: kind.into(), at: cell, label, extra: Map::new() });
        if let Some(k) = split {
            split_edge(self, k, &id, cell);
        } else if let Some(from) = chain_from {
            self.edges.push(BEdge { from, to: id.clone(), ..Default::default() });
        }
        let item = ItemRef::Node(self.nodes.len() - 1);
        // Nodes whose label is the point of placing them ask for it straight away.
        let ask = matches!(kind, "box" | "io" | "gain" | "tf" | "function").then(|| TextRef::label(item));
        Ok(Placed {
            item,
            cursor: Pt(cell.0 + 1.0, cell.1),
            ask,
            chain: Some(id),
            message: "placed · the next node to the right connects automatically · c label".into(),
        })
    }

    fn part_name(&self, kind: &str) -> String {
        block_name(kind).into()
    }

    fn is_empty(&self) -> bool {
        self.nodes.is_empty() && self.edges.is_empty() && self.annotations.is_empty()
    }
}

// ---------------------------------------------------------------- what only block diagrams have

fn block(app: &App) -> &Block {
    match &app.fig {
        Figure::Block(b) => b,
        _ => unreachable!("block-diagram command on another kind"),
    }
}

fn block_mut(app: &mut App) -> &mut Block {
    match &mut app.fig {
        Figure::Block(b) => b,
        _ => unreachable!("block-diagram command on another kind"),
    }
}

/// The lines the sign keys act on.
fn target_lines(app: &App) -> Vec<usize> {
    app.targets().into_iter().filter_map(|it| if let ItemRef::Line(k) = it { Some(k) } else { None }).collect()
}

fn set_sign(app: &mut App, sign: &str) {
    let lines = target_lines(app);
    app.checkpoint();
    for k in lines {
        block_mut(app).edges[k].sign = sign.into();
    }
}

fn line_enter(app: &mut App) {
    let Mode::Line { from, bends } = &mut app.mode else { return };
    let b = match &app.fig {
        Figure::Block(b) => b,
        _ => return,
    };
    match node_at(b, app.cursor) {
        Some(i) if b.nodes[i].id != *from => {
            let edge = BEdge { from: std::mem::take(from), to: b.nodes[i].id.clone(), bends: std::mem::take(bends), ..Default::default() };
            app.mode = Mode::Normal;
            app.checkpoint();
            let b = block_mut(app);
            b.edges.push(edge);
            app.sel = vec![ItemRef::Line(b.edges.len() - 1)];
            app.message = "line added · + / - sets the sign at its head · c labels it".into();
        }
        _ => bends.push(app.cursor),
    }
}

/// Keys that only block diagrams have, in normal mode.
pub static NORMAL: &[Command] = &[
    Command {
        keys: &[K::Char('w')],
        shown: "w",
        group: "add",
        help: |app| node_at(block(app), app.cursor).map(|_| "draw a line from the node at the cursor".into()),
        run: |app, _| {
            if let Some(i) = node_at(block(app), app.cursor) {
                app.mode = Mode::Line { from: block(app).nodes[i].id.clone(), bends: vec![] };
                app.message = "line: move to the target node, Enter (Enter on empty cells bends)".into();
            }
        },
    },
    Command {
        keys: &[K::Char('+'), K::Char('-')],
        shown: "+ / -",
        group: "edit",
        help: |app| (!target_lines(app).is_empty()).then(|| "sign at the arrow head (at a sum point)".into()),
        run: |app, k| set_sign(app, if k == K::Char('+') { "+" } else { "-" }),
    },
    Command {
        keys: &[K::Char('0')],
        shown: "0",
        group: "edit",
        help: |app| (!target_lines(app).is_empty()).then(|| "no sign".into()),
        run: |app, _| set_sign(app, ""),
    },
    Command {
        keys: &[K::Char('S')],
        shown: "S",
        group: "edit",
        help: |app| Some(if block(app).style.blocks == "laplace" { "draw integrators as ∫" } else { "draw integrators as 1/s" }.into()),
        run: |app, _| {
            app.checkpoint();
            let style = &mut block_mut(app).style.blocks;
            let laplace = style != "laplace";
            *style = if laplace { "laplace".into() } else { "time".into() };
            app.message = format!("integrators drawn as {}", if laplace { "1/s" } else { "∫" });
        },
    },
];

/// Keys while drawing a line.
pub static LINE: &[Command] = &[
    Command {
        keys: &[K::Enter],
        shown: "Enter / click",
        group: "points",
        help: |_| Some("on a node: connect to it; on an empty cell: bend the line here".into()),
        run: |app, _| line_enter(app),
    },
    Command {
        keys: &[K::Backspace],
        shown: "Backspace",
        group: "points",
        help: |app| matches!(&app.mode, Mode::Line { bends, .. } if !bends.is_empty()).then(|| "take back the last bend".into()),
        run: |app, _| {
            if let Mode::Line { bends, .. } = &mut app.mode {
                bends.pop();
            }
        },
    },
    Command {
        keys: &[K::Esc],
        shown: "Esc",
        group: "points",
        help: |_| Some("cancel".into()),
        run: |app, _| {
            app.mode = Mode::Normal;
            app.message = "line cancelled".into();
        },
    },
];

/// What the overlay shows besides selection and cursor.
pub fn marks(app: &App) -> Vec<Mark> {
    let b = block(app);
    let mut out = vec![Mark::Cell(app.cursor)];
    if let Mode::Line { from, bends } = &app.mode {
        let mut pts: Vec<Pt> = b.nodes.iter().find(|n| &n.id == from).map(|n| n.at).into_iter().collect();
        pts.extend(bends.iter().copied());
        pts.push(app.cursor);
        out.push(Mark::Path(pts, Style::Accent));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row() -> Block {
        let mut b = Block::default();
        let mut chain = None;
        for (k, kind) in ["io", "sum", "gain"].into_iter().enumerate() {
            let placed = b.place(kind, Pt(k as f64, 0.0), &PlaceCtx { chain, ..Default::default() }).unwrap();
            chain = placed.chain;
        }
        b
    }

    #[test]
    fn placing_in_a_row_chains_and_labels_as_formulas() {
        let b = row();
        assert_eq!(b.edges.len(), 2);
        assert_eq!((b.edges[1].from.as_str(), b.edges[1].to.as_str()), ("s1", "k1"));
        assert_eq!(b.nodes[0].label, "$u$");
        assert_eq!(b.nodes[2].label, "$K$");
        let mut b = row();
        assert!(b.place("tf", Pt(1.0, 0.0), &PlaceCtx::default()).is_err(), "occupied cell");
    }

    #[test]
    fn half_stops_between_adjacent_nodes() {
        let b = row();
        assert_eq!(b.nav_step(Pt(0.0, 0.0), Pt(1.0, 0.0), false, false), Pt(0.5, 0.0));
        assert_eq!(b.nav_step(Pt(0.5, 0.0), Pt(1.0, 0.0), false, false), Pt(1.0, 0.0));
        assert_eq!(b.nav_step(Pt(0.5, 0.0), Pt(0.0, 1.0), false, false), Pt(0.0, 1.0));
        assert_eq!(b.step(Pt(0.5, 0.0), Pt(1.0, 0.0), false, false), Pt(1.0, 0.0), "drawing goes by whole cells");
        assert_eq!(b.items_at(Pt(0.5, 0.0)), vec![ItemRef::Line(0)]);
        assert_eq!(b.items_at(Pt(1.0, 0.0)), vec![ItemRef::Node(1), ItemRef::Line(0), ItemRef::Line(1)]);
    }

    #[test]
    fn moving_nodes_takes_inner_bends_along() {
        let mut b = row();
        b.edges.push(BEdge { from: "k1".into(), to: "s1".into(), bends: vec![Pt(2.0, 1.0), Pt(1.0, 1.0)], ..Default::default() });
        b.move_by(&[ItemRef::Node(1), ItemRef::Node(2)], Pt(0.0, 2.0));
        assert_eq!(b.nodes[1].at, Pt(1.0, 2.0));
        assert_eq!(b.edges[2].bends, vec![Pt(2.0, 3.0), Pt(1.0, 3.0)]);
        b.delete(&[ItemRef::Node(1)]);
        assert_eq!(b.edges.len(), 0, "a node's lines go with it");
    }

    #[test]
    fn minus_typed_into_a_sum_line_is_its_sign() {
        let mut b = row();
        let r = TextRef::label(ItemRef::Line(0));
        b.set_text(r, "$-$");
        assert!(b.after_text(r).is_some());
        assert_eq!((b.edges[0].sign.as_str(), b.edges[0].label.as_str()), ("-", ""));
        let r = TextRef::label(ItemRef::Line(1));
        b.set_text(r, "-");
        assert!(b.after_text(r).is_none(), "only lines into a sum point");
    }
}
