//! Magnetic figures behind [`Doc`], plus what only they have: turns, lanes and gap
//! widths, callouts.
//!
//! Items are attached to the core, so moving them changes parameters (position along a
//! leg, the core size) rather than free coordinates. The geometry below mirrors
//! `core-legs` / `leg-point` in typst/lecfig/render-magnetic.typ.

use lecfig_core::labels;
use lecfig_core::model::*;
use serde_json::Map;

use super::app::{App, InsertTarget};
use super::commands::{Command, K};
use super::doc::*;
use super::menu::Menu;
use super::view::Mark;

/// The side panel's note in normal mode with nothing selected.
pub const NOTE: &str = "items sit on the core; editing changes their parameters";

/// Moving goes in quarter centimetres; one such step is one "nudge" below.
const STEP: f64 = 0.25;

struct Leg {
    c: Pt,
    e: Pt,
    n: Pt,
    half: f64,
    len: f64,
}

const LEGS: [&str; 4] = ["left", "right", "top", "bottom"];

fn leg(core: &Core, name: &str) -> Leg {
    let (w, h, a, b) = (core.size.0, core.size.1, core.leg, core.yoke);
    match name {
        "left" => Leg { c: Pt(-w / 2.0 + a / 2.0, 0.0), e: Pt(0.0, 1.0), n: Pt(-1.0, 0.0), half: a / 2.0, len: h - 2.0 * b },
        "right" => Leg { c: Pt(w / 2.0 - a / 2.0, 0.0), e: Pt(0.0, 1.0), n: Pt(1.0, 0.0), half: a / 2.0, len: h - 2.0 * b },
        "top" => Leg { c: Pt(0.0, h / 2.0 - b / 2.0), e: Pt(1.0, 0.0), n: Pt(0.0, 1.0), half: b / 2.0, len: w - 2.0 * a },
        _ => Leg { c: Pt(0.0, -h / 2.0 + b / 2.0), e: Pt(1.0, 0.0), n: Pt(0.0, -1.0), half: b / 2.0, len: w - 2.0 * a },
    }
}

fn leg_point(l: &Leg, pos: f64, lane: f64) -> Pt {
    l.c + l.e.scale((pos - 0.5) * l.len) + l.n.scale(lane * l.half)
}

fn default_span(l: &Leg) -> (f64, f64) {
    if l.e.1 > 0.5 { (0.85, 0.15) } else { (0.15, 0.85) }
}

fn target_pos(m: &Magnetic, t: &Target) -> Pt {
    match t {
        Target::At(p) => *p,
        Target::Core(cp) => {
            let lane = match &cp.flux {
                Some(f) => m.fluxes.iter().find(|x| &x.id == f).map(|x| x.lane).unwrap_or(0.0),
                None => cp.lane.unwrap_or(0.0),
            };
            leg_point(&leg(&m.core, &cp.leg), cp.pos, lane)
        }
        Target::Anchor(a) => {
            let (id, anchor) = a.split_once('.').unwrap_or((a.as_str(), ""));
            if let Some(w) = m.windings.iter().find(|w| w.id == id) {
                let l = leg(&m.core, &w.leg);
                let (s0, s1) = w.span.map(|s| (s.0, s.1)).unwrap_or(default_span(&l));
                let pos = if anchor.ends_with('1') { s0 } else { s1 };
                return leg_point(&l, pos, 1.0) + l.n.scale(0.55);
            }
            if let Some(s) = m.sections.iter().find(|s| s.id == id) {
                return leg_point(&leg(&m.core, &s.leg), s.pos, 0.0) + Pt(0.0, 0.1);
            }
            Pt(0.0, 0.0)
        }
    }
}

fn all_items(m: &Magnetic) -> Vec<ItemRef> {
    let mut v = vec![ItemRef::Core];
    v.extend((0..m.windings.len()).map(ItemRef::Winding));
    v.extend((0..m.fluxes.len()).map(ItemRef::Flux));
    v.extend((0..m.sections.len()).map(ItemRef::Section));
    v.extend((0..m.core.gaps.len()).map(ItemRef::Gap));
    v.extend((0..m.annotations.len()).map(ItemRef::Note));
    v
}

/// Where an item is drawn (for selection and hit-testing).
fn position(m: &Magnetic, it: ItemRef) -> Option<Pt> {
    Some(match it {
        ItemRef::Core => Pt(0.0, m.core.size.1 / 2.0),
        ItemRef::Winding(i) => {
            let w = m.windings.get(i)?;
            let l = leg(&m.core, &w.leg);
            let (s0, s1) = w.span.map(|s| (s.0, s.1)).unwrap_or(default_span(&l));
            leg_point(&l, (s0 + s1) / 2.0, 1.0) + l.n.scale(0.35)
        }
        ItemRef::Flux(i) => {
            let f = m.fluxes.get(i)?;
            if f.path == "loop" {
                let a = f.arrows.first().map(|a| (a.leg.as_str(), a.pos)).unwrap_or(("top", 0.5));
                leg_point(&leg(&m.core, a.0), a.1, f.lane)
            } else {
                leg_point(&leg(&m.core, &f.path), 0.5, f.lane)
            }
        }
        ItemRef::Section(i) => {
            let s = m.sections.get(i)?;
            leg_point(&leg(&m.core, &s.leg), s.pos, 0.0)
        }
        ItemRef::Gap(i) => {
            let g = m.core.gaps.get(i)?;
            leg_point(&leg(&m.core, &g.leg), g.pos, 0.0)
        }
        ItemRef::Note(i) => match m.annotations.get(i)? {
            Annotation::Callout { to, rel, .. } => target_pos(m, to) + *rel,
            Annotation::Text { at, .. } => *at,
            Annotation::Voltage { from, .. } => target_pos(m, from),
        },
        _ => return None,
    })
}

/// The first leg without a winding (or gap), in the usual order.
fn free_leg(m: &Magnetic) -> &'static str {
    LEGS.iter().find(|l| !m.windings.iter().any(|w| &w.leg == *l) && !m.core.gaps.iter().any(|g| &g.leg == *l)).copied().unwrap_or("top")
}

/// Applies a move of `d` steps (x right, y up) to an item.
fn nudge(m: &mut Magnetic, it: ItemRef, d: Pt) {
    let along = |l: &Leg| if l.e.1 > 0.5 { d.1 } else { d.0 };
    match it {
        ItemRef::Core => {
            m.core.size = Pt((m.core.size.0 + 0.5 * d.0).max(2.5), (m.core.size.1 + 0.5 * d.1).max(2.0));
        }
        ItemRef::Winding(i) => {
            let l = leg(&m.core, &m.windings[i].leg);
            let (s0, s1) = m.windings[i].span.map(|s| (s.0, s.1)).unwrap_or(default_span(&l));
            let dp = 0.05 * along(&l);
            m.windings[i].span = Some(Pt(s0 + dp, s1 + dp));
        }
        ItemRef::Flux(i) => {
            let f = &mut m.fluxes[i];
            if f.path == "loop" {
                if let Some(a) = f.arrows.first_mut() {
                    let l = leg(&m.core, &a.leg);
                    a.pos += 0.05 * along(&l);
                }
            } else {
                let l = leg(&m.core, &f.path);
                let (a, b) = f.span.map(|s| (s.0, s.1)).unwrap_or((0.15, 0.85));
                let dp = 0.05 * along(&l);
                f.span = Some(Pt(a + dp, b + dp));
            }
        }
        ItemRef::Section(i) => {
            let l = leg(&m.core, &m.sections[i].leg);
            m.sections[i].pos += 0.04 * along(&l);
        }
        ItemRef::Gap(i) => {
            let l = leg(&m.core, &m.core.gaps[i].leg);
            m.core.gaps[i].pos += 0.05 * along(&l);
        }
        ItemRef::Note(i) => {
            if let Annotation::Callout { rel: p, .. } | Annotation::Text { at: p, .. } = &mut m.annotations[i] {
                *p += d.scale(STEP);
            }
        }
        _ => {}
    }
}

fn reverse(s: &mut String) {
    *s = if s == "cw" { "ccw".into() } else { "cw".into() };
}

fn fresh(prefix: &str, taken: &[&String]) -> String {
    (1..).map(|k| format!("{prefix}{k}")).find(|id| taken.iter().all(|t| *t != id)).unwrap()
}

impl Doc for Magnetic {
    fn items_at(&self, p: Pt) -> Vec<ItemRef> {
        let mut near: Vec<(f64, ItemRef)> =
            all_items(self).into_iter().filter_map(|it| Some((position(self, it)?.dist(p), it))).filter(|(d, _)| *d < 0.7).collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        near.into_iter().map(|(_, it)| it).collect()
    }

    fn tab_order(&self, _cursor: Pt) -> Vec<ItemRef> {
        all_items(self)
    }

    fn describe(&self, item: ItemRef) -> String {
        match item {
            ItemRef::Core => "core".into(),
            ItemRef::Winding(i) => format!("winding {}", self.windings[i].label),
            ItemRef::Flux(i) => {
                let f = &self.fluxes[i];
                format!("flux {}", if f.label.is_empty() { &f.id } else { &f.label })
            }
            ItemRef::Section(_) => "cross-section".into(),
            ItemRef::Gap(_) => "air gap".into(),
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
            ItemRef::Winding(i) => {
                let w = &self.windings[i];
                Some(format!("{} leg, sense {}, {} turns", w.leg, w.sense, w.turns))
            }
            ItemRef::Flux(i) => Some(format!("path {}, direction {}", self.fluxes[i].path, self.fluxes[i].dir)),
            _ => None,
        }
    }

    fn outline(&self, item: ItemRef) -> Option<Outline> {
        match item {
            ItemRef::Core => {
                let (w, h) = (self.core.size.0, self.core.size.1);
                Some(Outline::Box(Pt(-w / 2.0, -h / 2.0), Pt(w / 2.0, h / 2.0)))
            }
            _ => position(self, item).map(Outline::Ring),
        }
    }

    fn move_help(&self, items: &[ItemRef]) -> Option<String> {
        Some(
            match items {
                [] => return None,
                [ItemRef::Core] => "resize the core",
                [ItemRef::Flux(_)] => "move the arrow head along the core",
                [ItemRef::Note(_)] => "move the text",
                [_] => "slide along the leg",
                _ => "move them along the core",
            }
            .into(),
        )
    }

    fn move_by(&mut self, items: &[ItemRef], d: Pt) {
        let steps = d.scale(1.0 / STEP);
        for it in items {
            nudge(self, *it, steps);
        }
    }

    fn delete_help(&self, items: &[ItemRef]) -> Option<String> {
        match items.iter().filter(|it| **it != ItemRef::Core).count() {
            0 => None,
            1 => Some("delete it".into()),
            n => Some(format!("delete all {n} (the core stays)")),
        }
    }

    fn delete(&mut self, items: &[ItemRef]) {
        let mut items = items.to_vec();
        items.sort();
        for it in items.into_iter().rev() {
            match it {
                ItemRef::Winding(i) if i < self.windings.len() => {
                    self.windings.remove(i);
                }
                ItemRef::Flux(i) if i < self.fluxes.len() => {
                    self.fluxes.remove(i);
                }
                ItemRef::Section(i) if i < self.sections.len() => {
                    self.sections.remove(i);
                }
                ItemRef::Gap(i) if i < self.core.gaps.len() => {
                    self.core.gaps.remove(i);
                }
                ItemRef::Note(i) if i < self.annotations.len() => {
                    self.annotations.remove(i);
                }
                _ => {}
            }
        }
    }

    fn text(&self, r: TextRef) -> Option<String> {
        if r.field != Field::Label {
            return None;
        }
        match r.item {
            ItemRef::Core => Some(self.core.label.clone()),
            ItemRef::Winding(i) => self.windings.get(i).map(|w| w.label.clone()),
            ItemRef::Flux(i) => self.fluxes.get(i).map(|f| f.label.clone()),
            ItemRef::Note(i) => self.annotations.get(i).map(|a| match a {
                Annotation::Text { content, .. } | Annotation::Voltage { content, .. } | Annotation::Callout { content, .. } => content.clone(),
            }),
            _ => None,
        }
    }

    fn set_text(&mut self, r: TextRef, text: &str) {
        if r.field != Field::Label {
            return;
        }
        let slot = match r.item {
            ItemRef::Core => Some(&mut self.core.label),
            ItemRef::Winding(i) => self.windings.get_mut(i).map(|w| &mut w.label),
            ItemRef::Flux(i) => self.fluxes.get_mut(i).map(|f| &mut f.label),
            ItemRef::Note(i) => self.annotations.get_mut(i).map(|a| match a {
                Annotation::Text { content, .. } | Annotation::Voltage { content, .. } | Annotation::Callout { content, .. } => content,
            }),
            _ => None,
        };
        if let Some(s) = slot {
            *s = text.into();
        }
    }

    fn flip_help(&self, items: &[ItemRef]) -> Option<String> {
        match items {
            [ItemRef::Winding(i)] => Some(format!("reverse the winding sense (now {})", self.windings[*i].sense)),
            [ItemRef::Flux(i)] => Some(format!("reverse the direction (now {})", self.fluxes[*i].dir)),
            _ if items.iter().any(|it| matches!(it, ItemRef::Winding(_) | ItemRef::Flux(_))) => Some("reverse each".into()),
            _ => None,
        }
    }

    fn flip(&mut self, items: &[ItemRef]) {
        for it in items {
            match *it {
                ItemRef::Winding(i) => reverse(&mut self.windings[i].sense),
                ItemRef::Flux(i) => reverse(&mut self.fluxes[i].dir),
                _ => {}
            }
        }
    }

    fn move_step(&self, _fine: bool) -> f64 {
        STEP
    }

    fn step(&self, cursor: Pt, d: Pt, big: bool, _fine: bool) -> Pt {
        cursor + d.scale(if big { 2.5 } else { 0.5 })
    }

    fn snap(&self, p: Pt, _fine: bool) -> Pt {
        Pt((p.0 / STEP).round() * STEP, (p.1 / STEP).round() * STEP)
    }

    fn menu(&self) -> Menu {
        Menu::Magnetic
    }

    /// Items go to fixed places on the core (a winding on the first free leg); the
    /// cursor does not matter.
    fn place(&mut self, kind: &str, at: Pt, _how: &PlaceCtx) -> Result<Placed, String> {
        let item = match kind {
            "winding" => {
                let n = self.windings.len() + 1;
                let id = fresh("w", &self.windings.iter().map(|w| &w.id).collect::<Vec<_>>());
                let leg = free_leg(self);
                self.windings.push(Winding {
                    id,
                    leg: leg.into(),
                    sense: "cw".into(),
                    turns: 3,
                    label: labels::math(&format!("N_{n}")),
                    span: None,
                    port: Some(Port { i: Some(labels::math(&format!("i_{n}"))), i_dir: None, u: Some(labels::math(&format!("u_{n}"))), u_dir: None }),
                    extra: Map::new(),
                });
                ItemRef::Winding(self.windings.len() - 1)
            }
            "flux" => {
                let id = fresh("f", &self.fluxes.iter().map(|f| &f.id).collect::<Vec<_>>());
                self.fluxes.push(Flux {
                    id,
                    path: "loop".into(),
                    lane: 0.0,
                    dir: "cw".into(),
                    arrows: vec![CorePt { leg: "top".into(), pos: 0.5, lane: None, flux: None }],
                    ..Default::default()
                });
                ItemRef::Flux(self.fluxes.len() - 1)
            }
            "arrow" => {
                let id = fresh("psi", &self.fluxes.iter().map(|f| &f.id).collect::<Vec<_>>());
                self.fluxes.push(Flux {
                    id,
                    path: "left".into(),
                    lane: 0.1,
                    dir: "cw".into(),
                    span: Some(Pt(0.15, 0.9)),
                    label: labels::math("Psi"),
                    ..Default::default()
                });
                ItemRef::Flux(self.fluxes.len() - 1)
            }
            "section" => {
                let id = fresh("s", &self.sections.iter().map(|s| &s.id).collect::<Vec<_>>());
                self.sections.push(Section { id, leg: "right".into(), pos: 0.9 });
                ItemRef::Section(self.sections.len() - 1)
            }
            "gap" => {
                let leg = free_leg(self);
                self.core.gaps.push(Gap { leg: leg.into(), pos: 0.5, width: 0.25 });
                ItemRef::Gap(self.core.gaps.len() - 1)
            }
            other => return Err(format!("a magnetic figure has no {other}")),
        };
        Ok(Placed { item, cursor: at, ask: None, chain: None, message: format!("{} added", self.describe(item)) })
    }

    fn part_name(&self, kind: &str) -> String {
        match kind {
            "winding" => "winding",
            "flux" => "flux loop",
            "arrow" => "Ψ arrow",
            "section" => "cross-section",
            "gap" => "air gap",
            other => other,
        }
        .into()
    }

    /// A magnetic figure always has its core.
    fn is_empty(&self) -> bool {
        false
    }
}

// ---------------------------------------------------------------- what only magnetic figures have

fn magnetic(app: &App) -> &Magnetic {
    match &app.fig {
        Figure::Magnetic(m) => m,
        _ => unreachable!("magnetic command on another kind"),
    }
}

fn magnetic_mut(app: &mut App) -> &mut Magnetic {
    match &mut app.fig {
        Figure::Magnetic(m) => m,
        _ => unreachable!("magnetic command on another kind"),
    }
}

fn adjust_help(app: &App) -> Option<String> {
    let m = magnetic(app);
    match app.targets().as_slice() {
        [ItemRef::Core] => Some("scale everything".into()),
        [ItemRef::Winding(i)] => Some(format!("more / fewer turns drawn (now {})", m.windings[*i].turns)),
        [ItemRef::Flux(_)] => Some("move outward / inward in the core".into()),
        [ItemRef::Gap(_)] => Some("wider / narrower".into()),
        [_] | [] => None,
        many => many
            .iter()
            .any(|it| matches!(it, ItemRef::Core | ItemRef::Winding(_) | ItemRef::Flux(_) | ItemRef::Gap(_)))
            .then(|| "more / less of each".into()),
    }
}

fn adjust(app: &mut App, k: K) {
    let sign = if k == K::Char('+') { 1.0 } else { -1.0 };
    let items = app.targets();
    app.checkpoint();
    let m = magnetic_mut(app);
    for it in items {
        match it {
            ItemRef::Winding(i) => m.windings[i].turns = (m.windings[i].turns as i64 + sign as i64).clamp(1, 12) as u32,
            ItemRef::Flux(i) => m.fluxes[i].lane = (m.fluxes[i].lane + 0.1 * sign).clamp(-0.9, 0.9),
            ItemRef::Gap(i) => m.core.gaps[i].width = (m.core.gaps[i].width + 0.05 * sign).max(0.05),
            ItemRef::Core => m.core.size = m.core.size.scale(1.0 + 0.1 * sign),
            _ => {}
        }
    }
}

/// A callout pointing at the first target.
fn callout(app: &mut App) {
    let Some(to) = app.targets().first().and_then(|it| position(magnetic(app), *it)) else { return };
    app.checkpoint();
    let m = magnetic_mut(app);
    m.annotations.push(Annotation::Callout { to: Target::At(to), rel: Pt(0.8, 0.8), content: "Text".into(), tone: None });
    let note = ItemRef::Note(m.annotations.len() - 1);
    app.sel = vec![note];
    app.start_insert(InsertTarget::Text(TextRef::label(note)));
}

/// Keys that only magnetic figures have, in normal mode.
pub static NORMAL: &[Command] = &[
    Command { keys: &[K::Char('+'), K::Char('-')], shown: "+ / -", group: "edit", help: adjust_help, run: adjust },
    Command {
        keys: &[K::Char('a')],
        shown: "a",
        group: "edit",
        help: |app| (!app.targets().is_empty()).then(|| "add a callout pointing at it".into()),
        run: |app, _| callout(app),
    },
];

/// Every item's handle.
pub fn marks(app: &App) -> Vec<Mark> {
    let m = magnetic(app);
    all_items(m).into_iter().filter_map(|it| position(m, it)).map(Mark::Pin).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn transformer() -> Magnetic {
        match lecfig_core::presets::build_named("transformer").unwrap() {
            Figure::Magnetic(m) => m,
            _ => panic!("the transformer preset is magnetic"),
        }
    }

    #[test]
    fn moving_slides_along_the_leg_in_steps() {
        let mut m = transformer();
        let before = m.windings[0].span;
        // One step up on a vertical leg: 0.05 of the leg.
        m.move_by(&[ItemRef::Winding(0)], Pt(0.0, STEP));
        let (a, b) = (before.map(|s| s.0).unwrap_or(0.85), m.windings[0].span.unwrap().0);
        assert!((b - a - 0.05).abs() < 1e-9, "{a} → {b}");
        assert_eq!(m.delete_help(&[ItemRef::Core]), None, "the core stays");
    }

    #[test]
    fn new_items_have_formula_labels() {
        let mut m = transformer();
        let placed = m.place("winding", Pt(0.0, 0.0), &PlaceCtx::default()).unwrap();
        let ItemRef::Winding(i) = placed.item else { panic!() };
        assert!(labels::as_math(&m.windings[i].label).is_some(), "{}", m.windings[i].label);
        assert!(m.place("resistor", Pt(0.0, 0.0), &PlaceCtx::default()).is_err());
        assert!(m.items_at(position(&m, placed.item).unwrap()).contains(&placed.item));
    }
}
