#!/usr/bin/env bash
# Render the 00-intro clip, in English and Japanese, from the cached audio. No API call unless
# --generate is passed.
#
#   MEDIA_RELEASE=media-N bash video/intro/render.sh
#                                                   # derive figures, time captions, render, encode;
#                                                   # media-N is the release that will hold the files
#   bash video/intro/render.sh --generate [en|ja] [--force]
#                                                   # record the voice with ElevenLabs first (costs
#                                                   # credit; a cached recording is skipped unless
#                                                   # --force)
#
# Writes, per language, the 1080p MP4, the README GIF and its poster:
#   en: video/mp4/00-intro.mp4     video/gif/00-intro.gif     video/gif/00-intro-poster.png
#   ja: video/mp4/ja/00-intro.mp4  video/gif/ja/00-intro.gif  video/gif/ja/00-intro-poster.png
# then records their provenance and sha256 in video/RENDERED.json. The files stay out of git (they
# are release assets and are served by Pages); see video/README.md.
#
# The picture and the mix are rendered by the fframes crate in fframes/ (Rust, pinned toolchain).
# Needs: Rust (rustup), ffmpeg on PATH, node 22 (timing and audio scripts), Python 3.13 with numpy
# (scripts/score.py), curl.
# On Windows the crate links a shared FFmpeg build: set FFMPEG_DIR and LIBCLANG_PATH and put
# "$FFMPEG_DIR/bin" on PATH first (video/README.md, "Rendering").
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
cd "$HERE"
MEDIA_RELEASE="${MEDIA_RELEASE:?set it to the new GitHub release that will hold these renders, such as media-1 (video/README.md)}"

if command -v py >/dev/null 2>&1; then PY=(py -3.13); else PY=(python3); fi
if command -v sha256sum >/dev/null 2>&1; then SHA=(sha256sum); else SHA=(shasum -a 256); fi

if [ "${1:-}" = "--generate" ]; then
  shift
  node scripts/generate-audio.mjs "$@"
fi

# Figures first: they may have moved in the repo since the last render. Then the timing, from the
# cached voice, and the music and effects, synthesised to that timing. None of them calls an API.
"${PY[@]}" derive_figures.py >/dev/null
node scripts/build-timing.mjs
"${PY[@]}" scripts/score.py

# The typefaces: fetched once into fframes/fonts/, each checked against the sha256 in fonts.lock.
mkdir -p fframes/fonts
while read -r SUM FILE URL; do
  case "$SUM" in ''|\#*) continue ;; esac
  F="fframes/fonts/$FILE"
  if [ ! -f "$F" ] || [ "$("${SHA[@]}" "$F" | cut -d' ' -f1)" != "$SUM" ]; then
    curl -fsSL -o "$F" "$URL"
    GOT="$("${SHA[@]}" "$F" | cut -d' ' -f1)"
    if [ "$GOT" != "$SUM" ]; then
      rm -f "$F"
      echo "font $FILE: sha256 $GOT, fonts.lock pins $SUM" >&2
      exit 1
    fi
  fi
done < <(tr -d '\r' < fframes/fonts.lock)   # a Windows checkout may hold CRLF

# One build, then one run per language. cargo runs from the crate so its rust-toolchain.toml applies.
(cd fframes && cargo build --release --quiet)
intro() { (cd "$HERE/fframes" && cargo run --release --quiet -- "$@"); }

mkdir -p out
LN="I=-16:TP=-1.5:LRA=11"
ARTIFACTS=()
for LANG_ in en ja; do
  if [ "$LANG_" = en ]; then SUB=""; else SUB="ja/"; fi
  O="out/$LANG_"     # relative: node reads it below, and node on Windows cannot open a /c/ path
  A="$HERE/$O"       # absolute: for the crate, which runs from fframes/
  mkdir -p "$O"

  # Poster: the command stopped at the gate, the whole idea in one picture.
  POSTER_FRAME=$(node -e "const t=require('./data/timing.$LANG_.json');console.log(Math.round((t.beats.hit+1.4)*30))")
  rm -rf "$O/still"
  intro --lang "$LANG_" --mark frame "$POSTER_FRAME" -o "$A/still"
  mv "$O/still/$POSTER_FRAME.png" "$O/poster.png"
  rm -rf "$O/still"
  intro --lang "$LANG_" render -o "$A/raw.mp4"

  # Loudness: the mix is rendered at its designed levels, which land near but not on -16 LUFS.
  # Two-pass linear loudnorm lifts the whole mix by one constant gain, so the ducking shape is
  # untouched; the picture is copied, not re-encoded.
  ffmpeg -hide_banner -nostats -i "$O/raw.mp4" -af "loudnorm=$LN:print_format=json" -f null - \
    2> "$O/loudnorm.txt"
  MEASURED=$(node -e "
const t=require('fs').readFileSync('$O/loudnorm.txt','utf8');
const j=JSON.parse(t.slice(t.lastIndexOf('{'), t.lastIndexOf('}')+1));
console.log(['measured_I='+j.input_i,'measured_TP='+j.input_tp,'measured_LRA='+j.input_lra,
  'measured_thresh='+j.input_thresh,'offset='+j.target_offset].join(':'));")
  ffmpeg -v error -y -i "$O/raw.mp4" -c:v copy -c:a aac -b:a 160k -ar 48000 \
    -af "loudnorm=$LN:$MEASURED:linear=true" -movflags +faststart "$O/00-intro.mp4"

  # Every frame has to decode. Two renders at once share a scratch folder and damage each other's
  # packets, and the file still opens and plays: never run the languages in parallel.
  BROKEN=$(ffmpeg -v error -i "$O/00-intro.mp4" -f null - 2>&1 | wc -l)
  if [ "$BROKEN" -ne 0 ]; then
    echo "$O/00-intro.mp4 does not decode cleanly ($BROKEN messages); render it again" >&2
    exit 1
  fi

  # README GIF: GitHub strips <video>, so a palette-optimised GIF is the only moving picture that
  # plays inline. It loops the key moments (scripts/gif-cuts.mjs): 640 wide at 8 fps keeps the
  # burned-in captions legible and the file under 5 MB.
  CUTS="select='$(node scripts/gif-cuts.mjs "$LANG_")',setpts=N/FRAME_RATE/TB,fps=8,scale=640:-1:flags=lanczos"
  ffmpeg -v error -y -i "$O/00-intro.mp4" -an \
    -vf "$CUTS,palettegen=stats_mode=diff:max_colors=96" "$O/pal.png"
  ffmpeg -v error -y -i "$O/00-intro.mp4" -i "$O/pal.png" -an \
    -lavfi "$CUTS[x];[x][1:v]paletteuse=dither=bayer:bayer_scale=4:diff_mode=rectangle" \
    -loop 0 "$O/00-intro.gif"
  if [ "$(wc -c < "$O/00-intro.gif")" -ge 5000000 ]; then
    echo "$O/00-intro.gif is over 5 MB: shorten a cut in scripts/gif-cuts.mjs" >&2
    exit 1
  fi

  mkdir -p "$ROOT/video/mp4/$SUB" "$ROOT/video/gif/$SUB"
  cp "$O/00-intro.mp4" "$ROOT/video/mp4/${SUB}00-intro.mp4"
  cp "$O/00-intro.gif" "$ROOT/video/gif/${SUB}00-intro.gif"
  cp "$O/poster.png" "$ROOT/video/gif/${SUB}00-intro-poster.png"
  ARTIFACTS+=("video/mp4/${SUB}00-intro.mp4" "video/gif/${SUB}00-intro.gif" "video/gif/${SUB}00-intro-poster.png")
done

cd "$ROOT"
"${PY[@]}" scripts/check_media.py --update --release "$MEDIA_RELEASE" "${ARTIFACTS[@]}"
ls -l "${ARTIFACTS[@]}"
echo
echo "The renders are not committed. Publish them as $MEDIA_RELEASE before the pin merges (video/README.md):"
echo "  ${PY[*]} scripts/check_media.py --stage out/media"
echo "  gh release create $MEDIA_RELEASE --prerelease --latest=false --title \"Intro clips\" out/media/*"
