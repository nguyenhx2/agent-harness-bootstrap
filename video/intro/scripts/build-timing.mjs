// Turn SCRIPT.md (or SCRIPT.ja.md), the recorded narration and its character alignment into
// data/timing.<lang>.json: when every line is spoken, when every scene starts, when every beat falls
// and which piece of the recording plays where. No API call. Refuses to run when the script has
// changed since the recording, because captions timed against other words are captions that lie.
//
//   node scripts/build-timing.mjs [en|ja]      # default: both
//
// The recording is cut into its lines, always inside a silence, and place.mjs sets them out on the
// timeline with the pauses the picture needs. The voice itself is never sped up.
import {readFileSync, writeFileSync} from 'node:fs';
import {spawnSync} from 'node:child_process';
import path from 'node:path';
import {HERE, AUDIO, LANGS, readScript, narrationText, sha, alignmentFile, narrationFile} from './script.mjs';
import {place} from './place.mjs';

const SILENCE_DB = -40; // silencedetect threshold
const SILENCE_MIN = 0.1; // shortest silence silencedetect reports
const VOICE_LUFS = -16; // where the voice sits; scripts/score.py aims its music at -20

const r = (x) => Math.round(x * 1000) / 1000;

/** Run one ffmpeg audio filter over a file and return what it printed on stderr. */
function analyse(file, filter) {
  const res = spawnSync('ffmpeg', ['-hide_banner', '-nostats', '-i', file, '-af', filter, '-f', 'null', '-'], {
    encoding: 'utf8',
    maxBuffer: 64 * 1024 * 1024,
  });
  if (res.status !== 0) throw new Error(`ffmpeg failed on ${file}: ${String(res.stderr).slice(-400)}`);
  return res.stderr;
}

/** Silences in a file: [[start, end], ...] in seconds. */
export function silences(file) {
  const log = analyse(file, `silencedetect=n=${SILENCE_DB}dB:d=${SILENCE_MIN}`);
  const out = [];
  let s = null;
  for (const line of log.split(/\r?\n/)) {
    const a = line.match(/silence_start: (-?[\d.]+)/);
    if (a) s = Math.max(0, Number(a[1]));
    const b = line.match(/silence_end: ([\d.]+)/);
    if (b && s !== null) {
      out.push([s, Number(b[1])]);
      s = null;
    }
  }
  return out;
}

/** Integrated loudness of a file, in LUFS. */
export function lufs(file) {
  const log = analyse(file, 'ebur128=framelog=quiet');
  const m = [...log.matchAll(/I:\s+(-?[\d.]+) LUFS/g)].at(-1);
  if (!m) throw new Error(`no loudness reading for ${file}`);
  return Number(m[1]);
}

/** Length of a file in seconds. */
function seconds(file) {
  const out = spawnSync('ffprobe', ['-v', 'error', '-show_entries', 'format=duration', '-of', 'csv=p=0', file], {encoding: 'utf8'});
  const n = Number(out.stdout);
  if (!(n > 0)) throw new Error(`no length reading for ${file}`);
  return n;
}

function build(lang) {
  const scenes = readScript(lang);
  const text = narrationText(scenes);
  const manifest = JSON.parse(readFileSync(path.join(AUDIO, 'ASSETS.json'), 'utf8'));
  const a = JSON.parse(readFileSync(alignmentFile(lang), 'utf8')).alignment;
  if (manifest.narration?.[lang]?.text_sha256 !== sha(text) || a.characters.join('') !== text) {
    console.error(`  FAIL  ${lang}: the recording does not speak this script. Record it:`);
    console.error(`        bash render.sh --generate ${lang} --force`);
    console.error(`        or look at the picture without a voice: node scripts/draft-timing.mjs ${lang}`);
    process.exit(1);
  }
  const file = narrationFile(lang);
  const sil = silences(file);
  const st = a.character_start_times_seconds;
  const en = a.character_end_times_seconds;
  let pos = 0;
  const lines = scenes.flatMap((s) => s.cues).map((c) => {
    const i = text.indexOf(c, pos);
    const j = i + c.length - 1;
    pos = j + 1;
    return [st[i], Math.min(en[j], st[j] + 0.3)];
  });
  // The alignment is off by up to half a second around a pause, in either direction. Where the audio
  // says otherwise, the audio wins: the longest silence near where a line should start is the pause
  // before it, so the line starts where that silence ends and the one before ends where it begins.
  const longest = (near) => near.sort((x, y) => y[1] - y[0] - (x[1] - x[0]))[0];
  for (let i = 1; i < lines.length; i++) {
    const [s] = lines[i];
    const gap = longest(sil.filter(([, e0]) => e0 > s - 0.6 && e0 < s + 0.9));
    if (!gap || gap[0] <= lines[i - 1][0]) {
      console.error(`  FAIL  ${lang}: no pause found before line ${i + 1}, near ${s.toFixed(2)}s of the recording`);
      process.exit(1);
    }
    lines[i - 1][1] = gap[0];
    lines[i][0] = gap[1];
  }
  // A line rebuilt from the same recording (scripts/assemble-line.py) plays from a file of its own.
  const made = manifest.narration[lang].assembled;
  const own = made && {i: made.line - 1, file: made.file, length: seconds(path.join(AUDIO, made.file)), ...made.margins};
  if (own) lines[own.i] = [own.lead, own.length - own.tail];
  const t = place(scenes, lines.map(([s, e]) => e - s), lang);
  const gain = r(Math.pow(10, (VOICE_LUFS - lufs(file)) / 20));
  const length = seconds(file);
  const segments = t.cues.map((c, i) => {
    if (own?.i === i) return {file: own.file, from: 0, to: r(own.length), at: r(c.start - own.lead), gain};
    // A little of the silence on either side, never into the next word.
    const lead = Math.min(0.04, i ? Math.max(0, (lines[i][0] - lines[i - 1][1]) / 2) : lines[i][0]);
    const tail = Math.min(0.12, i + 1 < lines.length && own?.i !== i + 1 ? Math.max(0, (lines[i + 1][0] - lines[i][1]) / 2) : 0.12);
    return {file: path.basename(file), from: r(lines[i][0] - lead), to: r(Math.min(length, lines[i][1] + tail)), at: r(c.start - lead), gain};
  });
  writeFileSync(path.join(HERE, 'data', `timing.${lang}.json`), JSON.stringify({
    comment: `Generated by scripts/build-timing.mjs from ${lang === 'en' ? 'SCRIPT.md' : `SCRIPT.${lang}.md`} and audio/${path.basename(file)}. Do not edit.`,
    lang, ...t, segments, speech: t.cues.map((c) => [c.start, c.end]),
  }, null, 2) + '\n');
  console.log(`  timing  ${lang}: ${t.cues.length} lines, ${t.scenes.length} scenes, ${t.total}s`);
}

const want = process.argv.slice(2).filter((a) => LANGS.includes(a));
for (const l of want.length ? want : LANGS) build(l);
const [en, ja] = LANGS.map((l) => readScript(l).map((s) => `${s.id}:${s.cues.length}`).join(' '));
if (en !== ja) {
  console.error(`  FAIL  the scripts do not have the same scenes and lines:\n        ${en}\n        ${ja}`);
  process.exit(1);
}
