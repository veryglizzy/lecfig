//! Renders figures with the embedded Typst compiler, through the installed lecfig
//! package, so the editor shows exactly what the notes will show.
//!
//! The render runs in editor mode: the renderer emits invisible markers (`<lecfig-grid>`
//! at grid points (0, 0) and (1, 1), `<lecfig-cell>` at block-diagram cells) whose
//! positions in the laid-out page give the exact grid ↔ pixel mapping.

use std::any::Any;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use typst::diag::{FileError, FileResult, SourceDiagnostic};
use typst::foundations::{Bytes, Datetime, Duration, Label, Selector, Value};
use typst::introspection::{DocumentPosition, MetadataElem};
use typst::syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot};
use typst::text::{Font, FontBook};
use typst::utils::{LazyHash, PicoStr, Scalar};
use typst::{Library, LibraryExt, World};
use typst_kit::datetime::Time;
use typst_kit::files::{FileLoader, FileStore, FsRoot, SystemFiles};
use typst_kit::fonts::{self, FontStore};
use typst_kit::packages::SystemPackages;
use typst_layout::PagedDocument;

use lecfig_core::Pt;

/// Page around the figure; matches the margin the editor assumes for panning.
const MAIN: &str = r#"#import "@local/lecfig:0.1.0": render
#set page(width: auto, height: auto, margin: 0.8cm, fill: white)
#render(json("/fig.json"), editor: true)
"#;

/// Packages come from the local cache only; never block the editor on the network.
struct NoDownload;

impl typst_kit::downloader::Downloader for NoDownload {
    fn stream(&self, _key: &dyn Any, url: &str) -> io::Result<(Option<usize>, Box<dyn Read>)> {
        Err(io::Error::other(format!("package not in the local cache ({url}); compile a document that uses it once with `typst compile`")))
    }
}

struct Loader {
    main: FileId,
    fig: FileId,
    main_src: Bytes,
    json: Bytes,
    system: SystemFiles,
    /// The lecfig package from this folder instead of the installed one (tests).
    lecfig: Option<PathBuf>,
}

impl Loader {
    fn lecfig_file(&self, id: FileId) -> Option<FileResult<Bytes>> {
        let dir = self.lecfig.as_ref()?;
        let VirtualRoot::Package(spec) = id.root() else { return None };
        if spec.namespace != "local" || spec.name != "lecfig" {
            return None;
        }
        let path = id.vpath().realize(dir).ok()?;
        Some(std::fs::read(&path).map(Bytes::new).map_err(|e| FileError::from_io(e, &path)))
    }
}

impl FileLoader for Loader {
    fn load(&self, id: FileId) -> FileResult<Bytes> {
        if id == self.main {
            Ok(self.main_src.clone())
        } else if id == self.fig {
            Ok(self.json.clone())
        } else if let Some(file) = self.lecfig_file(id) {
            file
        } else {
            self.system.load(id)
        }
    }
}

pub struct FigWorld {
    library: LazyHash<Library>,
    fonts: FontStore,
    files: FileStore<Loader>,
    main: FileId,
    now: Time,
}

fn file_id(path: &str) -> FileId {
    RootedPath::new(VirtualRoot::Project, VirtualPath::new(path).expect("valid path")).intern()
}

impl FigWorld {
    /// `root` is the project root for relative files (the figure's folder).
    pub fn new(root: &Path) -> Self {
        Self::with_package(root, None)
    }

    /// Like [`FigWorld::new`], with the lecfig package read from `lecfig` (a checkout's
    /// `typst/lecfig`) instead of Typst's local package folder.
    pub fn with_package(root: &Path, lecfig: Option<PathBuf>) -> Self {
        let mut fonts = FontStore::new();
        fonts.extend(fonts::system());
        fonts.extend(fonts::embedded());
        let main = file_id("/main.typ");
        let loader = Loader {
            main,
            fig: file_id("/fig.json"),
            main_src: Bytes::new(MAIN.as_bytes().to_vec()),
            json: Bytes::new(b"{}".to_vec()),
            system: SystemFiles::new(FsRoot::new(root.to_path_buf()), SystemPackages::new(NoDownload)),
            lecfig,
        };
        FigWorld { library: LazyHash::new(Library::builder().build()), fonts, files: FileStore::new(loader), main, now: Time::system() }
    }

    pub fn render(&mut self, json: &str, pixel_per_pt: f32) -> Result<Rendered, String> {
        self.files.loader_mut().json = Bytes::new(json.as_bytes().to_vec());
        self.files.reset();
        let doc = typst::compile::<PagedDocument>(&*self).output.map_err(|errs| describe(&errs))?;
        let page = doc.pages().first().ok_or("empty document")?;
        let opts = typst_render::RenderOptions { pixel_per_pt: Scalar::new(pixel_per_pt as f64), render_bleed: false };
        let pixmap = typst_render::render(page, &opts);
        let intro = doc.introspector();
        let positions = |name: &str| -> Vec<(Value, (f32, f32))> {
            let sel = Selector::Label(Label::new(PicoStr::intern(name)).unwrap());
            typst::introspection::Introspector::query(intro.as_ref(), &sel)
                .iter()
                .filter_map(|c| {
                    let loc = c.location()?;
                    let DocumentPosition::Paged(p) = typst::introspection::Introspector::position(intro.as_ref(), loc)? else {
                        return None;
                    };
                    let value = c.to_packed::<MetadataElem>().map(|m| m.value.clone()).unwrap_or(Value::None);
                    let px = (p.point.x.to_pt() as f32 * pixel_per_pt, p.point.y.to_pt() as f32 * pixel_per_pt);
                    Some((value, px))
                })
                .collect()
        };
        let grid = positions("lecfig-grid");
        let transform = match grid.as_slice() {
            [(_, a), (_, b)] => Some(GridTransform { origin: *a, unit: (b.0 - a.0, b.1 - a.1) }),
            _ => None,
        };
        let cells = positions("lecfig-cell")
            .into_iter()
            .filter_map(|(v, p)| {
                let Value::Array(xy) = v else { return None };
                match xy.as_slice() {
                    [Value::Int(x), Value::Int(y)] => Some((Pt(*x as f64, *y as f64), p)),
                    _ => None,
                }
            })
            .collect();
        let pins = positions("lecfig-pin")
            .into_iter()
            .filter_map(|(v, p)| match v {
                Value::Str(s) => Some((s.to_string(), p)),
                _ => None,
            })
            .collect();
        Ok(Rendered { width: pixmap.width(), height: pixmap.height(), rgba: pixmap.data().to_vec(), transform, cells, pins })
    }
}

fn describe(errs: &[SourceDiagnostic]) -> String {
    errs.iter()
        .map(|e| {
            let mut s = e.message.to_string();
            for h in &e.hints {
                s.push_str(&format!(" (hint: {})", h.v));
            }
            s
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// Maps grid units to pixels: px = origin + (x · unit.0, y · unit.1); unit.1 < 0 (y up).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridTransform {
    pub origin: (f32, f32),
    pub unit: (f32, f32),
}

impl GridTransform {
    pub fn to_grid(self, px: f32, py: f32) -> (f64, f64) {
        (((px - self.origin.0) / self.unit.0) as f64, ((py - self.origin.1) / self.unit.1) as f64)
    }
}

pub struct Rendered {
    pub width: u32,
    pub height: u32,
    /// Premultiplied RGBA.
    pub rgba: Vec<u8>,
    /// Present for circuit and magnetic figures.
    pub transform: Option<GridTransform>,
    /// Block diagrams: cell centres in pixels, by cell (column, row).
    pub cells: Vec<(Pt, (f32, f32))>,
    /// Circuits with a `"probe"` list: where each listed pin landed, in pixels.
    #[cfg_attr(not(test), expect(dead_code, reason = "only the pin geometry test probes pins"))]
    pub pins: Vec<(String, (f32, f32))>,
}

impl World for FigWorld {
    fn library(&self) -> &LazyHash<Library> {
        &self.library
    }
    fn book(&self) -> &LazyHash<FontBook> {
        self.fonts.book()
    }
    fn main(&self) -> FileId {
        self.main
    }
    fn source(&self, id: FileId) -> FileResult<Source> {
        self.files.source(id)
    }
    fn file(&self, id: FileId) -> FileResult<Bytes> {
        self.files.file(id)
    }
    fn font(&self, index: usize) -> Option<Font> {
        self.fonts.font(index)
    }
    fn today(&self, offset: Option<Duration>) -> Option<Datetime> {
        self.now.today(offset)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lecfig_core::model::{Circuit, Element, Figure};
    use lecfig_core::parts;

    /// Renders with the package of this checkout (Typst's packages from the local cache).
    fn render(fig: &Figure, extra: serde_json::Value) -> Rendered {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut world = FigWorld::with_package(&repo, Some(repo.join("typst/lecfig")));
        let mut json: serde_json::Value = serde_json::from_str(&fig.to_json()).unwrap();
        json.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        world.render(&json.to_string(), 1.0).unwrap_or_else(|e| panic!("render failed: {e}"))
    }

    fn part(kind: &str, at: Pt, rot: i32, flip: bool, extra: serde_json::Value) -> Element {
        let mut e =
            Element { id: format!("{kind}{}{}", rot, if flip { "f" } else { "" }), kind: kind.into(), at: Some(at), rot, flip, ..Default::default() };
        e.extra = extra.as_object().unwrap().clone();
        e
    }

    /// Every point part, turned and mirrored; gates with several input counts; labeled
    /// blocks with several pin counts.
    fn all_parts() -> Circuit {
        let none = serde_json::json!({});
        let mut c = Circuit::default();
        let kinds = [
            "ground",
            "earth",
            "vcc",
            "vee",
            "opamp",
            "npn",
            "pnp",
            "nmos",
            "pmos",
            "land",
            "lor",
            "lxor",
            "lnand",
            "lnor",
            "lxnor",
            "lnot",
            "dflipflop",
            "jkflipflop",
            "srlatch",
            "transformer",
        ];
        for (k, kind) in kinds.into_iter().enumerate() {
            for (j, (rot, flip)) in [(0, false), (90, false), (180, true), (270, true)].into_iter().enumerate() {
                c.elements.push(part(kind, Pt(6.0 * j as f64, -6.0 * k as f64), rot, flip, none.clone()));
            }
        }
        for n in [1, 3, 4, 5] {
            let mut g = part("land", Pt(30.0, -6.0 * n as f64), 0, false, serde_json::json!({"inputs": n}));
            g.id = format!("gate{n}");
            c.elements.push(g);
        }
        for (k, (w, h, nin, nout)) in [(3, 4, 2, 2), (4, 6, 1, 4), (2, 3, 3, 0), (5, 5, 5, 2)].into_iter().enumerate() {
            let mut b =
                part("block", Pt(42.0, -8.0 * k as f64), 90 * k as i32, k == 3, serde_json::json!({"size": [w, h], "inputs": nin, "outputs": nout}));
            b.id = format!("block{k}");
            c.elements.push(b);
        }
        c.elements.push(Element {
            id: "r".into(),
            kind: "resistor".into(),
            from: Some(Pt(50.0, 0.0)),
            to: Some(Pt(50.0, 3.0)),
            ..Default::default()
        });
        c
    }

    #[test]
    fn pins_in_rust_match_the_render() {
        let c = all_parts();
        let expected: Vec<(String, Pt)> = c.elements.iter().flat_map(parts::pins).collect();
        let probe: Vec<&str> = expected.iter().map(|(r, _)| r.as_str()).collect();
        let r = render(&Figure::Circuit(c.clone()), serde_json::json!({ "probe": probe }));
        let t = r.transform.expect("grid markers");
        let mut wrong = vec![];
        for (name, want) in &expected {
            let Some((_, (x, y))) = r.pins.iter().find(|(n, _)| n == name) else {
                wrong.push(format!("{name}: no marker"));
                continue;
            };
            let (gx, gy) = t.to_grid(*x, *y);
            if Pt(gx, gy).dist(*want) > 0.02 {
                wrong.push(format!("{name}: Rust ({:.3}, {:.3}), Typst ({gx:.3}, {gy:.3})", want.0, want.1));
            }
        }
        assert!(wrong.is_empty(), "{} of {} pins differ:\n{}", wrong.len(), expected.len(), wrong.join("\n"));
    }

    #[test]
    fn block_diagram_cells_are_marked() {
        let fig = Figure::from_json(
            r#"{"kind": "block", "version": 3, "nodes": [
                {"id": "a", "type": "gain", "at": [0, 0], "label": "$K$"},
                {"id": "b", "type": "sum", "at": [2, 1]}],
                "edges": [{"from": "a", "to": "b", "bends": [[2, 0]]}]}"#,
        )
        .unwrap();
        let r = render(&fig, serde_json::json!({}));
        let mut cells: Vec<Pt> = r.cells.iter().map(|(c, _)| *c).collect();
        cells.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        assert_eq!(cells.len(), 6, "every cell of the used range: {cells:?}");
        let at = |x: f64, y: f64| r.cells.iter().find(|(c, _)| *c == Pt(x, y)).unwrap().1;
        assert!(at(1.0, 0.0).0 > at(0.0, 0.0).0 && at(2.0, 0.0).0 > at(1.0, 0.0).0, "columns go right");
        assert!(at(0.0, 1.0).1 > at(0.0, 0.0).1, "rows go down");
        assert!((at(1.0, 0.0).1 - at(1.0, 1.0).1).abs() > 1.0);
        assert!(r.pins.is_empty() && r.transform.is_none());
    }
}
