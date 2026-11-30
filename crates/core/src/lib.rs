//! lecfig-core: the figure data model, the part catalog and the generators.
//!
//! Everything here is plain Rust without file or network access, so the same
//! code runs in the `lecfig` binary and inside Typst as a WebAssembly plugin.

/// Version of the figure JSON format this crate reads and writes. Older files are
/// converted when read, without changing how they look:
/// 2: labels of block-diagram input/output nodes are Typst markup (text, `$math$`).
/// 3: every label is Typst markup (see [`labels`]); before, most were Typst math.
pub const SCHEMA_VERSION: u32 = 3;

pub mod generators;
pub mod labels;
pub mod model;
pub mod parts;
pub mod presets;

pub use model::{Figure, Pt};

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
  "kind": "circuit",
  "version": 3,
  "flavor": "network",
  "elements": [
    {"id": "v1", "type": "vsource", "from": [0, 0], "to": [0, 3], "label": "$U_0$", "u": "$u_1$"},
    {"id": "r1", "type": "resistor", "from": [0, 3], "to": [3, 3], "label": "$R_1$", "i": {"content": "$i$", "invert": true}},
    {"id": "c1", "type": "capacitor", "from": [3, 3], "to": [3, 0], "label": "Kondensator $C$"},
    {"id": "g1", "type": "land", "at": [6, 1.5], "rot": 90, "inputs": 3},
    {"id": "gnd", "type": "ground", "at": [0, 0]}
  ],
  "wires": [
    {"points": ["c1.out", [1.5, 0], "v1.in"]}
  ],
  "annotations": [
    {"type": "voltage", "from": "r1.in", "to": [3, 0], "content": "$U_(a b)$"},
    {"type": "callout", "to": "r1.out", "rel": [1, 1], "content": "$R_1 = 0$"}
  ]
}
"#;

    #[test]
    fn round_trip_is_lossless_and_stable() {
        let fig = Figure::from_json(SAMPLE).unwrap();
        let text = fig.to_json();
        assert_eq!(Figure::from_json(&text).unwrap(), fig);
        assert_eq!(Figure::from_json(&text).unwrap().to_json(), text);
        assert_eq!(text, SAMPLE, "writer keeps the sample's layout");
    }

    #[test]
    fn old_math_labels_become_markup() {
        // Version 2: circuit labels are math, block inputs/outputs already markup.
        let circuit = SAMPLE
            .replace("\"version\": 3", "\"version\": 2")
            .replace("\"$U_0$\"", "\"U_0\"")
            .replace("\"$u_1$\"", "\"u_1\"")
            .replace("\"Kondensator $C$\"", "\"\\\"Kondensator\\\" C\"");
        let Figure::Circuit(c) = Figure::from_json(&circuit).unwrap() else { panic!() };
        assert_eq!(c.version, SCHEMA_VERSION);
        assert_eq!(c.elements[0].label, "$U_0$");
        assert_eq!(c.elements[0].u, Some(model::Deco::Text("$u_1$".into())));
        assert_eq!(c.elements[2].label, "$\"Kondensator\" C$");

        let v2 = r#"{"kind": "block", "version": 2, "nodes": [
            {"id": "u", "type": "io", "at": [0, 0], "label": "$w$"},
            {"id": "b", "type": "box", "at": [1, 0], "label": "Regler"},
            {"id": "k", "type": "gain", "at": [2, 0], "label": "K_p"}],
            "edges": [{"from": "u", "to": "b", "label": "e"}]}"#;
        let Figure::Block(b) = Figure::from_json(v2).unwrap() else { panic!() };
        let labels: Vec<_> = b.nodes.iter().map(|n| n.label.as_str()).collect();
        assert_eq!(labels, ["$w$", "Regler", "$K_p$"]);
        assert_eq!(b.edges[0].label, "$e$");

        // Version 1: block inputs/outputs were math too.
        let v1 = v2.replace("\"version\": 2", "\"version\": 1").replace("\"$w$\"", "\"omega_0^2 u\"");
        let Figure::Block(b) = Figure::from_json(&v1).unwrap() else { panic!() };
        assert_eq!(b.nodes[0].label, "$omega_0^2 u$");

        let mag = r#"{"kind": "magnetic", "version": 2,
            "core": {"shape": "ring", "size": [6, 4], "leg": 1, "yoke": 1, "label": "mu"},
            "windings": [{"id": "w1", "leg": "left", "label": "N_1", "port": {"i": "i_1", "u": "u_1"}}],
            "fluxes": [{"id": "f1", "path": "loop", "lane": 0, "label": "Phi"}],
            "annotations": [{"type": "callout", "to": [0, 0], "rel": [1, 1], "content": "P_\"Fe\" = 0"}]}"#;
        let Figure::Magnetic(m) = Figure::from_json(mag).unwrap() else { panic!() };
        assert_eq!(m.core.label, "$mu$");
        assert_eq!(m.windings[0].label, "$N_1$");
        assert_eq!(m.windings[0].port.as_ref().unwrap().i.as_deref(), Some("$i_1$"));
        assert_eq!(m.fluxes[0].label, "$Phi$");
        let model::Annotation::Callout { content, .. } = &m.annotations[0] else { panic!() };
        assert_eq!(content, "$P_\"Fe\" = 0$");
    }

    #[test]
    fn rejects_newer_schema() {
        let text = SAMPLE.replace("\"version\": 3", "\"version\": 99");
        assert!(Figure::from_json(&text).is_err());
    }
}
