# The intro video

The narrated introduction to **Agent Harness Bootstrap**, in English and Japanese. It is rendered
with [fframes](https://github.com/dmtrkovalenko/fframes) (Rust, MIT), from an ElevenLabs voice per
language and a score, music and effects together, that a script synthesises. Core message:

> My agent does the work, the harness enforces the rules, and I decide what gets merged.

Every claim is taken from `README.md` and the files it links to. Nothing is invented.

**Watch online** (plays in the browser, no download): <https://nguyenhx2.github.io/agent-harness-bootstrap/video/>
([`index.html`](index.html), served by GitHub Pages). The page has an EN / JA switch (`?lang=ja`
opens the Japanese clip) and a chapter list. The chapters are not typed into the page: it reads the
committed `intro/data/timing.<lang>.json` the clip was rendered with, so a re-scripted or re-timed
intro cannot leave the page seeking to the wrong second.

The clip is captioned, because playback is muted by default. A viewer with no audio can follow the
whole clip from the burned-in captions alone.

| Clip | MP4 (1080p) | Script |
|---|---|---|
| **00 intro** | [`00-intro.mp4`](https://nguyenhx2.github.io/agent-harness-bootstrap/video/mp4/00-intro.mp4), JA [`00-intro.mp4`](https://nguyenhx2.github.io/agent-harness-bootstrap/video/mp4/ja/00-intro.mp4) | [`intro/SCRIPT.md`](intro/SCRIPT.md), [`intro/SCRIPT.ja.md`](intro/SCRIPT.ja.md) |

The story is one command. An agent's `git push origin main --force` flies at `main`, goes straight
through the prompt that forbids it, and stops at a hook, `guard-destructive`. The rest answers where
that hook came from: what builds it (a plan you approve before anything is written), who does the
work around it (the main session, one read-only reviewer, and you), what it looks like in the
harness-view desktop app, how the harness is scored and fixed, and how an update is checked and
undone. Then the same command comes again and is stopped again, and the clip ends on how to start.

The command has `--force` last on purpose: the deny rule in `settings.json` is a literal prefix and
does not match that form, so this is exactly the push only the hook stops (the layers table in the
root `README.md`).

It is one 3D space with seven places in it, and the camera flies between them
(`fframes/src/space.rs`, and `camera()` in `scenes.rs`). The app is drawn from its own Slint sources:
`fframes/src/app.rs` takes the theme, the navigation and the pages from
`tools/harness-view/crates/hv-app/ui/`, and its words from the app's strings in both languages, so a
change to the app's look is a change to make there too. The graph it shows is part of what
`harness-view scan` writes for a freshly scaffolded default harness; no link in it is invented.
The clip's length is whatever the timing build measures; `ffprobe` below reads it.

### Retired clips

Clips 01 to 07 were removed. 01 overview, 02 flow, 03 layers and 04 solution went in v1.21.0: they
told the story the intro now tells, in less detail. 05 spec-builder and 06 harness-bootstrap went
with them because they had drifted: 06 showed three modes where there are four and had no purpose
profiles, and 05 drew seven always-on spec sections while saying six. 07 skills and the viewer went
in v1.21.1: it was the last Manim clip, its style no longer matched the intro, and its flow diagram
had fallen behind the harness. The Manim
sources (`video/src/`), their self-contained HTML twins (`video/html/`) and `render-all.sh` went
with it, so the intro is the only clip. It was a Remotion composition until v1.24.0, when it was
ported to fframes scene for scene. For 2.0.0 it was rewritten and redrawn: the earlier cut answered
seven questions asked in a second voice.

## Where the renders live

The rendered files (about 30 MB) are **not in the repository**. They are published twice, from the
same bytes: as assets of one GitHub release, the one `RENDERED.json` names in `release` (flat names
such as `intro-en.mp4`), and on GitHub Pages, which serves them at
`https://nguyenhx2.github.io/agent-harness-bootstrap/video/mp4/00-intro.mp4` and the matching
GIF, poster and Japanese paths beside it. Every reference to a render - the README, the site, the deck, this
folder - uses that Pages URL and never a path in the tree, and `scripts/check_media.py` fails when
one does not. `RENDERED.json` pins each file's sha256 and size, so a deploy refuses a file that is
not the one that was rendered.

After a re-render, in this order:

```bash
MEDIA_RELEASE=media-N bash video/intro/render.sh                                         # render, and pin the new bytes
py -3.13 scripts/check_media.py --stage out/media                                         # flat release names
gh release create media-N --prerelease --latest=false --title "Intro clips" \
  --notes "The clips the README and the web site show. Nothing to install." out/media/*   # before merging the pin
```

A new render gets a new release, so an older commit still finds its own. It is a pre-release and never
the latest one: the app asks GitHub for the latest release to find its updates. Up to 1.25.0 every software
release carried the clips. The Pages deploy downloads
them (`check_media.py --fetch-tree`) before it uploads the site, and the release workflow checks that it
can. Nothing here needs the files to be committed.

## The README GIF

`00-intro.gif` (with `00-intro-poster.png` as its still) loops the key moments of the intro, and the
`ja` one (`00-intro.gif` with its own `00-intro-poster.png`) is the Japanese one that `README.ja.md`
embeds. Their published paths are listed in `RENDERED.json`. It exists because **GitHub's markdown
sanitiser strips `<video>` tags**: an animated GIF is the only way to get a moving picture to play
inline on the README page itself. Both are cut by `intro/render.sh` at 640 wide and 8 fps from the
beats in `intro/scripts/gif-cuts.mjs`. It is not the whole clip, because the picture never stops
moving and the whole clip would be five times over the 5 MB limit; `render.sh` fails above it.

## The intro: fframes and ElevenLabs

Rendering and audio generation are two separate steps. `video/intro/fframes/` is a Rust crate on
fframes 1.5.0 (MIT) that draws every frame as SVG, lays the text out itself and mixes the cached
audio; `render.sh` drives it. The voice is generated once, by `scripts/generate-audio.mjs`, and only
when asked for (`--generate`, below); a render never calls an API. `out/` and the crate's `target/`,
`target-tmp/` and `fonts/` are gitignored.

- **What the clip reads at render time.** `data/timing.<lang>.json` (the timing build's output),
  `data/figures.json` (`derive_figures.py`'s output), the cached audio in `audio/`, and the three
  typefaces - Inter, JetBrains Mono and Noto Sans JP, the Google Fonts variable fonts - which
  `render.sh` fetches into `fframes/fonts/` and checks against the sha256 pinned in
  `fframes/fonts.lock`. Nothing on screen is typed into the crate except the wording in
  `fframes/src/strings.rs`; every figure comes from `figures.json`.
- **Rendering.** It needs Rust (rustup installs the toolchain `fframes/rust-toolchain.toml` pins),
  ffmpeg on `PATH`, node 22, Python 3.13 with numpy (only `score.py` uses it) and curl. On macOS and Linux fframes downloads its own
  libav on the first build (see its README for the system packages: x264, clang). On Windows it
  links a shared FFmpeg 9.0 build and needs LLVM for bindgen:

  ```powershell
  # BtbN/FFmpeg-Builds, autobuild-2026-10-31-12-59: ffmpeg-n9.0.2-39-g7adfbe40dc-win64-gpl-shared-9.0.zip
  $env:FFMPEG_DIR = "C:\ffmpeg-n9.0.2-39-g7adfbe40dc-win64-gpl-shared-9.0"
  $env:LIBCLANG_PATH = "C:\Program Files\LLVM\bin"
  $env:PATH = "$env:FFMPEG_DIR\bin;$env:PATH"   # the DLLs must be reachable to build and to run
  ```

  Each language renders in a minute or two once the crate is built. To look at one frame
  rather than render the clip: `cargo run --release -- --lang ja frame 42s -o ../out/frames` from
  `video/intro/fframes/`.

- **`SCRIPT.md` is the single source** of the English clip, and `SCRIPT.ja.md` of the Japanese one
  (same scene ids, same order; the timing build refuses scripts that disagree). Each `##` heading is
  a scene and each `-` line is one caption cue. The narration sent to the voice is the cues joined
  with a space, so a caption can never say what the voice does not. The narration speaks no counts.
  It is written to be spoken: short sentences, contractions in English, plain spoken Japanese.
- **Every movement hangs off a spoken line.** `scripts/beats.json` names the moments the picture and
  the sound share (the blow, the approval, the score reaching its next step) and ties each one to a
  line of the script. `scripts/place.mjs` turns them into seconds in `timing.<lang>.json`, and both
  `scenes.rs` and `score.py` read them there, so a sound cannot drift from what it belongs to and
  each language runs at the pace of its own voice.
- **Icons** are [Heroicons](https://github.com/tailwindlabs/heroicons) v2.2.0 (MIT, Tailwind Labs),
  vendored as path data in `intro/fframes/src/icons.rs` with the licence beside it.
- **Figures on screen are derived.** `derive_figures.py` reads them with the same helpers
  `scripts/check_numbers.py` uses (plus the tier table, `PURPOSE_FLAGS` and the rubric) into
  `data/figures.json` and a generated block at the foot of both scripts, which `check_numbers.py`
  polices like any other document. `derive_figures.py --check` fails when either is stale.
- **The voice is recorded once and cached** in `video/intro/audio/`: one narration per language with
  its character alignment (`POST /v1/text-to-speech/{voice_id}/with-timestamps`, `eleven_v3`).
  Klara ("Tech Executive & Scientist") speaks English and Konoha ("Professional JP Explainer", a
  native Japanese speaker) speaks Japanese. The recorder makes one call per language, never retries
  and never falls back to another model, because each of those is a second charge; the raw reply is
  on disk (`out/raw/`) before anything looks at it. `audio/ASSETS.json` records the voice, the model
  and every setting.
- **Pacing is edited, never sped up.** The voice plays at its own tempo. `scripts/build-timing.mjs`
  finds the silences in the recording with ffmpeg, cuts it into its lines, always inside a silence,
  and sets the lines out with the pauses the picture needs. The build refuses to run if a script no
  longer matches the recorded narration. `scripts/draft-timing.mjs` estimates the timing without a
  recording, to look at the picture first; a draft is never a release.
- **One line is assembled.** The English recording ends on "harness dash boot..." and trails off. No
  second take was made: `scripts/assemble-line.py` keeps the line up to "and run" and takes "Harness
  Bootstrap" from line 4 of the same recording, matched in level, over the recording's own room tone.
  It writes `audio/narration.en.start.flac` and a note under `assembled` in `audio/ASSETS.json`; the
  recording itself is unchanged, and a new recording drops the note and the line with it.
- **The score is code.** `scripts/score.py` synthesises the music and every effect from the timing,
  the same way every time and at no cost, into `audio/score.<lang>.wav` (gitignored).
- **The voice stays in front.** The crate lowers the score under each line, and `render.sh`
  normalises the finished mix to -16 LUFS. `node scripts/measure-mix.mjs` renders the voice and the
  score as separate stems (the crate's `--stem voice|music`) and prints the distance between them
  for every line and for the closest 400 ms in it; it fails when an effect comes near a word.

```bash
MEDIA_RELEASE=media-N bash video/intro/render.sh         # figures, timing, score, render; no API call
node video/intro/scripts/generate-audio.mjs --plan       # what a recording would send; no API call
node video/intro/scripts/generate-audio.mjs en --force   # record a changed script again (costs credit)
node video/intro/scripts/draft-timing.mjs                # estimated timing, before a voice exists
node video/intro/scripts/measure-mix.mjs                 # the score against the voice, line by line
```

`--generate` is the only path that calls ElevenLabs. It reads `ELEVENLABS_API_KEY` from the
environment or the repository's `.env` (gitignored), sends it only in the request header, and never
prints or writes it. `render.sh` ends by recording the provenance of all six artifacts in
`video/RENDERED.json`: the English three come from `video/intro/SCRIPT.md`, the Japanese three from
`video/intro/SCRIPT.ja.md`.

## Color grammar (color = meaning, never reassigned)

- **green** (`#2D6A4F` / `#52B788`) - deterministic / free / the harness / control
- **purple** (`#5A189A` / `#9D4EDD`) - the AI model / agent / billed tokens
- **red** (`#9D0208`) - guardrail / a blocked action
- **blue** (`#1D3557` / `#A8DADC`) - the human
- **neutral** (`#495057` / near-white `#F8F9FA`) - artifacts / files

Dark background (`#12141a`). Clean, technical, calm. No emoji. No em-dashes.

## After every render: record the provenance

Figures inside a clip are burned into pixels, so `check_numbers.py` cannot see them in the MP4. It
does read the scripts, generated block of on-screen figures included - but nothing connected a
SOURCE that was right to an ARTIFACT that was stale. A retired clip (`04-solution`) read
"guardrail eval 69/69" on the README for three releases while its own scene source said 107/107;
the number had moved twice and the GIF was re-rendered for neither.

`video/RENDERED.json` closes that gap: it stores the sha256 of the script each shipped artifact was
last rendered from (and, since the renders left the tree, the sha256 and size of the artifact itself), and `scripts/check_media.py` fails CI when a script has moved on without its
artifact. `render.sh` records it as its last step; by hand it is:

```bash
py -3.13 scripts/check_media.py --update --release media-N <the six paths listed in RENDERED.json>
py -3.13 scripts/check_media.py          # must print "ok"
```

## Verify

```bash
# MP4: sane duration + resolution
ffprobe -v error -show_entries format=duration -show_entries stream=width,height out/en/00-intro.mp4   # in video/intro/, after a local render

# The page: the only origins are the repository and the Pages host the renders are served from
grep -niE 'https?://|cdn' video/index.html

# No em-dashes anywhere (should print nothing). U+2014 by escape, so this
# check does not itself contain the character it is looking for.
grep -rnP '\x{2014}' video/index.html video/README.md video/intro/SCRIPT.md video/intro/SCRIPT.ja.md video/intro/fframes/src/
```
