//! Circuits: geometry and editing behind [`Doc`], plus what only circuits have: wires,
//! voltage and current arrows, labeled-block sizes, copy and paste.
//!
//! Wires connect by position: a wire point that sits on a pin moves with the part. Pin
//! references in wires (`"r1.out"`, from presets) are resolved, and kept as they are.

use lecfig_core::labels;
use lecfig_core::model::*;
use lecfig_core::parts::{self, Shape};

use super::app::{App, InsertTarget, Mode};
use super::commands::{Command, K};
use super::doc::*;
use super::menu::Menu;
use super::view::{Mark, Style};

// ---------------------------------------------------------------- geometry

/// All pins in the circuit: (reference, position).
pub fn all_pins(c: &Circuit) -> Vec<(String, Pt)> {
    c.elements.iter().flat_map(parts::pins).collect()
}

/// Position of a wire point: a coordinate, or a pin reference resolved to its pin.
fn resolve(c: &Circuit, p: &WirePt) -> Option<Pt> {
    match p {
        WirePt::At(p) => Some(*p),
        WirePt::Pin(r) => all_pins(c).into_iter().find(|(n, _)| n == r).map(|(_, p)| p),
    }
}

pub fn wire_points(c: &Circuit, w: &Wire) -> Vec<Pt> {
    w.points.iter().filter_map(|p| resolve(c, p)).collect()
}

fn target_point(c: &Circuit, t: &Target) -> Option<Pt> {
    match t {
        Target::At(p) => Some(*p),
        Target::Anchor(r) => resolve(c, &WirePt::Pin(r.clone())),
        Target::Core(_) => None,
    }
}

/// Bounding box of points, grown by `m`.
fn grow(pts: &[Pt], m: f64) -> Option<(Pt, Pt)> {
    let first = *pts.first()?;
    let (mut lo, mut hi) = (first, first);
    for p in pts {
        lo = Pt(lo.0.min(p.0), lo.1.min(p.1));
        hi = Pt(hi.0.max(p.0), hi.1.max(p.1));
    }
    Some((Pt(lo.0 - m, lo.1 - m), Pt(hi.0 + m, hi.1 + m)))
}

/// Bounding box of an item, a little larger than the symbol.
fn bbox(c: &Circuit, item: ItemRef) -> Option<(Pt, Pt)> {
    match item {
        ItemRef::Part(i) => {
            let e = c.elements.get(i)?;
            if let (Some(a), Some(b)) = (e.from, e.to) {
                return grow(&[a, b], 0.35);
            }
            let at = e.at?;
            if e.kind == "block" {
                let (w, h, _, _) = parts::block_shape(e);
                let (w, h) = if e.rot.rem_euclid(180) == 90 { (h, w) } else { (w, h) };
                return grow(&[at + Pt(-w / 2.0, -h / 2.0), at + Pt(w / 2.0, h / 2.0)], 0.1);
            }
            let mut pts: Vec<Pt> = parts::pins(e).into_iter().map(|(_, p)| p).collect();
            pts.push(at);
            let m = match e.kind.as_str() {
                "node" | "terminal" => 0.2,
                "ground" | "earth" | "vcc" | "vee" => 0.45,
                _ => 0.3,
            };
            grow(&pts, m)
        }
        ItemRef::Wire(i) => grow(&wire_points(c, c.wires.get(i)?), 0.12),
        ItemRef::Note(i) => match c.annotations.get(i)? {
            Annotation::Text { at, .. } => grow(&[*at], 0.3),
            Annotation::Voltage { .. } => grow(&voltage_arc(c, i)?, 0.2),
            Annotation::Callout { to, rel, .. } => {
                let p = target_point(c, to)?;
                grow(&[p, p + *rel], 0.2)
            }
        },
        _ => None,
    }
}

fn inside(p: Pt, (lo, hi): (Pt, Pt)) -> bool {
    p.0 >= lo.0 && p.0 <= hi.0 && p.1 >= lo.1 && p.1 <= hi.1
}

/// The nearest pin within `r` of `p`.
pub fn pin_near(c: &Circuit, p: Pt, r: f64) -> Option<(String, Pt)> {
    all_pins(c).into_iter().filter(|(_, q)| q.dist(p) < r).min_by(|a, b| a.1.dist(p).total_cmp(&b.1.dist(p)))
}

/// The number in an auto-numbered label `$R_3$` (also `R_3` from older files).
fn label_number(label: &str, prefix: &str) -> Option<u32> {
    let formula = labels::as_math(label).unwrap_or(label);
    formula.strip_prefix(prefix)?.strip_prefix('_')?.parse().ok()
}

/// Next free numbered label for a prefix: `$R_1$`, `$R_2$`, … after the highest one.
pub fn next_label(c: &Circuit, prefix: &str) -> String {
    if prefix.is_empty() {
        return String::new();
    }
    let mut max = 0;
    for e in &c.elements {
        let texts = [Some(e.label.as_str()), e.u.as_ref().map(Deco::content), e.i.as_ref().map(Deco::content)];
        for t in texts.into_iter().flatten() {
            max = max.max(label_number(t, prefix).unwrap_or(0));
        }
    }
    labels::math(&format!("{prefix}_{}", max + 1))
}

/// A fresh element id for a type: r1, r2, … (or a short name for unprefixed parts).
fn next_id(c: &Circuit, kind: &str) -> String {
    let base = match parts::part(kind).map(|p| p.prefix).unwrap_or("") {
        "" => match kind {
            "ground" | "earth" => "gnd".to_string(),
            "block" => "b".to_string(),
            "transformer" => "tr".to_string(),
            "node" => "n".to_string(),
            "terminal" => "t".to_string(),
            k => k.trim_start_matches('l').chars().take(3).collect(),
        },
        p => p.to_lowercase(),
    };
    (1..).map(|n| format!("{base}{n}")).find(|id| c.elements.iter().all(|e| &e.id != id)).unwrap()
}

/// Adds a part: two-terminal parts run 2 units along `dir`, others turn by `rot`.
fn new_part(c: &mut Circuit, kind: &str, at: Pt, dir: Pt, rot: i32) -> usize {
    let part = parts::part(kind);
    let id = next_id(c, kind);
    let mut e = Element { id, kind: kind.into(), ..Default::default() };
    match part.map(|p| p.shape) {
        Some(Shape::TwoTerminal) => {
            e.from = Some(at);
            e.to = Some(at + dir.scale(2.0));
            let prefix = part.map(|p| p.prefix).unwrap_or("");
            // Sources carry their name on the arrow.
            if matches!(kind, "vsource" | "acvsource" | "battery" | "dvsource") {
                e.u = Some(Deco::Text(next_label(c, prefix)));
            } else {
                e.label = next_label(c, prefix);
            }
        }
        _ => {
            e.at = Some(at);
            e.rot = rot.rem_euclid(360);
            if kind != "terminal" {
                e.label = next_label(c, part.map(|p| p.prefix).unwrap_or(""));
            }
            if kind == "block" {
                e.extra.insert("size".into(), serde_json::json!([3, 4]));
                e.extra.insert("inputs".into(), serde_json::json!(2));
                e.extra.insert("outputs".into(), serde_json::json!(2));
            }
        }
    }
    c.elements.push(e);
    c.elements.len() - 1
}

/// Moves items by `d`; wire points on moved pins follow, and wires stay orthogonal by
/// inserting a jog where a segment would turn diagonal.
fn move_items(c: &mut Circuit, items: &[ItemRef], d: Pt) {
    let moved: Vec<usize> = items.iter().filter_map(|i| if let ItemRef::Part(e) = i { Some(*e) } else { None }).collect();
    let moved_pins: Vec<Pt> = moved.iter().flat_map(|&i| parts::pins(&c.elements[i])).map(|(_, p)| p).collect();
    for &i in &moved {
        let e = &mut c.elements[i];
        for p in [&mut e.from, &mut e.to, &mut e.at].into_iter().flatten() {
            *p += d;
        }
    }
    for (wi, w) in c.wires.iter_mut().enumerate() {
        if items.contains(&ItemRef::Wire(wi)) {
            for p in &mut w.points {
                if let WirePt::At(q) = p {
                    *q += d;
                }
            }
            continue;
        }
        let before: Vec<Option<Pt>> = w.points.iter().map(|p| if let WirePt::At(q) = p { Some(*q) } else { None }).collect();
        let moves: Vec<bool> = before.iter().map(|q| q.is_some_and(|q| moved_pins.iter().any(|m| same(*m, q)))).collect();
        if !moves.contains(&true) {
            continue;
        }
        let mut pts = before.clone();
        for (k, m) in moves.iter().enumerate() {
            if *m {
                pts[k] = pts[k].map(|q| q + d);
            }
        }
        // Drag an interior neighbour of a moved end along, so an L stays an L; wire ends
        // stay on their pins.
        for k in 0..pts.len() {
            if !moves[k] || pts.len() <= 2 {
                continue;
            }
            for j in [k.wrapping_sub(1), k + 1] {
                if j == 0 || j >= pts.len() - 1 || moves[j] {
                    continue;
                }
                let (Some(a0), Some(b0)) = (before[k], before[j]) else { continue };
                if let Some(q) = &mut pts[j] {
                    if (a0.1 - b0.1).abs() < EPS {
                        q.1 += d.1;
                    } else if (a0.0 - b0.0).abs() < EPS {
                        q.0 += d.0;
                    }
                }
            }
        }
        // Any diagonal left: insert a jog in the middle.
        let mut out: Vec<WirePt> = vec![];
        for k in 0..pts.len() {
            if k > 0
                && let (Some(a), Some(b)) = (pts[k - 1], pts[k])
                && (a.0 - b.0).abs() > EPS
                && (a.1 - b.1).abs() > EPS
            {
                let (a0, b0) = (before[k - 1].unwrap_or(a), before[k].unwrap_or(b));
                if (a0.1 - b0.1).abs() < EPS {
                    let mx = (a.0 + b.0) / 2.0;
                    out.push(WirePt::At(Pt(mx, a.1)));
                    out.push(WirePt::At(Pt(mx, b.1)));
                } else {
                    let my = (a.1 + b.1) / 2.0;
                    out.push(WirePt::At(Pt(a.0, my)));
                    out.push(WirePt::At(Pt(b.0, my)));
                }
            }
            out.push(match pts[k] {
                Some(q) => WirePt::At(q),
                None => w.points[k].clone(),
            });
        }
        w.points = out;
    }
    for (ai, a) in c.annotations.iter_mut().enumerate() {
        if !items.contains(&ItemRef::Note(ai)) {
            continue;
        }
        match a {
            Annotation::Text { at, .. } => *at += d,
            Annotation::Callout { rel, .. } => *rel += d,
            Annotation::Voltage { bend, offset, .. } => reshape(bend, offset, d),
        }
    }
    simplify_wires(c);
}

/// How far a free voltage arrow bulges when none is stored, as a fraction of its length;
/// the same default as `voltage-arrow` in typst/lecfig/common.typ.
const VOLTAGE_BEND: f64 = 0.1;

/// Moving a voltage arrow by `d` reshapes it: up / down bulges it more / less (0.05 per
/// grid step), right / left moves it further out / back in (0.25 per grid step).
fn reshape(bend: &mut Option<f64>, offset: &mut Option<f64>, d: Pt) {
    let round = |x: f64| (x * 1000.0).round() / 1000.0;
    if d.1 != 0.0 {
        *bend = Some(round(bend.unwrap_or(VOLTAGE_BEND) + 0.05 * d.1));
    }
    if d.0 != 0.0 {
        *offset = Some(round(offset.unwrap_or(0.0) + 0.25 * d.0));
    }
}

/// Middle of the parts' extent; free voltage arrows bulge away from it. Mirrors
/// `middle` in typst/lecfig/render-circuit.typ.
fn parts_middle(c: &Circuit) -> Option<Pt> {
    let pts: Vec<Pt> = c.elements.iter().flat_map(|e| [e.from, e.to, e.at]).flatten().collect();
    grow(&pts, 0.0).map(|(lo, hi)| (lo + hi).scale(0.5))
}

/// The arc of free voltage arrow `i` as a polyline, for outlines and clicks. Mirrors
/// `voltage-arrow` in typst/lecfig/common.typ.
fn voltage_arc(c: &Circuit, i: usize) -> Option<Vec<Pt>> {
    let Annotation::Voltage { from, to, bend, offset, .. } = c.annotations.get(i)? else { return None };
    let (a, b) = (target_point(c, from)?, target_point(c, to)?);
    let d = a.dist(b);
    if d < EPS {
        return Some(vec![a]);
    }
    let along = (b - a).scale(1.0 / d);
    let left = Pt(-along.1, along.0);
    let mid = (a + b).scale(0.5);
    let side = match parts_middle(c) {
        Some(m) if (mid.0 - m.0) * left.0 + (mid.1 - m.1) * left.1 < 0.0 => left.scale(-1.0),
        _ => left,
    };
    let gap = (0.2 * d).min(0.45);
    let sag = bend.unwrap_or(VOLTAGE_BEND) * (d - 2.0 * gap);
    let out = side.scale(offset.unwrap_or(0.0));
    let (p, q) = (a + along.scale(gap) + out, b - along.scale(gap) + out);
    let apex = mid + side.scale(sag) + out;
    // A quadratic curve through p, apex and q: close enough to the circular arc.
    let ctrl = apex.scale(2.0) - (p + q).scale(0.5);
    let point = |t: f64| p.scale((1.0 - t) * (1.0 - t)) + ctrl.scale(2.0 * t * (1.0 - t)) + q.scale(t * t);
    Some((0..=12).map(|k| point(k as f64 / 12.0)).collect())
}

fn path_dist(p: Pt, pts: &[Pt]) -> f64 {
    match pts {
        [only] => p.dist(*only),
        _ => pts.windows(2).map(|s| seg_dist(p, s[0], s[1])).fold(f64::MAX, f64::min),
    }
}

/// Drops repeated points, merges straight runs, removes wires of a single point.
fn simplify_wires(c: &mut Circuit) {
    for w in &mut c.wires {
        let mut out: Vec<WirePt> = vec![];
        for p in w.points.drain(..) {
            if let (Some(WirePt::At(last)), WirePt::At(q)) = (out.last(), &p)
                && same(*last, *q)
            {
                continue;
            }
            if out.len() >= 2
                && let (WirePt::At(a), WirePt::At(b), WirePt::At(q)) = (&out[out.len() - 2], &out[out.len() - 1], &p)
            {
                let straight = ((a.0 - b.0).abs() < EPS && (b.0 - q.0).abs() < EPS) || ((a.1 - b.1).abs() < EPS && (b.1 - q.1).abs() < EPS);
                let between = (b.0 - a.0) * (q.0 - b.0) + (b.1 - a.1) * (q.1 - b.1) > 0.0;
                if straight && between {
                    out.pop();
                }
            }
            out.push(p);
        }
        w.points = out;
    }
    c.wires.retain(|w| w.points.len() >= 2);
}

/// Number of connections at `p`: wire ends count once, wires passing through twice,
/// pins once.
fn degree(c: &Circuit, p: Pt) -> usize {
    let mut n = 0;
    for w in &c.wires {
        let pts = wire_points(c, w);
        for (k, q) in pts.iter().enumerate() {
            if same(*q, p) {
                n += if k == 0 || k == pts.len() - 1 { 1 } else { 2 };
            }
        }
        for s in pts.windows(2) {
            if !same(s[0], p) && !same(s[1], p) && seg_dist(p, s[0], s[1]) < 1e-4 {
                n += 2;
            }
        }
    }
    n + all_pins(c).iter().filter(|(_, q)| same(*q, p)).count()
}

/// Adds junction dots where three or more connections meet at the given points.
fn add_junctions(c: &mut Circuit, points: &[Pt]) {
    for &p in points {
        let has_node = c.elements.iter().any(|e| e.kind == "node" && e.at.is_some_and(|a| same(a, p)));
        if !has_node && degree(c, p) >= 3 {
            let id = next_id(c, "node");
            c.elements.push(Element { id, kind: "node".into(), at: Some(p), ..Default::default() });
        }
    }
}

/// Orthogonal route from `a` to `b`: one corner, horizontal first unless `vertical_first`.
fn route(a: Pt, b: Pt, vertical_first: bool) -> Vec<Pt> {
    if (a.0 - b.0).abs() < EPS || (a.1 - b.1).abs() < EPS {
        return vec![b];
    }
    let corner = if vertical_first { Pt(a.0, b.1) } else { Pt(b.0, a.1) };
    vec![corner, b]
}

fn is_two_terminal(e: &Element) -> bool {
    e.from.is_some() && e.to.is_some()
}

fn open_dot(e: &Element) -> bool {
    e.extra.get("open").and_then(|v| v.as_bool()).unwrap_or(false)
}

fn deco_text(d: &Option<Deco>) -> String {
    d.as_ref().map(|d| d.content().to_string()).unwrap_or_default()
}

/// A new text for a voltage/current arrow; an empty text removes the arrow.
fn deco_with(old: &Option<Deco>, text: &str) -> Option<Deco> {
    if text.trim().is_empty() {
        return None;
    }
    Some(match old {
        Some(Deco::Full { invert, anchor, .. }) => Deco::Full { content: text.into(), invert: *invert, anchor: anchor.clone() },
        _ => Deco::Text(text.into()),
    })
}

/// The arrow name that matches a label: `$R_1$` → `$U_1$`; otherwise the bare letter.
fn deco_default(label: &str, letter: &str) -> String {
    let formula = labels::as_math(label).unwrap_or(label);
    match formula.split_once('_') {
        Some((_, sub)) if !sub.is_empty() => labels::math(&format!("{letter}_{sub}")),
        _ => labels::math(&letter.to_lowercase()),
    }
}

// ---------------------------------------------------------------- the Doc interface

impl Doc for Circuit {
    fn items_at(&self, p: Pt) -> Vec<ItemRef> {
        let mut parts: Vec<(f64, ItemRef)> = vec![];
        for (i, e) in self.elements.iter().enumerate() {
            let d = match (e.from, e.to) {
                (Some(a), Some(b)) => seg_dist(p, a, b),
                _ => match bbox(self, ItemRef::Part(i)) {
                    Some(b) if inside(p, b) => 0.1,
                    _ => f64::MAX,
                },
            };
            if d < 0.4 {
                parts.push((d, ItemRef::Part(i)));
            }
        }
        let mut wires: Vec<(f64, ItemRef)> = vec![];
        for (i, w) in self.wires.iter().enumerate() {
            let d = wire_points(self, w).windows(2).map(|s| seg_dist(p, s[0], s[1])).fold(f64::MAX, f64::min);
            if d < 0.25 {
                wires.push((d, ItemRef::Wire(i)));
            }
        }
        let notes: Vec<(f64, ItemRef)> = (0..self.annotations.len())
            .filter_map(|i| match voltage_arc(self, i) {
                // A voltage arrow is hit on its arc, wherever it was moved to.
                Some(arc) => Some(path_dist(p, &arc)).filter(|d| *d < 0.3).map(|d| (d, ItemRef::Note(i))),
                None => bbox(self, ItemRef::Note(i)).filter(|b| inside(p, *b)).map(|_| (0.0, ItemRef::Note(i))),
            })
            .collect();
        let mut out = vec![];
        for mut group in [parts, wires, notes] {
            group.sort_by(|a, b| a.0.total_cmp(&b.0));
            out.extend(group.into_iter().map(|(_, it)| it));
        }
        out
    }

    fn tab_order(&self, _cursor: Pt) -> Vec<ItemRef> {
        (0..self.elements.len()).map(ItemRef::Part).collect()
    }

    fn tab_help(&self, _cursor: Pt) -> Option<String> {
        (!self.elements.is_empty()).then(|| "select the next part".into())
    }

    fn focus(&self, item: ItemRef) -> Option<Pt> {
        match item {
            ItemRef::Part(i) => self.elements.get(i).and_then(|e| e.at.or(e.from)),
            _ => None,
        }
    }

    fn describe(&self, item: ItemRef) -> String {
        match item {
            ItemRef::Part(i) => {
                let e = &self.elements[i];
                let name = parts::part(&e.kind).map(|p| p.name.to_lowercase()).unwrap_or(e.kind.clone());
                // Sources carry their name on the voltage arrow.
                let label = match (&e.label, &e.u) {
                    (l, Some(u)) if l.is_empty() => u.content(),
                    (l, _) if l.is_empty() => &e.id,
                    (l, _) => l,
                };
                format!("{name} {label}")
            }
            ItemRef::Wire(_) => "wire".into(),
            ItemRef::Note(i) => match &self.annotations[i] {
                Annotation::Text { .. } => "text",
                Annotation::Voltage { .. } => "voltage arrow",
                Annotation::Callout { .. } => "callout",
            }
            .into(),
            _ => String::new(),
        }
    }

    fn details(&self, item: ItemRef) -> Option<String> {
        match item {
            ItemRef::Part(i) => {
                let pins: Vec<String> =
                    parts::pins(&self.elements[i]).into_iter().map(|(r, _)| r.split_once('.').map(|(_, p)| p.to_string()).unwrap_or(r)).collect();
                Some(format!("pins: {}", pins.join(", ")))
            }
            ItemRef::Wire(i) => Some(format!("{} points", self.wires[i].points.len())),
            _ => None,
        }
    }

    fn outline(&self, item: ItemRef) -> Option<Outline> {
        match item {
            ItemRef::Wire(i) => Some(Outline::Path(wire_points(self, self.wires.get(i)?))),
            ItemRef::Note(i) if voltage_arc(self, i).is_some() => voltage_arc(self, i).map(Outline::Path),
            _ => bbox(self, item).map(|(lo, hi)| Outline::Box(lo, hi)),
        }
    }

    fn move_help(&self, items: &[ItemRef]) -> Option<String> {
        match items {
            [] => None,
            [ItemRef::Note(i)] => Some(
                match self.annotations.get(*i)? {
                    Annotation::Text { .. } => "move the text",
                    Annotation::Callout { .. } => "move the callout's text (the arrow follows)",
                    Annotation::Voltage { .. } => "k / j: more / less bulge · l / h: further from / closer to the two points",
                }
                .into(),
            ),
            _ => Some("move (wires follow)".into()),
        }
    }

    fn move_by(&mut self, items: &[ItemRef], d: Pt) {
        move_items(self, items, d);
    }

    fn delete_help(&self, items: &[ItemRef]) -> Option<String> {
        match items.len() {
            0 => None,
            1 => Some("delete it".into()),
            n => Some(format!("delete all {n}")),
        }
    }

    fn delete(&mut self, items: &[ItemRef]) {
        let mut items = items.to_vec();
        items.sort();
        for it in items.into_iter().rev() {
            match it {
                ItemRef::Part(i) if i < self.elements.len() => {
                    self.elements.remove(i);
                }
                ItemRef::Wire(i) if i < self.wires.len() => {
                    self.wires.remove(i);
                }
                ItemRef::Note(i) if i < self.annotations.len() => {
                    self.annotations.remove(i);
                }
                _ => {}
            }
        }
    }

    fn text(&self, r: TextRef) -> Option<String> {
        match (r.item, r.field) {
            (ItemRef::Part(i), Field::Label) => self.elements.get(i).map(|e| e.label.clone()),
            (ItemRef::Part(i), Field::Voltage) => self.elements.get(i).filter(|e| is_two_terminal(e)).map(|e| deco_text(&e.u)),
            (ItemRef::Part(i), Field::Current) => self.elements.get(i).filter(|e| is_two_terminal(e)).map(|e| deco_text(&e.i)),
            // A wire's text is its current arrow.
            (ItemRef::Wire(i), Field::Label | Field::Current) => self.wires.get(i).map(|w| deco_text(&w.i)),
            (ItemRef::Note(i), Field::Label) => self.annotations.get(i).map(|a| match a {
                Annotation::Text { content, .. } | Annotation::Voltage { content, .. } | Annotation::Callout { content, .. } => content.clone(),
            }),
            _ => None,
        }
    }

    fn set_text(&mut self, r: TextRef, text: &str) {
        match (r.item, r.field) {
            (ItemRef::Part(i), Field::Label) => {
                if let Some(e) = self.elements.get_mut(i) {
                    e.label = text.into();
                }
            }
            (ItemRef::Part(i), Field::Voltage) => {
                if let Some(e) = self.elements.get_mut(i) {
                    e.u = deco_with(&e.u, text);
                }
            }
            (ItemRef::Part(i), Field::Current) => {
                if let Some(e) = self.elements.get_mut(i) {
                    e.i = deco_with(&e.i, text);
                }
            }
            (ItemRef::Wire(i), Field::Label | Field::Current) => {
                if let Some(w) = self.wires.get_mut(i) {
                    w.i = deco_with(&w.i, text);
                }
            }
            (ItemRef::Note(i), Field::Label) => {
                if let Some(Annotation::Text { content, .. } | Annotation::Voltage { content, .. } | Annotation::Callout { content, .. }) =
                    self.annotations.get_mut(i)
                {
                    *content = text.into();
                }
            }
            _ => {}
        }
    }

    fn turn_help(&self, items: &[ItemRef]) -> Option<String> {
        match items {
            [ItemRef::Part(i)] => {
                Some(if is_two_terminal(&self.elements[*i]) { "turn it about its start (ccw / cw)" } else { "turn it (ccw / cw)" }.into())
            }
            _ if items.iter().any(|it| matches!(it, ItemRef::Part(_) | ItemRef::Wire(_))) => Some("turn them about the cursor (ccw / cw)".into()),
            _ => None,
        }
    }

    fn turn(&mut self, items: &[ItemRef], pivot: Pt, ccw: bool) -> Option<Turned> {
        let deg = if ccw { 90 } else { 270 };
        let turn = |p: Pt, o: Pt| o + (p - o).rot90(deg);
        if let [ItemRef::Part(i)] = items {
            let e = &mut self.elements[*i];
            if let (Some(a), Some(b)) = (e.from, e.to) {
                let end = turn(b, a);
                e.to = Some(end);
                return Some(Turned { old_end: b, new_end: end, dir: (end - a).scale(1.0 / a.dist(end)) });
            }
            e.rot = (e.rot + deg).rem_euclid(360);
            return None;
        }
        for it in items {
            match *it {
                ItemRef::Part(i) => {
                    let e = &mut self.elements[i];
                    for p in [&mut e.from, &mut e.to, &mut e.at].into_iter().flatten() {
                        *p = turn(*p, pivot);
                    }
                    if e.at.is_some() {
                        e.rot = (e.rot + deg).rem_euclid(360);
                    }
                }
                ItemRef::Wire(i) => {
                    for p in &mut self.wires[i].points {
                        if let WirePt::At(q) = p {
                            *q = turn(*q, pivot);
                        }
                    }
                }
                _ => {}
            }
        }
        None
    }

    fn flip_help(&self, items: &[ItemRef]) -> Option<String> {
        let parts: Vec<&Element> = items.iter().filter_map(|it| if let ItemRef::Part(i) = it { self.elements.get(*i) } else { None }).collect();
        let arrows =
            items.iter().filter(|it| matches!(it, ItemRef::Note(i) if matches!(self.annotations.get(*i), Some(Annotation::Voltage { .. })))).count();
        match parts.as_slice() {
            [] if arrows > 0 => Some("reverse the arrow".into()),
            [] => None,
            _ if arrows > 0 => Some("mirror / reverse each".into()),
            [e] if is_two_terminal(e) => Some("reverse its direction".into()),
            [e] if e.kind == "opamp" => Some("swap + and −".into()),
            [e] if e.kind == "node" && open_dot(e) => Some("make it a filled junction dot".into()),
            [e] if e.kind == "node" => Some("make it an open circle (line end)".into()),
            [_] => Some("mirror it".into()),
            _ => Some("mirror / reverse each".into()),
        }
    }

    fn flip(&mut self, items: &[ItemRef]) {
        for it in items {
            if let ItemRef::Note(i) = *it
                && let Some(Annotation::Voltage { invert, .. }) = self.annotations.get_mut(i)
            {
                *invert = !*invert;
            }
            let ItemRef::Part(i) = *it else { continue };
            let e = &mut self.elements[i];
            if let (Some(a), Some(b)) = (e.from, e.to) {
                e.from = Some(b);
                e.to = Some(a);
            } else if e.kind == "node" {
                // A dot is a filled junction or an open circle (line end).
                if open_dot(e) {
                    e.extra.remove("open");
                } else {
                    e.extra.insert("open".into(), serde_json::Value::Bool(true));
                }
            } else {
                e.flip = !e.flip;
            }
        }
    }

    fn move_step(&self, fine: bool) -> f64 {
        if fine { 0.5 } else { 1.0 }
    }

    fn snap(&self, p: Pt, fine: bool) -> Pt {
        let s = self.move_step(fine);
        Pt((p.0 / s).round() * s, (p.1 / s).round() * s)
    }

    fn click_point(&self, p: Pt, fine: bool) -> Pt {
        pin_near(self, p, 0.36).map(|(_, q)| q).unwrap_or_else(|| self.snap(p, fine))
    }

    fn menu(&self) -> Menu {
        Menu::for_flavor(&self.flavor)
    }

    fn place(&mut self, kind: &str, at: Pt, how: &PlaceCtx) -> Result<Placed, String> {
        let i = new_part(self, kind, at, how.dir, how.rot);
        let e = &self.elements[i];
        let (to, ends): (Option<Pt>, Vec<Pt>) = (e.to, [e.from, e.to, e.at].into_iter().flatten().collect());
        add_junctions(self, &ends);
        let item = ItemRef::Part(i);
        // Terminals and blocks exist for their label.
        let ask = matches!(kind, "terminal" | "block").then(|| TextRef::label(item));
        let message = match kind {
            "block" => "block: + / - height · > / < width · ] / [ right pins · } / { left pins".into(),
            _ => format!("{} placed · r turns it · c label · . places another", self.part_name(kind)),
        };
        Ok(Placed { item, cursor: to.unwrap_or(at), ask, chain: None, message })
    }

    fn place_turn_help(&self, kind: &str) -> Option<String> {
        let two = parts::part(kind).is_some_and(|p| p.shape == Shape::TwoTerminal);
        Some(if two { "turn the direction (ccw / cw)" } else { "turn it (ccw / cw)" }.into())
    }

    fn part_name(&self, kind: &str) -> String {
        parts::part(kind).map(|p| p.name.to_lowercase()).unwrap_or(kind.to_string())
    }

    fn is_empty(&self) -> bool {
        self.elements.is_empty() && self.wires.is_empty() && self.annotations.is_empty()
    }
}

// ---------------------------------------------------------------- what only circuits have

fn circuit(app: &App) -> &Circuit {
    match &app.fig {
        Figure::Circuit(c) => c,
        _ => unreachable!("circuit command on another kind"),
    }
}

fn circuit_mut(app: &mut App) -> &mut Circuit {
    match &mut app.fig {
        Figure::Circuit(c) => c,
        _ => unreachable!("circuit command on another kind"),
    }
}

/// The cursor, or the pin it is close to (wires and arrows snap to pins).
fn snapped(app: &App) -> (Pt, Option<String>) {
    match pin_near(circuit(app), app.cursor, 0.36) {
        Some((r, p)) => (p, Some(r)),
        None => (app.cursor, None),
    }
}

fn direction_name(d: Pt) -> &'static str {
    if d.0 > 0.5 {
        "right"
    } else if d.0 < -0.5 {
        "left"
    } else if d.1 > 0.5 {
        "up"
    } else {
        "down"
    }
}

/// The side panel's note in normal mode with nothing selected.
pub fn note(app: &App) -> String {
    format!("next two-terminal part points {}", direction_name(app.dir))
}

/// The targeted parts, by index.
fn target_parts(app: &App) -> Vec<usize> {
    app.targets().into_iter().filter_map(|it| if let ItemRef::Part(i) = it { Some(i) } else { None }).collect()
}

fn single_target_part(app: &App) -> Option<&Element> {
    match app.targets().as_slice() {
        [ItemRef::Part(i)] => circuit(app).elements.get(*i),
        _ => None,
    }
}

/// Changes a labeled block's size or pin counts.
fn adjust_block(e: &mut Element, dw: f64, dh: f64, din: i32, dout: i32) {
    let (w, h, nin, nout) = parts::block_shape(e);
    let (w, h) = ((w + dw).max(1.0), (h + dh).max(1.0));
    e.extra.insert("size".into(), serde_json::json!([w, h]));
    e.extra.insert("inputs".into(), serde_json::json!((nin as i32 + din).clamp(0, 12)));
    e.extra.insert("outputs".into(), serde_json::json!((nout as i32 + dout).clamp(0, 12)));
}

fn length_help(app: &App) -> Option<String> {
    let c = circuit(app);
    let parts = target_parts(app);
    let blocks = parts.iter().filter(|&&i| c.elements[i].kind == "block").count();
    let twos = parts.iter().filter(|&&i| is_two_terminal(&c.elements[i])).count();
    match (twos, blocks) {
        (0, 0) => None,
        (_, 0) => Some("longer / shorter".into()),
        (0, 1) => Some(format!("taller / lower (now {})", parts::block_shape(single_target_part(app)?).1)),
        _ => Some("longer / shorter, taller / lower".into()),
    }
}

fn length_run(app: &mut App, k: K) {
    let delta = if k == K::Char('+') { app.move_step() } else { -app.move_step() };
    let items = target_parts(app);
    let old_end = single_target_part(app).and_then(|e| e.to);
    app.checkpoint();
    let c = circuit_mut(app);
    for i in items {
        let e = &mut c.elements[i];
        if let (Some(a), Some(b)) = (e.from, e.to) {
            let len = a.dist(b);
            if len + delta >= 1.0 {
                e.to = Some(a + (b - a).scale((len + delta) / len));
            }
        } else if e.kind == "block" {
            adjust_block(e, 0.0, delta, 0, 0);
        }
    }
    // Keep chaining from the end of a part the cursor sits on.
    let new_end = single_target_part(app).and_then(|e| e.to);
    if let (Some(old), Some(new)) = (old_end, new_end)
        && same(old, app.cursor)
    {
        app.cursor = new;
    }
}

fn block_value(app: &App, pick: fn((f64, f64, u32, u32)) -> String) -> Option<String> {
    let e = single_target_part(app).filter(|e| e.kind == "block")?;
    Some(pick(parts::block_shape(e)))
}

fn block_run(app: &mut App, dw: f64, din: i32, dout: i32) {
    let items = target_parts(app);
    app.checkpoint();
    let c = circuit_mut(app);
    for i in items {
        if c.elements[i].kind == "block" {
            adjust_block(&mut c.elements[i], dw, 0.0, din, dout);
        }
    }
}

fn copy(app: &mut App) {
    let parts: Vec<Element> = target_parts(app).into_iter().map(|i| circuit(app).elements[i].clone()).collect();
    app.message = format!("copied {}", parts.len());
    app.clipboard = parts;
}

fn paste(app: &mut App) {
    let anchor = app.clipboard[0].at.or(app.clipboard[0].from).unwrap_or_default();
    let d = app.cursor - anchor;
    let clip = app.clipboard.clone();
    app.checkpoint();
    let c = circuit_mut(app);
    let mut new = vec![];
    for mut e in clip {
        e.id = next_id(c, &e.kind);
        if let Some(p) = parts::part(&e.kind).filter(|p| !p.prefix.is_empty() && !e.label.is_empty()) {
            e.label = next_label(c, p.prefix);
        }
        for p in [&mut e.from, &mut e.to, &mut e.at].into_iter().flatten() {
            *p += d;
        }
        c.elements.push(e);
        new.push(ItemRef::Part(c.elements.len() - 1));
    }
    app.sel = new;
}

fn start_wire(app: &mut App) {
    let (p, _) = snapped(app);
    app.cursor = p;
    app.mode = Mode::Wire { points: vec![p] };
}

fn finish_wire(app: &mut App, points: Vec<Pt>) {
    app.mode = Mode::Normal;
    if points.len() < 2 {
        app.message = "wire cancelled".into();
        return;
    }
    app.checkpoint();
    let c = circuit_mut(app);
    let ends = [points[0], *points.last().unwrap()];
    c.wires.push(Wire { points: points.into_iter().map(WirePt::At).collect(), ..Default::default() });
    simplify_wires(c);
    add_junctions(c, &ends);
    app.message = "wire added".into();
}

/// Enter while drawing a wire: a bend, or the end on a pin, on a wire, or when repeated.
fn wire_enter(app: &mut App) {
    let Mode::Wire { points } = &app.mode else { return };
    let mut points = points.clone();
    let (p, pin) = snapped(app);
    let last = *points.last().unwrap();
    if same(p, last) {
        return finish_wire(app, points);
    }
    let c = circuit(app);
    let on_wire = c.wires.iter().any(|w| wire_points(c, w).windows(2).any(|s| seg_dist(p, s[0], s[1]) < 1e-6));
    // Arrive at a pin from the side it faces.
    let vertical_first = match &pin {
        Some(r) => {
            let el = c.elements.iter().find(|e| r == &e.id || r.starts_with(&format!("{}.", e.id)));
            match el.and_then(|e| e.at.map(|at| p - at)) {
                Some(off) if off.0.abs() > off.1.abs() + EPS => true,
                Some(off) if off.1.abs() > off.0.abs() + EPS => false,
                _ => app.vertical_first,
            }
        }
        None => app.vertical_first,
    };
    points.extend(route(last, p, vertical_first));
    if pin.is_some() || on_wire {
        finish_wire(app, points);
    } else {
        app.mode = Mode::Wire { points };
    }
}

fn voltage_enter(app: &mut App) {
    let Mode::Voltage { from } = app.mode else { return };
    let (to, _) = snapped(app);
    if same(from, to) {
        app.message = "pick a second point".into();
        return;
    }
    let target = |p: Pt, c: &Circuit| match pin_near(c, p, 1e-3) {
        Some((r, _)) => Target::Anchor(r),
        None => Target::At(p),
    };
    app.mode = Mode::Normal;
    app.checkpoint();
    let c = circuit_mut(app);
    let (from, to) = (target(from, c), target(to, c));
    c.annotations.push(Annotation::Voltage { from, to, content: labels::math("U"), invert: false, bend: None, offset: None });
    let i = c.annotations.len() - 1;
    app.start_insert(InsertTarget::Text(TextRef::label(ItemRef::Note(i))));
}

/// The annotations of the `a` menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Note {
    Voltage,
    Current,
    Text,
    Callout,
}

pub fn annotate(app: &mut App, note: Note) {
    let item = app.targets().into_iter().next();
    // On a node (a pin) with nothing selected, a voltage arrow goes from there to a
    // second point, also where the node is the end of a part.
    let from_node = note == Note::Voltage && app.sel.is_empty() && pin_near(circuit(app), app.cursor, 0.36).is_some();
    match note {
        Note::Voltage | Note::Current => {
            let field = if note == Note::Voltage { Field::Voltage } else { Field::Current };
            match item {
                Some(ItemRef::Part(i)) if is_two_terminal(&circuit(app).elements[i]) && !from_node => {
                    let e = &circuit(app).elements[i];
                    if (if note == Note::Voltage { &e.u } else { &e.i }).is_none() {
                        let default = deco_default(&e.label, if note == Note::Voltage { "U" } else { "I" });
                        app.checkpoint();
                        doc_mut(&mut app.fig).set_text(TextRef { item: ItemRef::Part(i), field }, &default);
                    }
                    app.start_insert(InsertTarget::Text(TextRef { item: ItemRef::Part(i), field }));
                }
                Some(ItemRef::Wire(i)) if note == Note::Current => {
                    if circuit(app).wires[i].i.is_none() {
                        app.checkpoint();
                        circuit_mut(app).wires[i].i = Some(Deco::Text(labels::math("I")));
                    }
                    app.start_insert(InsertTarget::Text(TextRef::label(ItemRef::Wire(i))));
                }
                _ if note == Note::Voltage => {
                    let (p, _) = snapped(app);
                    app.mode = Mode::Voltage { from: p };
                    app.message = "voltage arrow: move to the second point, Enter".into();
                }
                _ => app.message = "put the cursor on a part or wire for a current arrow".into(),
            }
        }
        Note::Text => {
            app.checkpoint();
            let at = app.cursor;
            let c = circuit_mut(app);
            c.annotations.push(Annotation::Text { at, content: "Text".into(), tone: None });
            let i = c.annotations.len() - 1;
            app.start_insert(InsertTarget::Text(TextRef::label(ItemRef::Note(i))));
        }
        Note::Callout => {
            let (p, pin) = snapped(app);
            let to = match pin {
                Some(r) => Target::Anchor(r),
                None => Target::At(p),
            };
            app.checkpoint();
            let c = circuit_mut(app);
            c.annotations.push(Annotation::Callout { to, rel: Pt(1.0, 1.0), content: "Text".into(), tone: None });
            let i = c.annotations.len() - 1;
            app.sel = vec![ItemRef::Note(i)];
            app.start_insert(InsertTarget::Text(TextRef::label(ItemRef::Note(i))));
        }
    }
}

/// Keys that only circuits have, in normal mode.
pub static NORMAL: &[Command] = &[
    Command { keys: &[K::Char('w')], shown: "w", group: "add", help: |_| Some("draw a wire from the cursor".into()), run: |app, _| start_wire(app) },
    Command {
        keys: &[K::Char('a')],
        shown: "a",
        group: "add",
        help: |_| Some("annotate: voltage, current, dot, terminal, text, callout".into()),
        run: |app, _| app.open_menu(Menu::Annotate),
    },
    Command {
        keys: &[K::Char('r'), K::Char('R')],
        shown: "r / R",
        group: "select & navigate",
        help: |app| app.sel.is_empty().then(|| format!("turn the direction of the next part (now {})", direction_name(app.dir))),
        run: |app, k| {
            app.dir = app.dir.rot90(if k == K::Char('r') { 90 } else { 270 });
            app.message = note(app);
        },
    },
    Command {
        keys: &[K::Char('g')],
        shown: "g",
        group: "select & navigate",
        help: |app| Some(if app.fine { "back to whole grid steps".into() } else { "half grid steps".into() }),
        run: |app, _| {
            app.fine = !app.fine;
            app.message = format!("grid {}", app.move_step());
        },
    },
    Command { keys: &[K::Char('+'), K::Char('-')], shown: "+ / -", group: "edit", help: length_help, run: length_run },
    Command {
        keys: &[K::Char('>'), K::Char('<')],
        shown: "> / <",
        group: "edit",
        help: |app| block_value(app, |(w, ..)| format!("wider / narrower (now {w})")),
        run: |app, k| block_run(app, if k == K::Char('>') { 1.0 } else { -1.0 }, 0, 0),
    },
    Command {
        keys: &[K::Char(']'), K::Char('[')],
        shown: "] / [",
        group: "edit",
        help: |app| block_value(app, |(.., n)| format!("right pins ± 1 (now {n})")),
        run: |app, k| block_run(app, 0.0, 0, if k == K::Char(']') { 1 } else { -1 }),
    },
    Command {
        keys: &[K::Char('}'), K::Char('{')],
        shown: "} / {",
        group: "edit",
        help: |app| block_value(app, |(_, _, n, _)| format!("left pins ± 1 (now {n})")),
        run: |app, k| block_run(app, 0.0, if k == K::Char('}') { 1 } else { -1 }, 0),
    },
    Command {
        keys: &[K::Char('y')],
        shown: "y",
        group: "edit",
        help: |app| (!target_parts(app).is_empty()).then(|| "copy the parts".into()),
        run: |app, _| copy(app),
    },
    Command {
        keys: &[K::Char('p')],
        shown: "p",
        group: "edit",
        help: |app| (!app.clipboard.is_empty()).then(|| format!("paste {} part(s) at the cursor", app.clipboard.len())),
        run: |app, _| paste(app),
    },
];

/// Keys while drawing a wire.
pub static WIRE: &[Command] = &[
    Command {
        keys: &[K::Char('o')],
        shown: "o",
        group: "route",
        help: |app| Some(if app.vertical_first { "corner: horizontal first" } else { "corner: vertical first" }.into()),
        run: |app, _| app.vertical_first = !app.vertical_first,
    },
    Command {
        keys: &[K::Enter],
        shown: "Enter",
        group: "points",
        help: |_| Some("bend here; on a pin or wire, or twice, the wire ends".into()),
        run: |app, _| wire_enter(app),
    },
    Command {
        keys: &[K::Backspace],
        shown: "Backspace",
        group: "points",
        help: |app| matches!(&app.mode, Mode::Wire { points } if points.len() > 1).then(|| "take back the last point".into()),
        run: |app, _| {
            if let Mode::Wire { points } = &mut app.mode {
                points.pop();
            }
        },
    },
    Command {
        keys: &[K::Esc],
        shown: "Esc",
        group: "points",
        help: |_| Some("end the wire here".into()),
        run: |app, _| {
            if let Mode::Wire { points } = std::mem::replace(&mut app.mode, Mode::Normal) {
                finish_wire(app, points);
            }
        },
    },
];

/// Keys while picking the second point of a voltage arrow.
pub static VOLTAGE: &[Command] = &[
    Command {
        keys: &[K::Enter],
        shown: "Enter",
        group: "",
        help: |_| Some("set the second point, then type the label".into()),
        run: |app, _| voltage_enter(app),
    },
    Command { keys: &[K::Esc], shown: "Esc", group: "", help: |_| Some("cancel".into()), run: |app, _| app.mode = Mode::Normal },
];

/// What the overlay shows besides selection and cursor.
pub fn marks(app: &App) -> Vec<Mark> {
    let c = circuit(app);
    let mut out: Vec<Mark> = all_pins(c).into_iter().map(|(_, p)| Mark::Pin(p)).collect();
    if let Some((_, p)) = pin_near(c, app.cursor, 0.36) {
        out.push(Mark::HotPin(p));
    }
    match &app.mode {
        Mode::Wire { points } => {
            let (end, _) = snapped(app);
            let last = *points.last().unwrap();
            out.push(Mark::Path(points.clone(), Style::Accent));
            let mut next = vec![last];
            next.extend(route(last, end, app.vertical_first));
            out.push(Mark::Path(next, Style::Preview));
        }
        Mode::Voltage { from } => out.push(Mark::Path(vec![*from, snapped(app).0], Style::Accent)),
        Mode::Normal if app.sel.is_empty() => out.push(Mark::Arrow(app.cursor, app.cursor + app.dir.scale(0.6))),
        _ => {}
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Circuit {
        let mut c = Circuit::default();
        new_part(&mut c, "resistor", Pt(0.0, 0.0), Pt(1.0, 0.0), 0);
        new_part(&mut c, "capacitor", Pt(4.0, 0.0), Pt(0.0, -1.0), 0);
        c.wires.push(Wire { points: vec![WirePt::At(Pt(2.0, 0.0)), WirePt::At(Pt(4.0, 0.0))], ..Default::default() });
        c
    }

    #[test]
    fn placing_numbers_labels_as_formulas() {
        let mut c = sample();
        new_part(&mut c, "resistor", Pt(0.0, 3.0), Pt(1.0, 0.0), 0);
        assert_eq!(c.elements[2].label, "$R_2$");
        assert_eq!(c.elements[2].id, "r2");
        assert_eq!(c.elements[1].to, Some(Pt(4.0, -2.0)));
        // Older files without dollars still count.
        c.elements[0].label = "R_7".into();
        assert_eq!(next_label(&c, "R"), "$R_8$");
        assert_eq!(deco_default("$R_1$", "U"), "$U_1$");
        assert_eq!(deco_default("Last", "I"), "$i$");
    }

    #[test]
    fn moving_a_part_keeps_wires_orthogonal() {
        let mut c = sample();
        c.move_by(&[ItemRef::Part(1)], Pt(0.0, -1.0));
        let pts = wire_points(&c, &c.wires[0]);
        assert_eq!(pts.first(), Some(&Pt(2.0, 0.0)));
        assert_eq!(pts.last(), Some(&Pt(4.0, -1.0)));
        for s in pts.windows(2) {
            assert!((s[0].0 - s[1].0).abs() < EPS || (s[0].1 - s[1].1).abs() < EPS, "diagonal segment {s:?}");
        }
    }

    #[test]
    fn turn_two_terminal_about_start() {
        let mut c = sample();
        let t = c.turn(&[ItemRef::Part(0)], Pt(0.0, 0.0), true).unwrap();
        assert_eq!(c.elements[0].to, Some(Pt(0.0, 2.0)));
        assert_eq!((t.old_end, t.new_end, t.dir), (Pt(2.0, 0.0), Pt(0.0, 2.0), Pt(0.0, 1.0)));
    }

    #[test]
    fn voltage_arrows_bulge_and_move_out_separately() {
        let mut c = sample();
        // From (0, 0) up to (0, 3), left of the parts: it bulges to the left (-x).
        c.annotations.push(Annotation::Voltage {
            from: Target::At(Pt(0.0, 0.0)),
            to: Target::At(Pt(0.0, 3.0)),
            content: "$U$".into(),
            invert: false,
            bend: None,
            offset: None,
        });
        let shape = |c: &Circuit| match &c.annotations[0] {
            Annotation::Voltage { bend, offset, .. } => (*bend, *offset),
            _ => unreachable!(),
        };
        c.move_by(&[ItemRef::Note(0)], Pt(0.0, 1.0));
        assert_eq!(shape(&c), (Some(0.15), None), "up: more bulge, nothing else");
        c.move_by(&[ItemRef::Note(0)], Pt(2.0, 0.0));
        assert_eq!(shape(&c), (Some(0.15), Some(0.5)), "right: further out");
        // It is found on its arc, out at the left, and no longer on the line between.
        assert!(c.items_at(Pt(-0.8, 1.5)).contains(&ItemRef::Note(0)));
        assert!(!c.items_at(Pt(0.0, 1.5)).contains(&ItemRef::Note(0)));
        c.move_by(&[ItemRef::Note(0)], Pt(-3.0, -2.0));
        assert_eq!(shape(&c), (Some(0.05), Some(-0.25)), "down and left: back in, past the line");
        assert!(Figure::Circuit(c).to_json().contains("\"offset\": -0.25"));
    }

    #[test]
    fn junction_dot_on_t() {
        let mut c = sample();
        c.wires.push(Wire { points: vec![WirePt::At(Pt(3.0, 0.0)), WirePt::At(Pt(3.0, 2.0))], ..Default::default() });
        add_junctions(&mut c, &[Pt(3.0, 0.0)]);
        assert!(c.elements.iter().any(|e| e.kind == "node" && e.at == Some(Pt(3.0, 0.0))));
    }

    #[test]
    fn clicks_land_on_pins_off_the_grid() {
        let mut c = Circuit::default();
        new_part(&mut c, "land", Pt(0.0, 0.0), Pt(1.0, 0.0), 0);
        let pin = parts::pins(&c.elements[0])[0].1;
        assert!(pin.dist(Pt(-0.475, 0.225)) < 1e-9);
        assert_eq!(c.click_point(Pt(-0.4, 0.3), false), pin);
        assert_eq!(c.click_point(Pt(3.2, 0.9), false), Pt(3.0, 1.0), "elsewhere the grid");
        assert_eq!(c.snap(Pt(-0.4, 0.3), false), Pt(0.0, 0.0), "dragging stays on the grid");
    }

    #[test]
    fn items_at_prefers_parts() {
        let c = sample();
        assert_eq!(c.items_at(Pt(1.0, 0.1)).first(), Some(&ItemRef::Part(0)));
        assert_eq!(c.items_at(Pt(3.0, 0.05)), vec![ItemRef::Wire(0)]);
        assert!(c.items_at(Pt(10.0, 10.0)).is_empty());
    }

    #[test]
    fn texts_of_parts_wires_and_arrows() {
        let mut c = sample();
        let u = TextRef { item: ItemRef::Part(0), field: Field::Voltage };
        assert_eq!(c.text(u).as_deref(), Some(""));
        c.set_text(u, "$U_1$");
        assert_eq!(c.elements[0].u, Some(Deco::Text("$U_1$".into())));
        c.set_text(u, "");
        assert_eq!(c.elements[0].u, None, "an empty text removes the arrow");
        c.set_text(TextRef::label(ItemRef::Wire(0)), "$I$");
        assert_eq!(c.wires[0].i, Some(Deco::Text("$I$".into())));
    }
}
