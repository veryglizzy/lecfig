//! Coordinates and what the overlay draws.
//!
//! Three coordinate systems meet here:
//! - screen: egui points in the window;
//! - page: centimetres on the rendered page; y up for circuits and magnetic figures
//!   (taken from the grid markers), y down from the page corner for block diagrams;
//! - figure: the kind's own coordinates (see [`super::doc`]): the same as page for
//!   circuits and magnetic figures, fletcher cells for block diagrams. Where cells land
//!   on the page is known from the cell markers of the latest render ([`CellMap`]).

use eframe::egui::{Pos2, Rect, Vec2};
use lecfig_core::model::Pt;

/// One centimetre on screen at zoom 1, in egui points.
pub const CM: f32 = 38.0;
pub const PT_PER_CM: f32 = 28.346_457;
/// The zoom a new window (and `z`) starts with.
pub const ZOOM: f32 = 1.4;

/// How the overlay draws a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    /// Fixed: a wire's bends so far, a voltage arrow's line.
    Accent,
    /// Not fixed yet: where the next stretch would go.
    Preview,
}

/// Something the overlay draws besides the cursor and the outlines of items, in figure
/// coordinates.
#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    /// A pin or handle.
    Pin(Pt),
    /// The pin the cursor snaps to.
    HotPin(Pt),
    Path(Vec<Pt>, Style),
    /// The direction the next two-terminal part takes.
    Arrow(Pt, Pt),
    /// Block diagrams: the cell the cursor is in.
    Cell(Pt),
}

/// One axis of a [`CellMap`]: known (cell, page) pairs, linear in between, extrapolated
/// with the mean spacing outside.
#[derive(Clone, Debug, PartialEq)]
struct Axis {
    known: Vec<(f64, f64)>,
    /// Page distance between cells when nothing is known.
    spacing: f64,
}

impl Axis {
    fn new(pairs: impl Iterator<Item = (f64, f64)>, spacing: f64) -> Axis {
        let mut sums: Vec<(f64, f64, f64)> = vec![];
        for (cell, page) in pairs {
            match sums.iter_mut().find(|s| (s.0 - cell).abs() < 1e-9) {
                Some(s) => {
                    s.1 += page;
                    s.2 += 1.0;
                }
                None => sums.push((cell, page, 1.0)),
            }
        }
        let mut known: Vec<(f64, f64)> = sums.into_iter().map(|(c, p, n)| (c, p / n)).collect();
        known.sort_by(|a, b| a.0.total_cmp(&b.0));
        Axis { known, spacing }
    }

    /// Page distance per cell outside the known range.
    fn mean(&self) -> f64 {
        match (self.known.first(), self.known.last()) {
            (Some(a), Some(b)) if b.0 - a.0 > 0.5 && (b.1 - a.1).abs() > 1e-9 => (b.1 - a.1) / (b.0 - a.0),
            _ => self.spacing,
        }
    }

    fn page(&self, cell: f64) -> f64 {
        let k = &self.known;
        let Some((first, last)) = k.first().zip(k.last()) else { return cell * self.spacing + 1.0 };
        if cell <= first.0 {
            return first.1 - (first.0 - cell) * self.mean();
        }
        if cell >= last.0 {
            return last.1 + (cell - last.0) * self.mean();
        }
        // Cells are distinct and sorted, and first < cell < last here.
        let hi = k.iter().position(|e| e.0 >= cell).unwrap_or(k.len() - 1).max(1);
        let (a, b) = (k[hi - 1], k[hi]);
        a.1 + (cell - a.0) / (b.0 - a.0) * (b.1 - a.1)
    }

    fn cell(&self, page: f64) -> f64 {
        let k = &self.known;
        let Some((first, last)) = k.first().zip(k.last()) else { return (page - 1.0) / self.spacing };
        if page <= first.1 {
            return first.0 - (first.1 - page) / self.mean();
        }
        if page >= last.1 {
            return last.0 + (page - last.1) / self.mean();
        }
        let hi = k.iter().position(|e| e.1 >= page).unwrap_or(k.len() - 1).max(1);
        let (a, b) = (k[hi - 1], k[hi]);
        if (b.1 - a.1).abs() < 1e-9 {
            return a.0;
        }
        a.0 + (page - a.1) / (b.1 - a.1) * (b.0 - a.0)
    }
}

/// Where block-diagram cells sit on the page (cm, y down).
#[derive(Clone, Debug, PartialEq)]
pub struct CellMap {
    cols: Axis,
    rows: Axis,
}

impl Default for CellMap {
    fn default() -> Self {
        CellMap::new(&[])
    }
}

impl CellMap {
    /// From (cell, page position) pairs, e.g. the cell markers of a render.
    pub fn new(cells: &[(Pt, Pt)]) -> CellMap {
        CellMap {
            cols: Axis::new(cells.iter().map(|(c, p)| (c.0, p.0)), 2.2),
            rows: Axis::new(cells.iter().map(|(c, p)| (c.1, p.1)), 1.6),
        }
    }

    pub fn page(&self, cell: Pt) -> Pt {
        Pt(self.cols.page(cell.0), self.rows.page(cell.1))
    }

    /// The (fractional) cell at a page position.
    pub fn cell(&self, page: Pt) -> Pt {
        Pt(self.cols.cell(page.0), self.rows.cell(page.1))
    }
}

/// Zoom, pan and the figure ↔ page mapping of the current render.
pub struct View {
    pub zoom: f32,
    /// Screen offset of page point (0, 0) from the canvas corner; `None` until the first
    /// render is centred.
    pub pan: Option<Vec2>,
    /// Block diagrams: figure coordinates are cells.
    pub cells: Option<CellMap>,
    /// Page y grows downwards (block diagrams).
    pub y_down: bool,
}

impl Default for View {
    fn default() -> Self {
        View { zoom: ZOOM, pan: None, cells: None, y_down: false }
    }
}

impl View {
    pub fn reset(&mut self) {
        self.zoom = ZOOM;
        self.pan = None;
    }

    /// Screen points per centimetre.
    pub fn unit(&self) -> f32 {
        CM * self.zoom
    }

    fn y_sign(&self) -> f32 {
        if self.y_down { 1.0 } else { -1.0 }
    }

    fn pan_or_centre(&self, canvas: Rect) -> Vec2 {
        self.pan.unwrap_or(canvas.center() - canvas.min)
    }

    pub fn page_to_screen(&self, canvas: Rect, p: Pt) -> Pos2 {
        let u = self.unit();
        canvas.min + self.pan_or_centre(canvas) + Vec2::new(p.0 as f32 * u, self.y_sign() * p.1 as f32 * u)
    }

    pub fn screen_to_page(&self, canvas: Rect, s: Pos2) -> Pt {
        let u = self.unit();
        let d = s - canvas.min - self.pan_or_centre(canvas);
        Pt((d.x / u) as f64, (self.y_sign() * d.y / u) as f64)
    }

    pub fn figure_to_page(&self, p: Pt) -> Pt {
        match &self.cells {
            Some(m) => m.page(p),
            None => p,
        }
    }

    pub fn page_to_figure(&self, p: Pt) -> Pt {
        match &self.cells {
            Some(m) => m.cell(p),
            None => p,
        }
    }

    pub fn to_screen(&self, canvas: Rect, p: Pt) -> Pos2 {
        self.page_to_screen(canvas, self.figure_to_page(p))
    }

    /// The figure point under a screen position (not snapped).
    pub fn to_figure(&self, canvas: Rect, s: Pos2) -> Pt {
        self.page_to_figure(self.screen_to_page(canvas, s))
    }

    /// Zooms by `factor` keeping the figure point under `anchor` in place.
    pub fn zoom_about(&mut self, canvas: Rect, anchor: Pos2, factor: f32) {
        let before = self.screen_to_page(canvas, anchor);
        self.zoom = (self.zoom * factor).clamp(0.3, 6.0);
        let after = self.page_to_screen(canvas, before);
        if let Some(p) = &mut self.pan {
            *p += anchor - after;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_map_both_ways() {
        // Columns 0 and 2 known (1 cm and 6 cm), rows 0 and 1 (1 cm and 2.5 cm).
        let m = CellMap::new(&[
            (Pt(0.0, 0.0), Pt(1.0, 1.0)),
            (Pt(2.0, 0.0), Pt(6.0, 1.0)),
            (Pt(0.0, 1.0), Pt(1.0, 2.5)),
            (Pt(2.0, 1.0), Pt(6.0, 2.5)),
        ]);
        assert_eq!(m.page(Pt(1.0, 0.0)), Pt(3.5, 1.0), "interpolated");
        assert_eq!(m.page(Pt(3.0, 2.0)), Pt(8.5, 4.0), "extrapolated with the mean spacing");
        assert_eq!(m.page(Pt(-1.0, 0.0)).0, -1.5);
        for cell in [Pt(0.0, 0.0), Pt(1.0, 0.5), Pt(-2.0, 3.0), Pt(2.5, -1.0)] {
            let back = m.cell(m.page(cell));
            assert!(back.dist(cell) < 1e-9, "{cell:?} → {back:?}");
        }
    }

    #[test]
    fn empty_and_single_cell_maps() {
        let empty = CellMap::default();
        assert_eq!(empty.page(Pt(1.0, 1.0)), Pt(3.2, 2.6));
        assert!(empty.cell(empty.page(Pt(2.0, -1.0))).dist(Pt(2.0, -1.0)) < 1e-9);
        let one = CellMap::new(&[(Pt(3.0, 2.0), Pt(5.0, 4.0))]);
        assert_eq!(one.page(Pt(4.0, 2.0)), Pt(7.2, 4.0));
        assert!(one.cell(Pt(7.2, 4.0)).dist(Pt(4.0, 2.0)) < 1e-9);
    }

    #[test]
    fn screen_and_page_round_trip() {
        let canvas = Rect::from_min_size(Pos2::new(10.0, 20.0), Vec2::new(800.0, 600.0));
        for y_down in [false, true] {
            let v = View { y_down, pan: Some(Vec2::new(100.0, 50.0)), ..Default::default() };
            let p = Pt(1.5, -2.0);
            let back = v.screen_to_page(canvas, v.page_to_screen(canvas, p));
            assert!(back.dist(p) < 1e-5);
        }
        let v = View::default();
        assert!(v.page_to_screen(canvas, Pt(0.0, 1.0)).y < v.page_to_screen(canvas, Pt(0.0, 0.0)).y, "y up");
    }
}
