# The intro video

The narrated introduction to **Agent Harness Bootstrap**, in English and Japanese. It is rendered
with [fframes](https://github.com/dmtrkovalenko/fframes) (Rust, MIT), from two ElevenLabs voices, a
music bed and sound effects. Core message:

> Give an AI agent a repo it can actually understand, and a harness it cannot escape.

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

The soul line, then a framing beat - the questions teams putting agents on real work keep asking -
and the seven questions from the README's "The problems it solves". Each is introduced by a short
lead-in, asked by the viewer in a speech bubble and in a second voice, and answered by the mechanism
that handles it: a team that fits (purpose profiles, the main session doing the work with one
read-only reviewer, the other seats opt-in, skills found for the stack and wired to the seat that
needs them); safe without waste (hooks that block in
the shell, a force push to main refused by default, verify-plan, the verification ledger, bounded
review rounds, effort and caps per seat); keys (protect-secrets, env-read redaction); the agentic
loop with ceremony matched to the tier; spec-builder's confirmation sheet and index; the harness-view
desktop app with its live graph and toggles, and the run history; and `harness-view assess` turning
a vague score into a worklist. The app is drawn from its own Slint sources: `fframes/src/app.rs`
takes the theme, the navigation and the pages from `tools/harness-view/crates/hv-app/ui/`, and its
words from the app's strings in both languages, so a change to the app's look is a change to make
there too.
Its length is whatever the timing build measures; `ffprobe` below reads it.

### Retired clips

Clips 01 to 07 were removed. 01 overview, 02 flow, 03 layers and 04 solution went in v1.21.0: they
told the story the intro now tells, in less detail. 05 spec-builder and 06 harness-bootstrap went
with them because they had drifted: 06 showed three modes where there are four and had no purpose
profiles, and 05 drew seven always-on spec sections while saying six. 07 skills and the viewer went
in v1.21.1: it was the last Manim clip, its style no longer matched the intro, and its flow diagram
had fallen behind the harness. The one point only 07 made - Skill Discovery finds skills for the
stack, Skill Wire connects each one to the seat that needs it - now lives in the intro. The Manim
sources (`video/src/`), their self-contained HTML twins (`video/html/`) and `render-all.sh` went
with it, so the intro is the only clip. It was a Remotion composition until v1.24.0, when it was
ported to fframes scene for scene; the timing, the audio and the scripts did not change.

## Where the renders live

The rendered files (about 30 MB) are **not in the repository**. They are published twice, from the
same bytes: as assets of every GitHub release (flat names such as `intro-en.mp4`, under
`releases/latest/download/`) and on GitHub Pages, which serves them at
`https://nguyenhx2.github.io/agent-harness-bootstrap/video/mp4/00-intro.mp4` and the matching
GIF, poster and Japanese paths beside it. Every reference to a render - the README, the site, the deck, this
folder - uses that Pages URL and never a path in the tree, and `scripts/check_media.py` fails when
one does not. `RENDERED.json` pins each file's sha256 and size, so a deploy refuses a file that is
not the one that was rendered.

After a re-render, in this order:

```bash
py -3.13 scripts/check_media.py --update <the six paths under video/>   # pin the new bytes
py -3.13 scripts/check_media.py --stage out/media                       # flat release names
gh release upload <latest tag> out/media/* --clobber                    # before merging the pin
```

The next release carries the assets forward by itself (its publish job downloads them from the
latest release, verifies the pins and attaches them), and the Pages deploy downloads them the same
way (`check_media.py --fetch-tree`) before it uploads the site. Nothing here needs the files to be
committed.

## The README GIF

`00-intro.gif` (with `00-intro-poster.png` as its still) is the intro as a looping GIF, and the
`ja` one (`00-intro.gif` with its own `00-intro-poster.png`) is the Japanese one that `README.ja.md`
embeds. Their published paths are listed in `RENDERED.json`. It exists because **GitHub's markdown sanitiser strips `<video>` tags**: an animated GIF is
the only way to get a moving picture to play inline on the README page itself. Both are rendered by
`intro/render.sh` at 640 wide and 8 fps, which keeps the captions legible and each file under 5 MB.

## The intro: fframes and ElevenLabs

Rendering and audio generation are two separate steps. `video/intro/fframes/` is a Rust crate on
fframes 1.5.0 (MIT) that draws every frame as SVG, lays the text out itself and mixes the cached
audio; `render.sh` drives it. The audio is generated once, by `scripts/generate-audio.mjs`, and only
when asked for (`--generate`, below); a render never calls an API. `out/` and the crate's `target/`,
`target-tmp/` and `fonts/` are gitignored.

- **What the clip reads at render time.** `data/timing.<lang>.json` (the timing build's output),
  `data/figures.json` (`derive_figures.py`'s output), the cached audio in `audio/`, and the three
  typefaces - Inter, JetBrains Mono and Noto Sans JP, the Google Fonts variable fonts - which
  `render.sh` fetches into `fframes/fonts/` and checks against the sha256 pinned in
  `fframes/fonts.lock`. Nothing on screen is typed into the crate except the wording in
  `fframes/src/strings.rs`; every figure comes from `figures.json`.
- **Rendering.** It needs Rust (rustup installs the toolchain `fframes/rust-toolchain.toml` pins),
  ffmpeg on `PATH`, node 22, Python 3.13 and curl. On macOS and Linux fframes downloads its own
  libav on the first build (see its README for the system packages: x264, clang). On Windows it
  links a shared FFmpeg 9.0 build and needs LLVM for bindgen:

  ```powershell
  # BtbN/FFmpeg-Builds, autobuild-2026-10-31-12-59: ffmpeg-n9.0.2-39-g7adfbe40dc-win64-gpl-shared-9.0.zip
  $env:FFMPEG_DIR = "C:\ffmpeg-n9.0.2-39-g7adfbe40dc-win64-gpl-shared-9.0"
  $env:LIBCLANG_PATH = "C:\Program Files\LLVM\bin"
  $env:PATH = "$env:FFMPEG_DIR\bin;$env:PATH"   # the DLLs must be reachable to build and to run
  ```

  Both languages render in well under a minute each once the crate is built. To look at one frame
  rather than render the clip: `cargo run --release -- --lang ja frame 42s -o ../out/frames` from
  `video/intro/fframes/`.

- **`SCRIPT.md` is the single source** of the English clip, and `SCRIPT.ja.md` of the Japanese one
  (same scene ids, same order; the timing build refuses scripts that disagree). Each `##` heading is
  a scene and each `-` line is one caption cue. The narration sent to the voice is the cues joined
  with a space, so a caption can never say what the voice does not. The narration speaks no counts.
  It is written to be spoken: short sentences, contractions in English, plain spoken Japanese.
- **A changed line is recorded alone.** `intro/retakes.json` lists every cue whose words changed after
  the narration was recorded: the recorded words, the new ones, and the leading part of the recording
  that is still true. `--generate lines` records just those, in the narrator's voice, one file per
  line (`audio/line.<lang>.<scene>.mp3`), and the timing build puts each in place of the old reading.
  Until a line is recorded the clip leaves it out, voice and caption both, and holds the picture for
  a moment, so a render never says something that stopped being true. `lines --plan` prints what would
  be sent and how many characters, with no key and no call. Re-recording a whole voice
  (`--generate voice <lang> --force`) covers every change at once; empty that language's list then.
- **Lead-in, question, answer.** After the soul line, the `frame` scene says what is coming. Each
  question scene opens with a short lead-in line ("Next, safety and cost."), shown as a "question
  n of 7" card; then the quoted question is drawn as a speech bubble from the viewer, which docks
  to the top while the answer plays. The bubble's tail is anchored to the avatar and its text wraps
  inside a capped width, in both languages. Icons are
  [Heroicons](https://github.com/tailwindlabs/heroicons) v2.2.0 (MIT, Tailwind Labs), vendored as
  path data in `intro/fframes/src/icons.rs` with the licence beside it.
- **Figures on screen are derived.** `derive_figures.py` reads them with the same helpers
  `scripts/check_numbers.py` uses (plus the tier table, `PURPOSE_FLAGS` and the rubric) into
  `data/figures.json` and a generated block at the foot of both scripts, which `check_numbers.py`
  polices like any other document. `derive_figures.py --check` fails when either is stale.
- **The audio is generated once and cached** in `video/intro/audio/`: the English and Japanese
  narration with their character alignment (`POST /v1/text-to-speech/{voice_id}/with-timestamps`),
  one file per question in a second voice (`question.<lang>.<scene>.mp3`), the music bed
  (`POST /v1/music`) and three sound effects (`POST /v1/sound-generation`). Two voices, so the clip
  is heard as a conversation: the narrator is a woman who sounds like she knows the subject - Klara
  ("Tech Executive & Scientist") for English, Konoha ("Professional JP Explainer", a native Japanese
  speaker) for Japanese - and the viewer who asks each question is a young man, Mark for English
  and Asahi for Japanese, both tagged conversational in the ElevenLabs voice library. The narration
  still records each question too; the timing build cuts that reading out and plays the second
  voice in its place. The generator tries `eleven_v3` first and falls back to
  `eleven_multilingual_v2` (the key cannot list models, so it asks by trying). `audio/ASSETS.json`
  records each voice, the model that answered, every setting and every prompt.
- **Pacing is edited, never sped up.** The voice plays at its own tempo. `scripts/build-timing.mjs`
  finds the silences in the cached narration with ffmpeg, shortens any pause longer than 0.55 s,
  and splits the narration at every scene boundary so the next scene starts a little later and the
  music can come up in between. Every cut falls inside silence, and every caption goes through the
  same time map as the audio it belongs to. Caption starts and ends are snapped to the detected
  edges of the speech, not just the character alignment. The build refuses to run if a script no
  longer matches the recorded narration, or if the music bed is shorter than the clip.
- **The music sits a fixed distance under the voice.** The timing build measures the loudness of
  the voice and of the bed, and sets the music 9 LU under the voice while it speaks and 3 LU under
  it in the gaps, the open and the close; it is never silent. The bed's own build and fall is
  flattened per second from its short-term loudness. The final mix is loudness-normalised to
  -16 LUFS. `node scripts/measure-mix.mjs` renders the voice and the music as separate stems (the
  crate's `--stem voice|music`) and prints both per scene, so the balance can be checked rather
  than assumed.

```bash
bash video/intro/render.sh                              # re-derive figures, re-time, re-render; no API call
node video/intro/scripts/generate-audio.mjs lines --plan # the changed lines and their length; no API call
bash video/intro/render.sh --generate lines             # after editing a cue: record the lines in retakes.json
bash video/intro/render.sh --generate voice en --force  # or the whole English narration again
node video/intro/scripts/measure-mix.mjs                # music vs voice, per scene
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
py -3.13 scripts/check_media.py --update <the six paths listed in RENDERED.json>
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
