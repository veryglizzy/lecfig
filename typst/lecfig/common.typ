// Helpers shared by the renderers: labels, colours, callouts.
#import "@preview/cetz:0.5.2"

#let vec = cetz.vector

// Electrical quantities red, magnetic ones green, as on the lecture slides.
#let palettes = (
  lecture: (core: black, electric: rgb("#d7191c"), magnetic: rgb("#1a9641"), note: black),
  mono: (core: black, electric: black, magnetic: black, note: black),
)

// Labels are Typst markup: text as typed, math between dollars (schema 3). Files of
// older schemas wrote most labels as Typst math; `labeler` picks the right reading.
// A new line typed in the editor (Shift+Enter) is a line break; empty labels are none.
#let breaks(s) = s.replace("\n", " \\ ")
#let lbl(s) = if s == none or s == "" { none } else { eval(breaks(s), mode: "math") }
#let txt(s) = if s == none or s == "" { none } else { eval(breaks(s), mode: "markup") }
#let labeler(data) = if data.at("version", default: 1) >= 3 { txt } else { lbl }

// The compass anchor of a label that faces direction `d`.
#let facing(d) = {
  let names = ("east", "north-east", "north", "north-west", "west", "south-west", "south", "south-east")
  names.at(calc.rem(int(calc.round(calc.atan2(..d) / 45deg)) + 8, 8))
}

// Text placed `rel` away from `to` (a cetz coordinate), with an arrow to it.
#let callout(to, rel, body, name, color: black, arrow: black) = {
  import cetz.draw: *
  content((rel: rel, to: to), text(fill: color, body), name: name, padding: 0.06)
  line(
    name + "." + facing(vec.neg(rel)),
    to,
    stroke: (paint: arrow, thickness: 0.5pt),
    mark: (end: ">", fill: arrow, scale: 0.9),
  )
}

// A voltage arrow from `a` to `b` (numeric points): a flat arc that keeps clear of the
// two points and bulges away from `away` (the middle of the figure; without it, to the
// left of a→b), with its label outside the apex. `bend` is the bulge as a fraction of
// the arc's length (negative: the other way); `offset` moves the whole arrow that far
// out from the line a–b, parallel to it (negative: the other way). Mirrored in the
// editor (`voltage_arc` in circuit.rs).
#let voltage-arrow(a, b, body, bend: 0.1, offset: 0, away: none, color: black) = {
  import cetz.draw: *
  let d = vec.dist(a, b)
  if d < 1e-6 { return }
  let along = vec.scale(vec.sub(b, a), 1 / d)
  let left = (-along.at(1), along.at(0))
  let mid = vec.lerp(a, b, 0.5)
  let side = if away != none and vec.dot(vec.sub(mid, away), left) < 0 { vec.neg(left) } else { left }
  let gap = calc.min(0.2 * d, 0.45)
  let sag = bend * (d - 2 * gap)
  let out = vec.scale(side, offset)
  let (p, q) = (vec.add(vec.add(a, vec.scale(along, gap)), out), vec.add(vec.sub(b, vec.scale(along, gap)), out))
  let apex = vec.add(vec.add(mid, vec.scale(side, sag)), out)
  let stroke = (paint: color, thickness: 0.7pt)
  let tip = (end: "stealth", fill: color, scale: 0.8)
  if calc.abs(sag) < 0.01 { line(p, q, stroke: stroke, mark: tip) } else { arc-through(p, apex, q, stroke: stroke, mark: tip) }
  let beyond = if sag < 0 { vec.neg(side) } else { side }
  content(vec.add(apex, vec.scale(beyond, 0.08)), text(fill: color, body), anchor: facing(vec.neg(beyond)), padding: 0.04)
}

// A current arrow head on the longest segment of a polyline (numeric points), with
// its label beside it. zap 0.6.0's own `wire(i: …)` panics, hence this.
#let current-arrow(points, body, invert: false, color: black) = {
  import cetz.draw: *
  let best = 0
  for k in range(points.len() - 1) {
    if vec.dist(points.at(k), points.at(k + 1)) > vec.dist(points.at(best), points.at(best + 1)) { best = k }
  }
  let (a, b) = (points.at(best), points.at(best + 1))
  if invert { (a, b) = (b, a) }
  let mid = vec.lerp(a, b, 0.5)
  let along = vec.norm(vec.sub(b, a))
  mark(mid, vec.add(mid, along), symbol: ">", anchor: "center", fill: color, stroke: color, scale: 1.1)
  let side = (-along.at(1), along.at(0))
  // Labels go above horizontal wires and left of vertical ones.
  if side.at(1) < -0.5 or side.at(0) > 0.5 { side = vec.neg(side) }
  content(vec.add(mid, vec.scale(side, 0.12)), text(fill: color, body), anchor: facing(vec.neg(side)))
}
