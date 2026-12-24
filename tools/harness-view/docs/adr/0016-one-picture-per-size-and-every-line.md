# ADR 0016 - A change of the window's size draws one picture, and every line is drawn

- Status: accepted
- Date: 2026-12-23
- Issue: #116
- Amends: ADR 0007, point 4; ADR 0011 (its note of the same day)

## Context

Maximising and restoring the window stutters for the owner, in 2.0.x and in 2.1.0, on Windows 11
with an Intel GPU (femtovg on OpenGL ES 2.0, through winit). And the graph of a large harness opened
without its lines (ADR 0011: above 150 links), which the owner wants on.

**The earlier number was not a release number.** A probe had measured 187 ms for one frame after a
resize. That build had debug assertions on, and with them femtovg calls `glGetError` after every
command: 2,123 calls a frame, 30 to 40 ms of an 80 ms frame. A release build never makes them. So
everything below was measured again with the profile a user gets.

**How it was measured.** `HV_DEV_RESIZE` (`src/dev.rs`, `resize_walk`) gives the window one size
after the other and prints, for every change, when the first frame was drawn, how many frames
followed and how long each took, how often the worker was asked for a view and how many answers
were put on screen. It runs in a release build made with `--features dev`, off screen (the window
stands at -20000, -20000 and is never shown), with the GPU renderer, on a copy of the sample harness
(219 nodes, 511 links), at the scale factor of the owner's screen (1.25), between 1600x1000 and
2560x1392 physical pixels, three times each way. For the phases inside a frame, copies of glow,
femtovg and Slint's renderer with timing spans were patched in; they are not part of this
repository.

**Before (2.1.0), median of three, milliseconds after the size was asked for:**

| Page | First frame | Last frame | Frames | Worker asked | Views shown |
|---|---|---|---|---|---|
| Harness, lines resting (the 2.1.0 default) | 15 / 19 | 38 / 45 | 2 / 2 | 2 / 1 | 2 / 1 |
| Harness, every line | 26 / 16 | 125 / 88 | 3 / 3 | 2 / 1 | 2 / 1 |
| Maps | 9 / 8 | 66 / 66 | 3 / 3 | 1 / 1 | 1 / 1 |
| Plan | 25 / 19 | 265 / 257 | 7 / 8 | 0 | 0 |
| Skills | 13 / 12 | 228 / 243 | 8 / 8 | 0 | 0 |
| Operations | 16 / 13 | 16 / 22 | 1 / 2 | 0 | 0 |
| Tools | 16 / 8 | 16 / 8 | 1 / 1 | 0 | 0 |
| Assess, Activity, Compare, Settings, About | 6 to 8 | 6 to 18 | 1 / 1 to 2 | 0 | 0 |

Each cell is "maximised / restored". The longest single frame was 47 ms (Harness with every line,
restoring, once); the first maximise of a run costs up to 55 ms on Plan, because the letters of the
rows that come into view are drawn for the first time.

What the numbers say:

1. **No single frame is the stutter.** In a release build a frame of the largest page takes 10 to
   30 ms at 2560x1392, of which Slint's walk over the items is 5 to 25 ms and the OpenGL calls 2 to
   7 ms.
2. **The graph was drawn two or three times, each time differently.** The rows and the gaps of an
   Organized picture follow the size of its canvas (ADR 0011), and the layout is made by the worker.
   So a change of size ran like this: the canvas fitted the picture of the old size to the new one
   and drew it; 16 ms later (the throttle of a pan) it told the worker its size; the worker
   answered with the picture for that size; the canvas fitted that, which moved the view, so it
   asked again for the nodes of the new view; the second answer was drawn. Three pictures in 90 to
   140 ms, and the first one was wrong. This is a jump a person sees, and it is in every 2.x.
3. **A page with a scroll bar draws for a quarter of a second after every change of size.** The
   thumb of the std-widgets scroll bar (fluent style) animates its length for 150 ms, and the GPU
   renderer draws the whole window for every step. Nothing but the thumb moves.
4. **The lines are cheap on the GPU.** With all 511 links the frame makes 5,055 draw calls instead
   of 2,400 and takes about as long (see below).
5. **The software renderer is different**: a frame with the 511 lines takes 230 to 320 ms there.
6. **From the third frame in a row on, every frame waited 30 to 36 ms inside one OpenGL call** (the
   first one that has to wait for the driver). The first two never did, and the size of the window
   made no difference, so this is the pace at which a window that is not on screen is presented,
   and not work. On a screen it should be one refresh. This could not be measured without showing
   a window.
7. **About one change of size in eight, the system took 100 to 490 ms to accept the size.** The
   time passes inside the call that sets the size (`SetWindowPos`), before any code of this program
   runs: 11 of 96 changes with the 2.1.0 build and 10 of 96 with the build of this ADR, on the About
   page, which draws in 3 ms, and with the software renderer too. It was measured while other
   builds kept the machine busy, on a window that is off screen, so it may be the load, the place of
   the window, or what the owner sees. The tables leave that time out; `HV_DEV_RESIZE` prints it as
   `set=`. A second try to measure it on a quiet machine found none: for 40 minutes a compiler was
   always running, and 40 changes taken meanwhile, at about a quarter of the processor in use, had
   15 slow ones (53 to 462 ms). So the share rose with the load here, which does not say that a
   quiet machine has none.

## Decision

1. **A change of the canvas's size asks the worker at once and waits for the answer**
   (`src/viewport.rs`), up to 50 ms, before the frame is drawn. Slint runs the handlers of a changed
   size before it draws, so the answer is on screen in the first frame at the new size. A worker
   that did not answer in time is not waited for again until it has answered. A pan or a zoom
   still asks once a frame and never waits.
2. **The worker makes a picture that will be fitted for its fitted view**
   (`hv_core::layout::fitted`, `harness::Look::shown_fit`). It knows the `fit_key` of the picture on
   screen; when a build gives another, the canvas is going to fit it, so the nodes and lines are
   chosen for the view that fit gives and not for the stale one the canvas asked with. The view says
   which viewport it was made for, and the canvas does not ask for that again. One question, one
   answer.

   The fitted view is the one the canvas ends on, so it includes the pan that brings the selected
   node on screen (`reveal` in `canvas.slint`, and the same arithmetic in `layout::fitted`). And a
   question counts only until its answer is here: the view says which question it answers
   (`View::asked`), `viewport::shown` drops that question, and from then on only the picture says
   what is on screen. The first version of this decision did neither. A node selected at the far
   end of a graph wider than its canvas made the canvas fit and then pan to it; the worker had
   built the picture for the fit without the pan, and the canvas, which had asked for the right
   place, took that question for answered and never asked again. The column of the selected node
   was drawn empty, with its heading and the ends of its lines (found on the sample, 1440 x 2600,
   `skill:cloudflare` selected).
3. **Every line is drawn by default** (ADR 0011, note). `layout::quiet` no longer counts the
   links: a graph rests only when the user chose it, or with the software renderer above 150 links.
4. **`--features dev`** lets a release build read the development variables, for measuring only.
   No workflow builds with it.
5. **The traced lines pulse through one property of the canvas** (`lit` in `canvas.slint`), not
   through an animation on every line. With the answer arriving in the same pass as the size, the
   animation on the lines started with every new set of them: 16 frames in 707 ms after the first
   maximise, in which nothing moved.
6. **The scroll bar is ours, and nothing in it animates** (`ScrollBar` and `ScrollView` in
   `ui/common/scroll.slint`). The animation is inside std-widgets and cannot be switched off from
   outside, so the view is a `Flickable` with a bar of our own, and the list of the Harness page, a
   std-widgets `ListView` for the sake of its rows, hides its bar and gets ours. The look is the
   Fluent one, from tokens (`Theme.scroll-thumb`, `Theme.scroll-track`): a thumb of 2px, 3px on the
   dark theme, 6px with a track and two arrows under the pointer, which now widens at once and not
   over 150 ms. The wheel, a drag from anywhere on the bar and the arrows do what they did. The
   first version of this ADR left the animation in; the owner kept seeing the stutter.

   Still std-widgets, with the animated thumb: the `TextEdit` of three dialogs, and any `ListView`
   that shows its own bar, which the test below refuses.
7. **A Markdown table has round corners without a rounded clip** (`Table` in
   `ui/parts/markdown.slint`). The GPU renderer draws what a rounded clip holds into a picture of
   its own, as large as all of it, and does so again whenever something in it changes, a width for
   one. The tab "The plan as written" of the sample holds a table of 127 rows: a frame after a
   change of size took 29 to 54 ms (55,000 to 59,000 OpenGL calls) whenever the top of that table
   was in view, against 6 ms when it was not, and the table itself came out black in the pictures
   taken with the GPU renderer, before and after the table learned to fit its pane (#118). The
   software renderer drew it, which is why no picture of the documentation shows it. Now the frame
   only draws its border, the rows are clipped by the square `Flickable` they already stood in,
   and the first and last cell of the heading round their own outer corner. The renderer then
   leaves out the rows that are not on screen: 9 to 11 ms a frame, 1 frame, and the table is drawn.
   Long Markdown is not cut into the part in view beyond that: with the clip gone no frame is over
   50 ms, and laying out only a part would need the height of text that has not been laid out.

   Other rounded clips remain (the detail panel, the cards of a table pane, a form's field): each
   holds what fits its pane, not a whole file.

## Consequences

**After, same walk, same machine, median of three:**

| Page | First frame | Last frame | Frames | Worker asked | Views shown |
|---|---|---|---|---|---|
| Harness, every line (now the default) | 34 / 33 | 34 / 33 | 1 / 1 | 1 / 1 | 1 / 1 |
| Harness, every line, second run | 31 / 20 | 31 / 20 | 1 / 1 | 1 / 1 | 1 / 1 |
| Harness, lines resting by choice | 23 / 22 | 23 / 22 | 1 / 1 | 1 / 1 | 1 / 1 |
| Harness, every line, scale factor 1 | 26 / 20 | 26 / 20 | 1 / 1 | 1 / 1 | 1 / 1 |
| Maps | 6 / 7 | 6 / 7 | 1 / 1 | 1 / 1 | 1 / 1 |
| Plan, std-widgets scroll bar | 14 / 14 | 235 / 231 | 7 / 8 | 0 | 0 |
| Plan, our scroll bar (decision 6) | 25 / 18 | 25 / 18 | 1 / 1 | 0 | 0 |
| Skills, std-widgets scroll bar | 10 / 7 | 231 / 221 | 8 / 8 | 0 | 0 |
| Skills, our scroll bar | 11 / 9 | 11 / 9 | 1 / 1 | 0 | 0 |
| Harness as a list, 375 and 420 wide, std-widgets bar | 9 / 5 | 217 / 234 | 8 / 8 | 0 | 0 |
| Harness as a list, our scroll bar | 15 / 9 | 15 / 9 | 1 / 1 | 0 | 0 |
| Operations | 13 / 9 | 13 / 16 | 1 / 2 | 0 | 0 |
| Tools | 10 / 8 | 10 / 8 | 1 / 1 | 0 | 0 |
| Assess, Activity, Compare, Settings, About | 4 to 9 | 4 to 11 | 1 / 1 to 2 | 0 | 0 |

- The graph is drawn once for a size, with the picture of that size: one question to the worker,
  one answer, one frame, where 2.1.0 with every line drew three frames over 88 to 125 ms. Of the
  first frame, the wait for the worker is 5 to 10 ms on the Harness page and 1 ms on Maps.
- **The aim of 33 ms to the first frame** is met on every page in the median, and missed by the
  first maximise of a run on the Harness page (35 to 53 ms), where the names of the nodes that come
  into view are drawn for the first time. At scale factor 1 that frame took 49 ms.
- **No second jump** on Harness and Maps: the test below holds the picture still after its first
  frame.
- **With our scroll bar every page draws one frame for a change of size**, where Plan, Skills and
  the list of the Harness page drew seven or eight over a quarter of a second. The rows with our
  bar were measured later, after the merge of other branches and while other builds ran, so
  their milliseconds do not compare with the rows above them: that one frame was 3 to 8 ms longer
  than the first frame before, and how much of that is the bar, the merge or the machine was not
  separated. The count of frames does not depend on any of them.
- **Every line costs about a millisecond of a frame while the graph moves**: a walk of 120 frames
  that zooms and pans at 2560x1392 has a median frame of 8 to 10 ms with all 511 lines and 7 to 9 ms
  without, and a longest frame of 31 to 40 ms against 27 to 35 ms, three runs each. With the
  software renderer the longest frame is 176 ms with the lines and 55 ms without, which is why it
  keeps the rule of 150.
- A worker that takes longer than 50 ms is not waited for: that size change draws the picture of
  the old size fitted to the new one first, as 2.1.0 always did, and the answer follows.
- While the UI thread waits it does nothing else, for at most 50 ms and only on a change of the
  canvas's size. It does not wait while it already holds the application state (`state::busy`).

**What turns red when it comes back.** Counts, not milliseconds:

- `ui_tests::a_change_of_size_asks_the_worker_once_and_draws_one_picture` runs a real worker against
  the window of the testing backend, changes the size four times and holds that the worker was asked
  once, that its one answer was shown before the first frame, and that the picture is the same
  300 ms later. Seen red with the wait taken out (answers shown before the first frame: 0, not 1).
- `ui_tests::the_graph_on_screen_is_that_of_the_view_on_screen_after_any_order_of_changes` runs a
  real worker on a fixture grown wider and taller than the window, and goes through every order of
  three of six changes (a selection, the detail panel, the window's size, a move, a zoom, another
  arrangement), with the worker at three speeds: the window at rest after each change; the worker
  slow, so that its answers come when all three changes are made and a change of size is not waited
  for; and those late pictures handed over the newest first. After each order the window must come
  to rest with no question open, and the worker is asked beside the window for exactly the view on
  screen: its answer must be made for that view, and every node of it that reaches into the canvas
  must be drawn, at the place this arrangement gives it. Then the same on Maps, and in two folders
  in two tabs. Seen red with both halves of the correction taken out (the picture was for the left
  end, the canvas 459 units to the right), and with the question kept after its answer. With only
  the selection left out of the fitted view it stays green, because the canvas then asks a second
  time; that half is held by
  `view::harness::tests::a_fitted_picture_is_built_where_the_selection_is`, seen red.

  "At rest" is a stated condition and no length of time. The worker takes its mail in order and
  answers in order, so the test sends it a question that changes nothing (the menu of the canvas)
  and reads until that answer: everything sent before is answered by then. The window is at rest
  after a round in which no picture came and no question is open. The first version waited three
  quiet rounds of a few milliseconds instead, and on a slow CI machine called the window at rest
  before the worker had answered a change of arrangement: its own question then got the picture of
  that change, made for the fitted view, and the test failed with "the worker made the picture for
  another view than the one on screen". Declaring rest before the worker's answer gives that same
  failure in the first order, every time; the app was right, and is also right with the slow and
  the out-of-order worker above.
- `ui_tests::the_lines_of_the_graph_carry_no_animation_of_their_own` reads `canvas.slint`: the
  testing backend does not say that an animation runs, so the source is what is held. Seen red with
  the animation put back on the lines.
- `view::harness::tests::a_picture_that_will_be_fitted_is_built_for_its_fitted_view` holds that the
  worker builds for the fitted view. Seen red with that taken out.
- `layout::tests::a_graph_rests_without_lines_only_when_asked` holds the default. Seen red with the
  rule of 150 put back.
- `ui_tests::no_scroll_bar_animates` reads every file of `ui/`: `common/scroll.slint` has no
  animation, no file takes the std-widgets `ScrollView`, and a file with a std-widgets `ListView`
  hides its bar. Seen red with an animation put back on the bar.
- `ui_tests::a_page_scrolls_by_the_wheel_and_by_a_drag_on_its_bar` holds what the bar does.
- `ui_tests::a_markdown_table_is_not_drawn_through_a_rounded_clip` reads `markdown.slint`. Seen red
  with the clip put back.

**Proven here, and not.** Proven, off screen, with the release profile and the GPU renderer: the
counts above and the times inside the program. Not proven, because it needs the window on a screen,
which only the owner can look at: that maximising and restoring no longer looks like a stutter. The
animation Windows plays when a window is maximised, the pace at which frames reach the screen
(point 6) and the slow `SetWindowPos` (point 7) are outside this program and were not changed. If
the stutter remains after this, point 7 is the first thing to measure on screen, with
`HV_DEV_RESIZE` in a `--features dev` build on a visible window.
