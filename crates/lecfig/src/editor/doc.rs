//! What the editor needs from a figure kind. Circuits, block diagrams and magnetic
//! figures each implement [`Doc`]; selecting, moving, deleting, labelling, turning and
//! placing are then written once, in `app.rs`, for all of them.
//!
//! Positions are in the kind's own coordinates: centimetres with y up for circuits and
//! magnetic figures, fletcher cells (column, row; rows grow downwards) for block diagrams.
//!
//! Optional operations come in pairs: `*_help` says what the operation would do to the
//! given items, for the side panel, or `None` if it does not apply; the key then does
//! nothing and is not listed.

use lecfig_core::model::{Figure, Pt};

use super::menu::Menu;

/// Distance below which two coordinates are the same.
pub const EPS: f64 = 1e-6;

pub fn same(a: Pt, b: Pt) -> bool {
    a.dist(b) < 1e-4
}

/// Distance from `p` to the segment a–b.
pub fn seg_dist(p: Pt, a: Pt, b: Pt) -> f64 {
    let ab = b - a;
    let len2 = ab.0 * ab.0 + ab.1 * ab.1;
    if len2 < EPS {
        return p.dist(a);
    }
    let t = (((p.0 - a.0) * ab.0 + (p.1 - a.1) * ab.1) / len2).clamp(0.0, 1.0);
    p.dist(a + ab.scale(t))
}

/// Something in a figure that can be selected. Each kind uses its own variants;
/// annotations ([`ItemRef::Note`]) exist in every kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ItemRef {
    /// Circuit part (index into `elements`).
    Part(usize),
    /// Circuit wire.
    Wire(usize),
    /// Block-diagram node.
    Node(usize),
    /// Block-diagram line.
    Line(usize),
    /// Magnetic figure: the core.
    Core,
    Winding(usize),
    Flux(usize),
    Section(usize),
    Gap(usize),
    /// Annotation (text, voltage arrow, callout).
    Note(usize),
}

/// Which text of an item: its label, or a circuit part's voltage or current arrow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Label,
    Voltage,
    Current,
}

/// A text the user can type: a field of an item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextRef {
    pub item: ItemRef,
    pub field: Field,
}

impl TextRef {
    pub fn label(item: ItemRef) -> Self {
        TextRef { item, field: Field::Label }
    }
}

/// How the overlay marks an item, in the kind's coordinates.
#[derive(Clone, Debug, PartialEq)]
pub enum Outline {
    /// A box from one corner to the other.
    Box(Pt, Pt),
    /// A polyline, e.g. a wire or a block-diagram line.
    Path(Vec<Pt>),
    /// A small ring around a point (items attached to a magnetic core).
    Ring(Pt),
}

/// What placing a part needs besides its kind and position.
#[derive(Clone, Debug, Default)]
pub struct PlaceCtx {
    /// Direction of a two-terminal part (unit vector).
    pub dir: Pt,
    /// Quarter turns of a point part, in degrees.
    pub rot: i32,
    /// Block diagrams: id of the node placed just before (it connects to the new one).
    pub chain: Option<String>,
}

/// What placing did.
#[derive(Clone, Debug)]
pub struct Placed {
    pub item: ItemRef,
    /// Where the cursor goes next (e.g. the end of a two-terminal part, for chaining).
    pub cursor: Pt,
    /// A text to ask for right away (labels that are the point of the part).
    pub ask: Option<TextRef>,
    /// Block diagrams: the node the next one may connect to.
    pub chain: Option<String>,
    pub message: String,
}

/// After turning a single two-terminal part: where its end went, so a cursor sitting on
/// the old end follows and the next part keeps the new direction.
#[derive(Clone, Copy, Debug)]
pub struct Turned {
    pub old_end: Pt,
    pub new_end: Pt,
    pub dir: Pt,
}

pub trait Doc {
    /// Everything at `p`, best first. `v`, `x`, `c`, `d` and clicks act on these.
    fn items_at(&self, p: Pt) -> Vec<ItemRef>;
    /// The order `Tab` walks; `cursor` lets a kind narrow it (a block's own lines).
    fn tab_order(&self, cursor: Pt) -> Vec<ItemRef>;
    fn tab_help(&self, cursor: Pt) -> Option<String> {
        (!self.tab_order(cursor).is_empty()).then(|| "select the next item".into())
    }
    /// Where `Tab` puts the cursor on an item, if it should move there.
    fn focus(&self, _item: ItemRef) -> Option<Pt> {
        None
    }
    /// Short name for the side panel, e.g. "resistor $R_1$".
    fn describe(&self, item: ItemRef) -> String;
    /// Extra facts about an item for the side panel (pins, current values).
    fn details(&self, _item: ItemRef) -> Option<String> {
        None
    }
    fn outline(&self, item: ItemRef) -> Option<Outline>;

    fn move_help(&self, items: &[ItemRef]) -> Option<String>;
    /// Moves the items by `d`, a multiple of [`Doc::move_step`] in each direction.
    fn move_by(&mut self, items: &[ItemRef], d: Pt);
    fn delete_help(&self, items: &[ItemRef]) -> Option<String>;
    /// Deletes the items (and what only makes sense with them, like a node's lines).
    fn delete(&mut self, items: &[ItemRef]);

    /// The text of a field; `None` if the item has no such text.
    fn text(&self, r: TextRef) -> Option<String>;
    /// Sets a text; an empty voltage or current text removes that arrow.
    fn set_text(&mut self, r: TextRef, text: &str);
    /// Kind-specific follow-up once a typed text is kept; returns a message.
    fn after_text(&mut self, _r: TextRef) -> Option<String> {
        None
    }

    /// Turning the selection by 90°, a single item in place, several about the cursor.
    fn turn_help(&self, _items: &[ItemRef]) -> Option<String> {
        None
    }
    fn turn(&mut self, _items: &[ItemRef], _pivot: Pt, _ccw: bool) -> Option<Turned> {
        None
    }
    fn flip_help(&self, _items: &[ItemRef]) -> Option<String> {
        None
    }
    fn flip(&mut self, _items: &[ItemRef]) {}

    /// Rows grow downwards (block diagrams); else y points up.
    fn y_down(&self) -> bool {
        false
    }
    /// Distance of one step when moving items, drawing or placing.
    fn move_step(&self, fine: bool) -> f64;
    /// The cursor after one step in direction `d` (unit vector), five with `big`, while
    /// drawing, moving or placing.
    fn step(&self, cursor: Pt, d: Pt, big: bool, fine: bool) -> Pt {
        cursor + d.scale(self.move_step(fine) * if big { 5.0 } else { 1.0 })
    }
    /// The same in normal mode, where a kind may stop in between (block diagrams: on the
    /// line between two adjacent nodes).
    fn nav_step(&self, cursor: Pt, d: Pt, big: bool, fine: bool) -> Pt {
        self.step(cursor, d, big, fine)
    }
    /// Where a mouse position lands (grid point, cell).
    fn snap(&self, p: Pt, fine: bool) -> Pt;
    /// Where a click puts the cursor; circuits prefer a pin close by, also off the grid.
    fn click_point(&self, p: Pt, fine: bool) -> Pt {
        self.snap(p, fine)
    }
    /// Where a part placed from cursor position `p` goes (block diagrams: the cell of a
    /// cursor that stopped half-way on a line).
    fn place_at(&self, p: Pt) -> Pt {
        p
    }

    /// The picker `space` opens.
    fn menu(&self) -> Menu;
    /// Adds a part. The editor also calls this on a throw-away copy to show the part
    /// hanging on the cursor. `Err` says why it cannot go there.
    fn place(&mut self, kind: &str, at: Pt, how: &PlaceCtx) -> Result<Placed, String>;
    /// What `r` / `R` do while a part of this kind hangs on the cursor.
    fn place_turn_help(&self, _kind: &str) -> Option<String> {
        None
    }
    /// A human name for a kind of part, e.g. "resistor".
    fn part_name(&self, kind: &str) -> String;

    /// Nothing drawn yet (such a figure is deleted when the editor closes).
    fn is_empty(&self) -> bool;
}

pub fn doc(fig: &Figure) -> &dyn Doc {
    match fig {
        Figure::Circuit(c) => c,
        Figure::Block(b) => b,
        Figure::Magnetic(m) => m,
    }
}

pub fn doc_mut(fig: &mut Figure) -> &mut dyn Doc {
    match fig {
        Figure::Circuit(c) => c,
        Figure::Block(b) => b,
        Figure::Magnetic(m) => m,
    }
}
