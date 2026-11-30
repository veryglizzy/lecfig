# lecfig user manual

lecfig puts circuits, logic diagrams, block diagrams and magnetic figures (transformers) into Typst notes, fast enough to keep up with a lecture. Each figure is a small JSON file next to your notes. A Typst package draws it, and an editor lets you draw and change it with the keyboard (and the mouse) while the Typst preview of your notes updates live.

There are two ways to get a figure:

- **Write one line in your notes**: generators turn an expression into a figure, e.g. `#sp("R_1 + (R_2 || C_1)")` or `#ode("m y'' + d y' + c y = F")`. No editor needed.
- **Draw it**: `lecfig new` creates a figure file, puts `#fig("fig-07")` into your notes and opens the editor.

Contents: [Installation](#installation) · [Courses and notes](#courses-and-notes) · [The editor](#the-editor) · [Labels](#labels) · [Circuits](#circuits) · [Block diagrams](#block-diagrams) · [Magnetic figures](#magnetic-figures) · [Presets](#presets) · [Generators in Typst](#generators-in-typst) · [Command line](#command-line) · [Figure files](#figure-files) · [Troubleshooting](#troubleshooting)

## Installation

You need Rust (with `rustup target add wasm32-unknown-unknown`), the Typst CLI 0.15.1 and [just](https://github.com/casey/just). Then, in this repository:

```sh
just install
```

That builds the Typst plugin, links the package as `@local/lecfig:0.1.0` into Typst's local package folder, and installs the `lecfig` command to `~/.cargo/bin`.

The editor renders with the packages Typst has already downloaded (zap, fletcher, cetz). On a new machine, compile any document that uses lecfig once with `typst compile` (or open it in the tinymist preview) so they are in the cache.

## Courses and notes

A course is a folder with a `lecfig.toml` marker, a `template.typ` and a `figs/` folder for the figure files:

```sh
lecfig course init ~/notes/et2
```

This also works in a folder that already holds notes; existing files are kept. Lecture files import the template:

```typst
#import "template.typ": *
```

`lecfig lecture --for ~/notes/et2/anything.typ` creates today's file (`2026-11-30.typ`) with that line in it.

The template provides `fig` and the generators. A figure in the notes is one line:

```typst
#fig("rc-filter")                          // figs/rc-filter.json, numbered
#fig("rc-filter", caption: [RC low-pass])  // with a caption
Wie in @fig:rc-filter gezeigt …            // reference it
```

Figures that are wider than the text or taller than the page are scaled down to fit. A figure that is still empty shows as a dashed "figure in progress" box.

**Helix**: four key bindings (`space l n`, `space l b`, `space l p`, `space l e`) create and reopen figures from the line you are on; setup in [helix.md](helix.md). **Other editors**: run the same commands in a terminal, e.g. `lecfig new --for notes.typ` and paste the printed `#fig("…")` line, or `lecfig edit fig-07`.

## The editor

The editor opens in its own window. It shows the figure exactly as Typst draws it, with the cursor and a few marks on top. Every change is saved at once, so the preview of your notes follows along.

- **Cursor**: the red cross. Keys act on what is selected, or else on what is under the cursor, which is outlined in faint red.
- **Side panel** (right): what you are doing and every key that does something right now. It changes with the mode and the selection, so when in doubt, look there. `?` hides and shows it.
- **Status bar** (bottom): the mode, the figure kind, the cursor position, how many items are selected, and messages or Typst errors.
- **Quitting**: `q` or closing the window. A figure with nothing in it is deleted when you quit; remove its `#fig(…)` line too.

### Keys for every figure kind

| Keys | Effect |
| --- | --- |
| `h` `j` `k` `l` / arrow keys | move the cursor (`H J K L`: five steps) |
| `space` | open the picker: parts, blocks, or core items, and presets |
| `.` | pick the same part again |
| `v` / click | select what is under the cursor; `v` again selects the next item lying there |
| `x` / shift-click | add what is under the cursor to the selection (again: the next one; once all are selected, it takes them out again) |
| `Tab` | select the next part, line or item |
| `Esc` | deselect |
| `c` | change the label (see [Labels](#labels)) |
| `m` / drag | move; then `h j k l`, `Enter` drops it, `Esc` puts it back |
| `d` / `Del` | delete |
| `r` / `R` | turn the selection by 90° (counter-clockwise / clockwise) |
| `F` | flip: mirror a part, reverse a two-terminal part or a voltage arrow, and more (the panel says what it does to the selection) |
| `u` / `U`, `Ctrl+Z` / `Ctrl+Shift+Z` | undo / redo (500 steps) |
| `e` | change the expression of a generated figure and regenerate it (changes made by hand are lost; `u` brings them back) |
| `z` | reset the view; the mouse wheel zooms, dragging with the right or middle button (or on empty space) pans |
| `?` | hide or show the side panel |
| `q` | quit |

### Placing

After you pick something in the picker, it hangs on the cursor. Move it with `h j k l` or the mouse, turn it with `r` / `R` (circuits), put it down with `Enter` or a click, or drop it with `Esc`. Parts whose label is their point (terminals and labeled blocks in circuits; generic blocks, inputs and outputs, gains, transfer functions and functions in block diagrams) ask for the label right away.

## Labels

Every label is Typst markup, the same as in your notes:

| You type | You get |
| --- | --- |
| `Regler` | plain text |
| `$R_1$` | math (`$R_(a b)$` for a longer subscript) |
| `Führungsgröße $w$` | text with math |
| `$x^2$`, `$alpha$`, `$Phi$` | superscript, Greek letters by name |
| `$dot(x)$`, `$x'$` | derivatives |
| `$underline(I)$` | phasor, complex quantity |
| `$1/(j omega C)$` | fraction |
| `• Soll-Lage` | bullet point |
| `*fett*`, `_kursiv_` | bold, italic |

- `c` opens the input with the current label selected, so typing replaces it. Shift+Enter starts a new line.
- `Enter` and `Esc` both keep what you typed; `u` undoes it. The figure shows the label while you type.
- New parts come with numbered formula labels (`$R_1$`, `$R_2$`, `$U_1$` …) that continue after the existing ones.
- Emptying the text of a voltage or current arrow removes the arrow.
- A typo in a formula shows as a Typst error in the status bar; the last good picture stays until it is fixed.

## Circuits

### Parts

`space` opens the part picker. Its first page depends on the figure's flavor (set with `lecfig new --flavor`); the other parts are one key further, so every part is reachable from every flavor:

| Flavor | First page |
| --- | --- |
| network (default) | `r` resistor, `c` capacitor, `l` inductor, `z` impedance, `u` voltage source, `i` current source, `g` ground, `n` junction dot, `t` terminal, `b` labeled block, `T` transformer, `B` turn the (empty) figure into a block diagram |
| equivalent | as network, plus `U` / `I` controlled sources |
| schematic | `r`, `c`, `d` diode, `n` npn, `p` pnp, `f` n-MOSFET, `o` op-amp, `g`, `t`, `.` junction dot, `b`, `T` |
| logic | `a` AND, `o` OR, `x` XOR, `n` NOT, `A` NAND, `O` NOR, `X` XNOR, `f` D flip-flop, `t`, `.`, `b` |
| submenus (every flavor) | `s` sources (incl. AC source, battery), `e` electronics (diodes, LED, transistors, op-amp), `&` logic (incl. JK flip-flop, SR latch), `m` meters, `w` switches, fuse, lamp, potentiometer, polarised capacitor, `v` ground, earth and supply, `P` presets |

**Drawing in a chain.** A two-terminal part (resistor, source …) runs two grid units in the direction of the small red arrow at the cursor. `r` / `R` with nothing selected turns that direction. After placing, the cursor sits at the part's end, so the next part continues there: `space u r Enter`, `space r R Enter`, `space c R Enter` draws a source upwards, a resistor to the right and a capacitor downwards. Turning a part you just placed (`r`) moves the cursor to its new end as well.

**Changing parts** (select first, or put the cursor on it):

| Keys | Effect |
| --- | --- |
| `+` / `-` | longer / shorter (two-terminal parts) |
| `F` | reverse a two-terminal part; swap + and − of an op-amp; mirror other parts; switch a junction dot between filled and an open circle (line end) |
| `g` | half grid steps for the cursor and for moving (again: whole steps) |
| `y` / `p` | copy the selected parts / paste them at the cursor |
| labeled block: `+` `-` `>` `<` | taller, lower, wider, narrower |
| labeled block: `]` `[` / `}` `{` | one more / fewer pin on the right / left side |

### Wires

`w` starts a wire at the cursor (or at the pin close to it). Move the cursor; the faint line shows where the next stretch goes.

| Keys | Effect |
| --- | --- |
| `Enter` / click | fix a bend here; on a pin or on another wire the wire ends there |
| `Enter` twice | end the wire here |
| `o` | the corner goes horizontal first or vertical first |
| `Backspace` | take back the last point |
| `Esc` | end the wire here |

Wires snap to pins and arrive at a part's pin from the side it faces. Where three or more connections meet, a junction dot appears by itself. When a part moves, the wires attached to it follow and stay square.

### Voltages, currents and notes

`a` opens the annotations:

| Keys | Effect |
| --- | --- |
| `a u` | voltage arrow. With the cursor on a part, or the part selected: that part's voltage (`$U_1$` for `$R_1$`). With the cursor on a node, a pin or empty space: an arrow from there to a second point. Move the cursor there and press `Enter`, then type the label. |
| `a i` | current arrow on the part or wire under the cursor |
| `a n` / `a t` | junction dot / terminal at the cursor |
| `a .` | text at the cursor |
| `a c` | callout: text with a pointer to what the cursor is on |

So for the voltage across two resistors in series, put the cursor on the top node, `a u`, move down to the bottom node, `Enter`. Between two terminals `a` and `b`: cursor on `a`, `a u`, move to `b`, `Enter`.

A free voltage arrow is a flat arc that keeps clear of the two points and bulges away from the middle of the circuit, with its name outside. Changing it afterwards: `c` edits the text, `F` reverses it, and `m` reshapes it: `k` / `j` bulge it more / less, `l` / `h` move it further from / closer to the line through its two points (e.g. to clear the parts it spans), `Enter` keeps it. On callouts and texts, `m` moves the text. A part's own voltage and current arrows follow the part; `F` on the part reverses it with its arrows. A part's current arrow points in the part's direction (from where it was started to where it ends).

## Block diagrams

Create one with `lecfig new --kind block` (Helix: `space l b`), or turn an empty circuit into one with `space B` (network flavor). Nodes sit on the cells of a grid (columns and rows); lines connect them.

| `space` + | Node |
| --- | --- |
| `g` | generic block, any label (Regler, Strecke, Sensor …) |
| `s` | sum point |
| `k` | gain (`$K$`) |
| `i` | integrator (`∫` or `1/s`) |
| `t` | transfer function (`$G(s)$`) |
| `f` | function block (`$f(dot)$`) |
| `b` | branch point (fork of a line) |
| `e` | input / output: text at the start or end of a line, e.g. `Führungsgröße $w$` |
| `P` | presets |

- **Chains**: a node placed directly to the right of the node placed before connects to it with a line. So `space e Enter` (type the input's name, `Enter`), `space s Enter`, `space k Enter` (name the gain, `Enter`) gives input → sum → gain. Moving the cursor in between ends the chain.
- **Lines**: put the cursor on a node, `w`, move to the target node and press `Enter`. `Enter` on an empty cell adds a bend there, `Backspace` takes it back, `Esc` cancels. Lines can go anywhere through empty cells, e.g. a feedback line one row below.
- **Getting onto a line**: between two neighbouring nodes the cursor stops half-way, on the line; elsewhere it stops on every cell a line passes. On a node, `Tab` selects its lines one after another; elsewhere it walks all lines.
- **Signs at a sum point**: on a line (or with it selected), `+` / `-` sets the sign at its arrow head, `0` removes it. Typing `-` or `+` as the line's name does the same.
- **Forks**: placing a node on a line puts it into the line. A branch point (`space b`) there gives the dot from which a second line can start (`w`).
- **Signal names**: `c` on a line names it (`$e$`, `$u(t)$`).
- `S` switches the integrators between `∫` and `1/s` for the whole figure.

## Magnetic figures

Magnetic figures (iron core, windings, fluxes) come from the generator or a preset, e.g. `lecfig new --preset transformer` (Helix: `space l p` gives the ideal transformer) or `lecfig new --magnetic "N_1 : -N_2"`. Everything sits on the core, so editing changes its parameters instead of free positions.

| Keys | Effect |
| --- | --- |
| `Tab` / click | select the core, a winding, a flux, a cross-section, an air gap or a callout |
| `space` | add `w` a winding on the next free leg, `f` a flux loop, `y` a flux arrow on a leg (Ψ), `s` a cross-section, `g` an air gap |
| `m` | core: resize with `h j k l`; windings, gaps, sections: slide along the leg; fluxes: move the arrow head; callouts: move the text |
| `+` / `-` | core: scale everything; winding: turns drawn; flux: further out / in; gap: wider / narrower |
| `F` | reverse a winding's sense or a flux's direction |
| `a` | add a callout pointing at the selection |
| `c` | change the label (core, winding, flux, callout) |
| `e` | change the generator expression (`N_1 : N_2` → `N_1 : -N_2`) and regenerate |

## Presets

`space P` in the editor opens the presets; on an empty figure that is a quick start. `lecfig new --preset NAME` creates a figure from one, `#preset("NAME")` draws one straight in the notes, and `lecfig presets` lists them.

| Built-in | |
| --- | --- |
| `transformer` | transformer `N_1 : N_2` |
| `ideal-transformer` | ideal transformer with split fluxes, `R = 0`, `P_"Fe" = 0` |
| `magnetic-circuit` | one winding and an air gap |
| `voltage-divider`, `rc-lowpass`, `inverting-amp` | circuits |
| `mass-spring-damper` | ODE `m y'' + d y' + c y = F` as block diagram |

Your own: draw a figure once, then `lecfig presets save NAME fig-07`. It lands in `~/.config/lecfig/presets/`, is listed after the built-in presets, and replaces a built-in one of the same name.

## Generators in Typst

The course template makes these available; outside a course, `#import "@local/lecfig:0.1.0": *`.

| Call | Draws |
| --- | --- |
| `#sp("R_1 + (R_2 \|\| C_1)")` | series (`+`) / parallel (`\|\|`) network. The first letter picks the part: R/G resistor, C capacitor, L inductor, U/V/E voltage source, I/J current source, D diode, S switch, anything else an impedance (`j omega L`). Options: `terminals: false` (no a/b terminals), `loop: true` (closed loop, e.g. with a source). |
| `#ode("m y'' + d y' + c y = F")` | a linear ODE with constant coefficients as a block diagram. Derivatives as `y''` or `dot(y)`. Options: `show-steps: true` (the rearranged equation next to it), `blocks: "laplace"` (1/s instead of ∫), `normalize: "gains"`, `out: "y"` (which variable is the output). |
| `#logic("y = (a and b) or not c")` | gates; `and & ·`, `or \| +`, `xor ^`, `not ~ !`, `nand`, `nor`, `xnor`. |
| `#magnetic("N_1 : N_2")` | transformer or magnetic circuit; `-N_2` reverses a winding. Options: `fluxes: "main" \| "split" \| "none"`, `ideal: true`, `gap: true` (or a label for the gap), `arrows: "consumer"`. |
| `#loop("feedback(C G, H)")` | control loop from block algebra: `A B` series, `A + B` parallel, `feedback(F, H)` negative loop, `feedback(F)` unity loop, `feedback(F, H, +)` positive loop; `[K/(T s + 1)]` for a block with any content. Options: `input: "w"`, `output: "x"`. |
| `#preset("rc-lowpass")` | a preset |
| `#render(json("figs/x.json"))` | a figure file; `fit: false` keeps the natural size |

To finish a generated figure by hand, create it as a file instead: `lecfig new --sp "R_1 + R_2"` (or `--ode`, `--logic`, `--magnetic`, `--loop`; options with `--opt key=value`). In the editor, `e` changes the expression later.

## Command line

| Command | Effect |
| --- | --- |
| `lecfig course init DIR` | make DIR a course (`lecfig.toml`, `template.typ`, `figs/`) |
| `lecfig lecture --for FILE` | create today's lecture file next to FILE |
| `lecfig new [NAME] --for FILE` | new figure (default name: the next `fig-NN`), open the editor, print `#fig("NAME")`. Options: `--kind block`, `--flavor network\|equivalent\|schematic\|logic`, `--sp`/`--ode`/`--logic`/`--magnetic`/`--loop EXPR`, `--opt KEY=VALUE`, `--preset NAME`, `--no-edit`, `--force` |
| `lecfig edit NAME` | open the editor on `figs/NAME.json` (or a path); `--line N --for FILE` takes the `#fig("…")` on line N |
| `lecfig mv OLD NEW` | rename a figure and update `#fig("OLD"` and `@fig:OLD` in the course |
| `lecfig presets` | list the presets; `lecfig presets save NAME FIGURE` saves one of yours |
| `lecfig png FIGURE OUT.png` | render a figure file the way the editor sees it |

Commands find the course by walking up from `--for FILE` (or the current folder) to `lecfig.toml`.

## Figure files

Figures are JSON files in `figs/`, one per figure, written atomically so the preview never reads half a file. They are meant to be edited by the editor, but they are plain text: diff them, keep them in git, or fix something by hand. The format is described in [plan.md](plan.md) ("Data model v1"; files today are schema 3, where every label is Typst markup).

Figures from older lecfig versions are converted when the editor opens them and look the same; until then, the Typst package draws them as before.

## Troubleshooting

| Problem | What to do |
| --- | --- |
| The editor does not open from Helix | Helix shows the reason in its status line; the editor's own output is in `~/.local/state/lecfig/editor.log`. |
| "no lecfig.toml found" | The file is not in a course: `lecfig course init` in its folder (or a folder above). |
| "package not in the local cache" | Compile a document that uses lecfig once with `typst compile`; the editor never downloads. |
| Red Typst error in the status bar | Usually a label: a `$` without its partner, or unknown math. Fix it with `c`, or undo with `u`. |
| The figure in the notes does not update | The editor saves on every change; save the `.typ` file once to make tinymist look again. |
| A part is hard to reach with the cursor | Press `v` again to step through items lying on top of each other, or click it. |
