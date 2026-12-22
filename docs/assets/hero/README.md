# The key visual

`key-visual.jpg` (1536x1024) is the picture behind the top of the site, the README banner, the deck
cover and the social preview. It was generated with Codex for this project on 2026-12-22, from a text
prompt only. The horse is the model, the harness is what this project builds, and the hand on the
reins is the person who decides.

| File | Cut from `key-visual.jpg` | Used by |
|---|---|---|
| `hero.webp`, `hero.jpg` | x 440 to 1536, full height, 1096x1024 | the site from 768 px, the deck cover, the README banner, the social preview |
| `hero-phone.webp`, `hero-phone.jpg` | x 440 to 1536, y 0 to 789, 900x648 | the site on a phone |

WebP is saved at quality 76 and JPEG at 74. After a change here, redraw the banners:
`py -3.13 scripts/make_icons.py --banner`. `--check` fails until they match.

## Prompt

> Refined editorial illustration in layered washi-paper cut-out shapes with subtle sumi ink wash and fine paper grain, soft light. Bold and minimal, close-up: the head and neck of a powerful horse in profile facing left, filling the right side, with a finely made bridle and harness in off-white and gold; the reins turn into precise circuit-board traces with small nodes that flow back to the right edge into a calm human hand. Palette: deep navy #0F1A30, cobalt blue #3B6FE0 as the main colour of the horse, light sky blue #8FD0FF, off-white, and one small round off-white moon instead of a sun. Strong silhouette that still reads at thumbnail size. Composition: landscape 3:2. The left 40% of the frame stays dark indigo, quiet and nearly empty, because white title text will be placed there; the subject sits in the right 60%. High craft, no clutter. Absolutely no text, letters, numbers, signage, logos or watermarks. No recognisable real people, no detailed faces. Correct horse anatomy: four legs, natural joints; one correct human hand with five fingers. The harness, bridle and reins must be physically plausible: the reins run from the bit rings to the hand.
