// Where every spoken line falls, from how long each one lasts. The picture and the sound follow.
import {readFileSync} from 'node:fs';
import path from 'node:path';
import {HERE} from './script.mjs';

const LEAD_IN = 1.5; // the horse, before the first word
const PAUSE = 0.35; // between two lines of a scene
const GAP = 0.95; // between scenes: the camera travels
const SCENE_LEAD = 0.55; // a scene's picture starts this long before its first word
const TAIL = 4.2; // the end card holds
// Where the picture needs longer than the voice: the light runs down the rein, the documents line
// up, the answer lands, the parts turn solid, the blow is read, the merge leaves the frame.
const PAUSE_AFTER = {'horse.1': 0.5, 'spec.0': 0.3, 'gap.0': 0.3, 'gap.1': 0.5, 'plan.1': 1.3, 'inside.0': 0.6, 'guard.0': 0.8, 'review.1': 1.6, 'run.1': 0.7};

const r = (x) => Math.round(x * 1000) / 1000;

export function place(scenes, lengths, lang) {
  const cues = [];
  const starts = [];
  let t = LEAD_IN;
  let i = 0;
  scenes.forEach((s, n) => {
    if (n) t += GAP - PAUSE;
    starts.push(n ? r(t - SCENE_LEAD) : 0);
    s.cues.forEach((text, k) => {
      cues.push({scene: s.id, text, start: r(t), end: r(t + lengths[i])});
      t += lengths[i++] + PAUSE + (PAUSE_AFTER[`${s.id}.${k}`] ?? 0);
    });
  });
  const total = r(cues.at(-1).end + TAIL);
  const placed = scenes.map((s, n) => ({id: s.id, start: starts[n], end: starts[n + 1] ?? total}));
  cues.forEach((c, n) => {
    const end = placed.find((s) => s.id === c.scene).end;
    c.out = r(Math.min(cues[n + 1]?.start ?? total, c.end + 0.7, end));
  });
  const beats = {};
  for (const [name, at] of Object.entries(JSON.parse(readFileSync(path.join(HERE, 'scripts', 'beats.json'), 'utf8')))) {
    if (name === 'comment') continue;
    const [scene, cue, frac, plus] = at;
    const s = placed.find((x) => x.id === scene);
    const c = cue < 0 ? {start: s?.start, end: s?.start} : cues.filter((x) => x.scene === scene)[cue];
    if (!s || !c) throw new Error(`beats.json: ${name} hangs off ${scene} line ${cue}, which the script does not have`);
    const part = typeof frac === 'object' ? frac[lang] : frac;
    beats[name] = r(c.start + (c.end - c.start) * part + plus);
  }
  return {total, scenes: placed, cues, beats};
}
