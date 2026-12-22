// Measure the mix the way a listener hears it: render the voice alone and the score (music and
// effects) alone through the same fframes video (its `--stem` flag), then read each. No API call.
//
//   node scripts/measure-mix.mjs [en|ja]
//
// One row per line of narration: the voice, the score under it, how far apart they are, and the
// closest the two come in any 400 ms of that line, which is where an effect would cover a word.
// Exits 1 when a line has less than MIN_UNDER between them, or any 400 ms less than MIN_MOMENT.
import {spawnSync} from 'node:child_process';
import {mkdirSync, readFileSync} from 'node:fs';
import path from 'node:path';
import {HERE, LANGS} from './script.mjs';

const MIN_UNDER = 10; // LU, over a whole line
const MIN_MOMENT = 3; // LU, in any 400 ms in which the voice is speaking

function run(cmd, args, cwd = HERE) {
  const res = spawnSync(cmd, args, {cwd, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024});
  if (res.status !== 0) throw new Error(`${cmd} ${args.slice(0, 3).join(' ')} failed: ${String(res.stderr).slice(-600)}`);
  return res.stderr;
}

/** Momentary loudness (400 ms) of a file, ten readings a second. -> [[end of window, LUFS]] */
function momentary(file) {
  const log = run('ffmpeg', ['-hide_banner', '-nostats', '-i', file, '-af', 'ebur128=framelog=info', '-f', 'null', '-']);
  return [...log.matchAll(/t:\s*([\d.]+)\s.*?M:\s*(-?[\d.]+|-inf|nan)/g)].map((m) => [Number(m[1]), Number(m[2])]);
}
const power = (rows) => {
  const ok = rows.filter(([, l]) => l > -70);
  return ok.length ? 10 * Math.log10(ok.reduce((a, [, l]) => a + 10 ** (l / 10), 0) / rows.length) : -70;
};

const picked = process.argv.slice(2).filter((a) => LANGS.includes(a));
let bad = 0;
for (const lang of picked.length ? picked : LANGS) {
  const tm = JSON.parse(readFileSync(path.join(HERE, 'data', `timing.${lang}.json`), 'utf8'));
  const dir = path.join(HERE, 'out', lang);
  mkdirSync(dir, {recursive: true});
  const level = {};
  for (const stem of ['voice', 'music']) {
    const out = path.join(dir, `stem-${stem}.wav`);
    // The voice stays in the music stem as a silent sidechain, so the score ducks exactly as it
    // does in the finished mix. Run from the crate, so its pinned toolchain applies.
    run('cargo', ['run', '--quiet', '--release', '--', '--lang', lang, '--stem', stem, 'audio', 'render', '-o', out],
      path.join(HERE, 'fframes'));
    level[stem] = momentary(out);
  }
  console.log(`\n  ${lang}   voice  score  apart  closest  line`);
  for (const c of tm.cues) {
    const inside = ([t]) => t - 0.4 >= c.start && t <= c.end;
    const v = level.voice.filter(inside);
    const m = new Map(level.music);
    const V = power(v);
    const M = power(level.music.filter(inside));
    // Only where the voice is speaking: a breath is not a word.
    const near = Math.min(...v.filter(([, l]) => l > V - 8).map(([t, l]) => l - (m.get(t) ?? -70)));
    const fail = V - M < MIN_UNDER || near < MIN_MOMENT;
    bad += fail;
    console.log(`  ${fail ? 'FAIL' : ' ok '} ${V.toFixed(1)}  ${M.toFixed(1)}  ${(V - M).toFixed(1).padStart(5)}  ${near.toFixed(1).padStart(7)}  ${c.text}`);
  }
}
if (bad) {
  console.error(`\n  ${bad} line(s) with the score too close to the voice`);
  process.exit(1);
}
