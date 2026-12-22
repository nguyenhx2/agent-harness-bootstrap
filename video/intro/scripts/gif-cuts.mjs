// The README GIF is a loop of the moments that carry the story, not the whole clip: the picture never
// stops moving, and a whole clip at a readable size is five times over the 5 MB a README can afford.
// Prints the ffmpeg select expression for data/timing.<lang>.json, by the same beats as the picture.
//
//   node scripts/gif-cuts.mjs en|ja
import {readFileSync} from 'node:fs';
import path from 'node:path';
import {HERE, LANGS} from './script.mjs';

const CUTS = [
  [['frame', -0.1], ['frame', 1.2]], // the light on the rein draws the frame
  [['align', 0.9], ['readers', 1.0]], // one spec, for people and AI
  [['approve', -0.4], ['approve', 1.6]], // approved, and only then solid
  [['hit', -0.3], ['hit', 1.4]], // a hook refuses
  [['merge', -0.3], ['merge', 1.7]], // a person merges
  [['commands', 0.4], ['commands', 2.7]], // the harness, the horse, and how to start
];

const lang = process.argv[2];
if (!LANGS.includes(lang)) throw new Error('usage: gif-cuts.mjs en|ja');
const {beats, total} = JSON.parse(readFileSync(path.join(HERE, 'data', `timing.${lang}.json`), 'utf8'));
const at = ([name, plus]) => Math.min(total, Math.max(0, beats[name] + plus)).toFixed(3);
console.log(CUTS.map(([a, b]) => `between(t,${at(a)},${at(b)})`).join('+'));
