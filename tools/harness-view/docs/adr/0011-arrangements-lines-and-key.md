# ADR 0011: Five arrangements, four line styles, folded types and a Key

- Status: accepted
- Date: 2026-12-22
- Amends: ADR 0007, point 2

## Context

The Harness page had two tabs for the same graph, Flow and Force, a text row with "+", "-", "Fit"
and "Reset positions", and nothing that said what a colour, a badge or an edge means. The owner
asked for what the Activity graph of ccsk has (its ADR 0074): a floating toolbar, a choice of
arrangement and of line style, expand and collapse, and a Key.

## Decision

1. **One Graph view beside List.** How the graph is arranged is a choice inside it, not a page.
2. **`Arrangement`** has five values, all pure functions of the graph, the font metrics and the
   dragged places (no clock, no random number):
   - `Organized`: the columns of Flow, unchanged.
   - `Hierarchical`: rows from the top down. Cycles are broken in input order, a row too long for
     reading is broken into lines, and nodes with no link sit under the rest.
   - `MindMap`: the last selected node in the middle, or the node with the most links, and a tree of
     its links on both sides. Links outside the tree are drawn too.
   - `Graph`: the springs of Force, unchanged.
   - `Free`: every node stays where it was put. The first Free picture is the one on screen; a node
     that appears later is placed beside what it is linked to and then stays there as well.
3. **`LineStyle`** has four values: `Curved`, `Elbow`, `Rounded` and `Straight`. A style never moves a
   node. Lines run behind the nodes. The turns of an elbow keep to the gaps between columns or rows; apart
   from that no line steers around a node.
4. **What is remembered.** The arrangement per repository, the line style for every graph
   (`Config::graph_lines`), dragged places per repository and arrangement: a place chosen in one
   picture means nothing in another. "Arrange again" forgets those of the current arrangement.
5. **Expand and collapse all fold node types.** A folded type is one card with its colour and its
   count, and the edges to its nodes end at the card. A type is what the reader already knows from
   the legend, and it is the only grouping every harness has. A type with one node is not folded.
   The list, the search and the counts still see every node; a match marks its card, and choosing it
   opens the card. A button with nothing left to do is disabled.
6. **The toolbar floats in a strip under the graph** in which no node is drawn, so it cannot cover
   one. In a narrow panel it drops its words and the hints get a line of their own. The Maps page
   has the same toolbar without Free, folding and the Key, which mean nothing there.
7. **The Key comes from the tables that draw the graph** (`hv_core::view::key`): `LEGEND_ORDER`,
   `EVENT_BADGES`, `TONES`, `STYLES`, `EDGE_TYPES`. Its samples are drawn by the graph's own
   components. A test compares it with the model's types and with what the fixtures draw, and fails
   for a mark with no sentence.

## Consequences

- The columns and the springs keep their golden files; the other arrangements have their own.
- A new node type, badge or edge type needs a sentence in `key.rs` in two languages before the tests
  pass.
- In a dense harness the mind map shows many links that are not part of its tree. Selecting a node
  fades them, and folding types removes most of them.

## Note (2026-12-23): every line is drawn until the user rests the graph

2.1.0 drew no line of a graph with more than 150 links until a node was pointed at
(`layout::QUIET_ABOVE`), and the eye button of the toolbar brought them all. The reason was their
cost. ADR 0016 measured it: on the GPU renderer the lines of the 511-link sample cost about one
millisecond of a ten-millisecond frame, because the scene holds only the lines that cross the canvas
and each style is one path.

So the decision is now:

8. **Every line is drawn by default**, whatever their number. The eye button rests the graph, which
   then draws only the lines of the node pointed at or selected, and "Show all" brings them back. A
   choice the user made (`Config::graph_all_lines`) is kept, in both directions.
9. **The software renderer is the exception.** It draws a frame with the 511 lines in about a quarter
   of a second, so with it a graph of more than 150 links (`layout::MANY_LINES`) still rests until
   the user asks for the lines, and hides them while the graph moves, as before.
