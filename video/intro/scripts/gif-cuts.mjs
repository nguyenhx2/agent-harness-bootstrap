// The README GIF is a loop of the moments that carry the story, not the whole clip: the picture never
// stops moving, and a whole clip at a readable size is five times over the 5 MB a README can afford.
// Prints the ffmpeg select expression for data/timing.<lang>.json, by the same beats as the picture.
//
//   node scripts/gif-cuts.mjs en|ja
import {readFileSync} from 'node:fs';
import path from 'node:path';
import {HERE, LANGS} from './script.mjs';

const CUTS = [
  [['hit', -1.3], ['hit', 2.2]], // the push, stopped
  [['exit', -0.6], ['exit', 1.5]], // by a hook, named
  [['select', -0.9], ['select', 1.5]], // the same hook in the app
  [['check1', -0.7], ['check1', 1.0]], // the score climbs
  [['check2', -0.3], ['check2', 1.3]],
  [['run', -0.2], ['run', 2.0]], // how to start
];

const lang = process.argv[2];
if (!LANGS.includes(lang)) throw new Error('usage: gif-cuts.mjs en|ja');
const {beats, total} = JSON.parse(readFileSync(path.join(HERE, 'data', `timing.${lang}.json`), 'utf8'));
const at = ([name, plus]) => Math.min(total, Math.max(0, beats[name] + plus)).toFixed(3);
console.log(CUTS.map(([a, b]) => `between(t,${at(a)},${at(b)})`).join('+'));
