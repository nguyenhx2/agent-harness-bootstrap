# ADR 0007: Graphs are laid out in Rust and drawn with Slint paths

- Status: accepted
- Date: 2026-12-22

## Context

1.x draws the harness on a canvas in JavaScript: a layered Flow view, a force-directed Graph view,
type filters, a trace of the selected node's neighbourhood, badges, and pan and zoom.
`graph-html.py` did the same for the code graph and is dropped (#54); the app is now where
code-graph and docs-graph are viewed. Slint has no canvas and no web view is wanted. ccsk solved
the same problem: its `graph.rs` computes rectangles and SVG path strings, and Slint draws them.

## Decision

1. **Layout is pure Rust in `hv_core::layout`** and knows nothing about Slint. Input: nodes with a
   kind and a measured size, edges with a type. Output: `Layout { nodes: Vec<NodeBox>, edges:
   Vec<EdgePath>, width, height }` in logical pixels, each edge as an SVG path string.
2. **Two arrangements, both deterministic:** `Flow`, the layered columns of 1.x (rules, hooks and
   settings, agents, merge-request gate, human, commands) with barycentric ordering inside a
   column; and `Force`, a spring layout with a fixed seed and a fixed number of steps. The same
   input always gives the same picture, so screenshots and tests are stable. A node the user
   dragged keeps its place (stored per repository with `write_cache`).
3. **Node width** comes from the real font: the page measures two hidden probe texts (Latin and
   Japanese) and the layout multiplies by the label's display width. A label longer than the
   maximum is elided and the full name is in the tooltip.
4. **Drawing.** `ui/graph/canvas.slint` is one component used by the Harness and Maps pages:
   - edges are batched, one `Path` element per style bucket (edge type by normal, dimmed or
     traced), each with one concatenated command string, so a large graph costs a handful of
     elements, not one per edge;
   - nodes are real elements (`for node in visible-nodes`), with an accessible role and label, and
     only the nodes inside the viewport plus a margin are in the model;
   - pan and zoom change two properties; the worker recomputes the visible set, throttled.
5. **Trace.** Selecting a node highlights it, its neighbours and the edges between them, and dims
   the rest. The highlight is a thicker accent stroke with a slow opacity pulse that honours the
   reduced-motion setting. Nothing depends on dashed strokes.
6. **State is never colour alone:** a disabled item has an "off" badge and struck-through text, a
   drifting task a `DRIFT` badge, a hook its event badge.
7. **Maps page.** `.claude/state/code-graph.json` and `.claude/state/docs-graph.json` are adapted
   to the same layout input. A graph too large to read node by node (the threshold is a constant in
   `hv_core::layout`) opens clustered by top-level folder, and a cluster expands on click.
8. **Keyboard.** A search box selects a node by name; arrow keys move along edges; Enter opens the
   detail pane. The same nodes are also reachable as a plain list.
9. The live overlay (ADR 0005) is a second, small model of node ids with a state; it never
   triggers a new layout.

## Consequences

- Layout is unit-tested with golden coordinates and needs no window.
- The canvas is written once. Activity's timeline is a separate component because its geometry is
  time, not topology.
- Free-form canvas effects of 1.x (the marching dash) are replaced, not ported.
- A very large code graph is usable only clustered; that is stated in the page, not discovered.

## Note (2026-12-22)

ADR 0011 replaces point 2: Flow is now Organized, Force is Graph, and three arrangements and the line
styles joined them.
