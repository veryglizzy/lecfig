//! The pickers: `space` opens the one of the figure kind (for circuits: of the flavor),
//! submenus make every part reachable from every flavor, `a` opens the annotations of a
//! circuit. One key per entry.

use std::borrow::Cow;

use lecfig_core::presets;

use super::circuit::Note;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Menu {
    Network,
    Equivalent,
    Schematic,
    Logic,
    Sources,
    Electronics,
    LogicAll,
    Meters,
    Misc,
    Supply,
    Block,
    Magnetic,
    Annotate,
    Presets,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// A part that hangs on the cursor until it is put down.
    Place(&'static str),
    /// A part put down at the cursor at once.
    Put(&'static str),
    Menu(Menu),
    Preset(String),
    /// Turns an empty circuit into a block diagram.
    ToBlock,
    /// A circuit annotation.
    Note(Note),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub key: char,
    pub label: Cow<'static, str>,
    pub action: Action,
}

const fn e(key: char, label: &'static str, action: Action) -> Entry {
    Entry { key, label: Cow::Borrowed(label), action }
}
const fn p(key: char, label: &'static str, kind: &'static str) -> Entry {
    e(key, label, Action::Place(kind))
}
const fn m(key: char, label: &'static str, menu: Menu) -> Entry {
    e(key, label, Action::Menu(menu))
}

const SUBMENUS: &[Entry] = &[
    m('s', "sources …", Menu::Sources),
    m('e', "electronics …", Menu::Electronics),
    m('&', "logic …", Menu::LogicAll),
    m('m', "meters …", Menu::Meters),
    m('w', "switches & misc …", Menu::Misc),
    m('v', "ground & supply …", Menu::Supply),
    m('P', "presets …", Menu::Presets),
];

static NETWORK: &[Entry] = &[
    p('r', "resistor", "resistor"),
    p('c', "capacitor", "capacitor"),
    p('l', "inductor", "inductor"),
    p('z', "impedance", "impedance"),
    p('u', "voltage source", "vsource"),
    p('i', "current source", "isource"),
    p('g', "ground", "ground"),
    p('n', "junction dot (filled)", "node"),
    p('t', "terminal (open circle)", "terminal"),
    p('b', "labeled block", "block"),
    p('T', "transformer", "transformer"),
    e('B', "turn into a block diagram", Action::ToBlock),
];
static EQUIVALENT: &[Entry] = &[
    p('r', "resistor", "resistor"),
    p('c', "capacitor", "capacitor"),
    p('l', "inductor", "inductor"),
    p('z', "impedance", "impedance"),
    p('u', "voltage source", "vsource"),
    p('i', "current source", "isource"),
    p('U', "controlled voltage source", "dvsource"),
    p('I', "controlled current source", "disource"),
    p('g', "ground", "ground"),
    p('n', "junction dot (filled)", "node"),
    p('t', "terminal (open circle)", "terminal"),
    p('b', "labeled block", "block"),
    p('T', "transformer", "transformer"),
];
static SCHEMATIC: &[Entry] = &[
    p('r', "resistor", "resistor"),
    p('c', "capacitor", "capacitor"),
    p('d', "diode", "diode"),
    p('n', "npn", "npn"),
    p('p', "pnp", "pnp"),
    p('f', "n-MOSFET", "nmos"),
    p('o', "op-amp", "opamp"),
    p('g', "ground", "ground"),
    p('t', "terminal (open circle)", "terminal"),
    p('.', "junction dot (filled)", "node"),
    p('b', "labeled block", "block"),
    p('T', "transformer", "transformer"),
];
static LOGIC: &[Entry] = &[
    p('a', "AND", "land"),
    p('o', "OR", "lor"),
    p('x', "XOR", "lxor"),
    p('n', "NOT", "lnot"),
    p('A', "NAND", "lnand"),
    p('O', "NOR", "lnor"),
    p('X', "XNOR", "lxnor"),
    p('f', "D flip-flop", "dflipflop"),
    p('t', "terminal (open circle)", "terminal"),
    p('.', "junction dot (filled)", "node"),
    p('b', "labeled block", "block"),
];
static SOURCES: &[Entry] = &[
    p('u', "voltage source", "vsource"),
    p('i', "current source", "isource"),
    p('a', "AC voltage source", "acvsource"),
    p('U', "controlled voltage source", "dvsource"),
    p('I', "controlled current source", "disource"),
    p('b', "battery", "battery"),
];
static ELECTRONICS: &[Entry] = &[
    p('d', "diode", "diode"),
    p('z', "zener diode", "zener"),
    p('l', "LED", "led"),
    p('n', "npn", "npn"),
    p('p', "pnp", "pnp"),
    p('f', "n-MOSFET", "nmos"),
    p('F', "p-MOSFET", "pmos"),
    p('o', "op-amp", "opamp"),
];
static LOGIC_ALL: &[Entry] = &[
    p('a', "AND", "land"),
    p('o', "OR", "lor"),
    p('x', "XOR", "lxor"),
    p('n', "NOT", "lnot"),
    p('A', "NAND", "lnand"),
    p('O', "NOR", "lnor"),
    p('X', "XNOR", "lxnor"),
    p('d', "D flip-flop", "dflipflop"),
    p('j', "JK flip-flop", "jkflipflop"),
    p('s', "SR latch", "srlatch"),
];
static METERS: &[Entry] = &[p('v', "voltmeter", "voltmeter"), p('a', "ammeter", "ammeter")];
static MISC: &[Entry] = &[
    p('s', "switch", "switch"),
    p('f', "fuse", "fuse"),
    p('l', "lamp", "lamp"),
    p('p', "potentiometer", "potentiometer"),
    p('c', "polarised capacitor", "pcapacitor"),
    p('b', "labeled block", "block"),
    p('T', "transformer", "transformer"),
];
static SUPPLY: &[Entry] = &[
    p('g', "ground", "ground"),
    p('e', "earth", "earth"),
    p('+', "supply +", "vcc"),
    p('-', "supply −", "vee"),
];
static BLOCK: &[Entry] = &[
    p('g', "generic block (any text, $math$)", "box"),
    p('s', "sum", "sum"),
    p('k', "gain", "gain"),
    p('i', "integrator", "integrator"),
    p('t', "transfer function G(s)", "tf"),
    p('f', "function", "function"),
    p('b', "branch point", "branch"),
    p('e', "input / output", "io"),
    m('P', "presets …", Menu::Presets),
];
static MAGNETIC: &[Entry] = &[
    e('w', "winding on a free leg", Action::Put("winding")),
    e('f', "flux loop", Action::Put("flux")),
    e('y', "flux arrow on the leg (Ψ)", Action::Put("arrow")),
    e('s', "cross-section", Action::Put("section")),
    e('g', "air gap", Action::Put("gap")),
    m('P', "presets …", Menu::Presets),
];
static ANNOTATE: &[Entry] = &[
    e('u', "voltage arrow (part, or between two points)", Action::Note(Note::Voltage)),
    e('i', "current arrow (part or wire)", Action::Note(Note::Current)),
    e('n', "junction dot at the cursor", Action::Put("node")),
    e('t', "terminal at the cursor", Action::Put("terminal")),
    e('.', "text at the cursor", Action::Note(Note::Text)),
    e('c', "callout to what the cursor is on", Action::Note(Note::Callout)),
];

/// Keys for the presets, in order.
const PICK_KEYS: &str = "123456789abcdefghijklmnopqrstuvwxyz";

impl Menu {
    pub fn title(self) -> &'static str {
        match self {
            Menu::Network => "network",
            Menu::Equivalent => "equivalent circuit",
            Menu::Schematic => "schematic",
            Menu::Logic => "logic",
            Menu::Sources => "sources",
            Menu::Electronics => "electronics",
            Menu::LogicAll => "logic",
            Menu::Meters => "meters",
            Menu::Misc => "switches & misc",
            Menu::Supply => "ground & supply",
            Menu::Block => "block diagram",
            Menu::Magnetic => "magnetic circuit",
            Menu::Annotate => "annotate",
            Menu::Presets => "presets",
        }
    }

    /// The circuit picker of a flavor.
    pub fn for_flavor(flavor: &str) -> Menu {
        match flavor {
            "equivalent" => Menu::Equivalent,
            "schematic" => Menu::Schematic,
            "logic" => Menu::Logic,
            _ => Menu::Network,
        }
    }

    /// What opening this picker with `space` offers, for the side panel.
    pub fn help(self) -> &'static str {
        match self {
            Menu::Block => "pick a block (it follows the cursor)",
            Menu::Magnetic => "add a winding, flux, Ψ arrow, cross-section or gap",
            _ => "pick a part (it follows the cursor)",
        }
    }

    pub fn entries(self) -> Vec<Entry> {
        let own: &[Entry] = match self {
            Menu::Network => NETWORK,
            Menu::Equivalent => EQUIVALENT,
            Menu::Schematic => SCHEMATIC,
            Menu::Logic => LOGIC,
            Menu::Sources => SOURCES,
            Menu::Electronics => ELECTRONICS,
            Menu::LogicAll => LOGIC_ALL,
            Menu::Meters => METERS,
            Menu::Misc => MISC,
            Menu::Supply => SUPPLY,
            Menu::Block => BLOCK,
            Menu::Magnetic => MAGNETIC,
            Menu::Annotate => ANNOTATE,
            Menu::Presets => return preset_entries(),
        };
        let mut out = own.to_vec();
        // The circuit pickers end with the submenus; a flavor's own key wins on a clash.
        if matches!(self, Menu::Network | Menu::Equivalent | Menu::Schematic | Menu::Logic) {
            for s in SUBMENUS {
                if !out.iter().any(|e| e.key == s.key) {
                    out.push(s.clone());
                }
            }
        }
        out
    }
}

/// Built-in presets, then the user's.
fn preset_entries() -> Vec<Entry> {
    let builtin = presets::PRESETS.iter().map(|p| (p.name.to_string(), p.title.to_string()));
    let own = crate::user_presets::names().into_iter().map(|n| (n.clone(), format!("{n} (yours)")));
    builtin
        .chain(own)
        .zip(PICK_KEYS.chars())
        .map(|((name, title), key)| Entry { key, label: Cow::Owned(title), action: Action::Preset(name) })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Menu; 13] = [
        Menu::Network,
        Menu::Equivalent,
        Menu::Schematic,
        Menu::Logic,
        Menu::Sources,
        Menu::Electronics,
        Menu::LogicAll,
        Menu::Meters,
        Menu::Misc,
        Menu::Supply,
        Menu::Block,
        Menu::Magnetic,
        Menu::Annotate,
    ];

    #[test]
    fn keys_are_unique_and_parts_exist() {
        let block_kinds = ["box", "sum", "gain", "integrator", "tf", "function", "branch", "io"];
        let magnetic_kinds = ["winding", "flux", "arrow", "section", "gap"];
        for menu in ALL {
            let entries = menu.entries();
            for (k, a) in entries.iter().enumerate() {
                assert!(entries[k + 1..].iter().all(|b| b.key != a.key), "{menu:?}: key {} twice", a.key);
                match a.action {
                    Action::Place(kind) | Action::Put(kind) => assert!(
                        lecfig_core::parts::part(kind).is_some() || block_kinds.contains(&kind) || magnetic_kinds.contains(&kind),
                        "{menu:?}: unknown part {kind}"
                    ),
                    _ => {}
                }
            }
        }
    }

    #[test]
    fn every_flavor_reaches_every_submenu() {
        for menu in [Menu::Network, Menu::Equivalent, Menu::Schematic, Menu::Logic] {
            let entries = menu.entries();
            for sub in [Menu::Sources, Menu::Electronics, Menu::LogicAll, Menu::Meters, Menu::Misc, Menu::Supply, Menu::Presets] {
                assert!(entries.iter().any(|e| e.action == Action::Menu(sub)), "{menu:?} lacks {sub:?}");
            }
        }
    }
}
