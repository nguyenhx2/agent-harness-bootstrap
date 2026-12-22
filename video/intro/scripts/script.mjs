// Parse SCRIPT.md (English) or SCRIPT.ja.md (Japanese) into scenes and caption cues. Shared by the
// generator and the timing build, so the text the voice speaks and the text the captions show are
// the same string by construction.
import {readFileSync} from 'node:fs';
import {createHash} from 'node:crypto';
import {fileURLToPath} from 'node:url';
import path from 'node:path';

export const HERE = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
export const AUDIO = path.join(HERE, 'audio');
export const LANGS = ['en', 'ja'];

// Seconds of picture before the first word, and the end-card hold after the last one.
export const LEAD_IN = 1.0;
export const TAIL = 4.0;

// The narration is one recording per language, played at its natural pace (no tempo change). It is
// cut at every scene boundary, in the middle of the pause the voice already left there, and each
// scene's piece is placed this many seconds later than the one before, so the music has a moment
// to come up between scenes. `lean` continues `safe`'s question, so it gets only a short breath.
export const SCENE_GAP = 1.1;
export const SCENE_GAP_FOR = {lean: 0.3};
export const gapBefore = (id, n) => (n === 0 ? 0 : SCENE_GAP_FOR[id] ?? SCENE_GAP);

export const scriptFile = (lang) => path.join(HERE, lang === 'en' ? 'SCRIPT.md' : `SCRIPT.${lang}.md`);
export const narrationFile = (lang) => path.join(AUDIO, `narration.${lang}.mp3`);
export const alignmentFile = (lang) => path.join(AUDIO, `narration.${lang}.alignment.json`);

// A cue in quotes is the viewer's question. The narrator's own reading of it stays in the cached
// narration, but it is cut out at timing and replaced by the same words in a second voice, recorded
// one question per file, so the question is heard as someone asking rather than as more narration.
export const isQuestion = (cue) => /^["「]/.test(cue);
export const questionFile = (lang, scene) => path.join(AUDIO, `question.${lang}.${scene}.mp3`);
/** The words the second voice speaks: the cue without its quote marks. */
export const questionText = (cue) => cue.replace(/^["「]|["」]$/g, '').trim();

export function readScript(lang = 'en') {
  const md = readFileSync(scriptFile(lang), 'utf8').replace(/\r\n/g, '\n');
  const scenes = [];
  let cur = null;
  for (const line of md.split('\n')) {
    const h = line.match(/^## (\S+)\s*$/);
    if (h) {
      cur = {id: h[1], cues: []};
      scenes.push(cur);
      continue;
    }
    if (line.startsWith('## ')) {
      cur = null; // a heading with spaces ("## On-screen figures") is prose, not a scene
      continue;
    }
    const c = line.match(/^- (.+)$/);
    if (c && cur) cur.cues.push(c[1].trim());
  }
  const spoken = scenes.filter((s) => s.cues.length);
  if (spoken.length < 3) throw new Error(`${path.basename(scriptFile(lang))}: fewer than three scenes parsed`);
  return spoken;
}

// The exact string sent to the voice: every cue, in order, joined by one space.
export function narrationText(scenes) {
  return scenes.flatMap((s) => s.cues).join(' ');
}

// Lines re-recorded one at a time (retakes.json): the narration is one recording per language, and
// changing a sentence in it should not cost, or change, all the others.
export const lineFile = (lang, scene) => path.join(AUDIO, `line.${lang}.${scene}.mp3`);
export function readRetakes(lang) {
  const all = JSON.parse(readFileSync(path.join(HERE, 'retakes.json'), 'utf8'))[lang] ?? [];
  const seen = new Set();
  for (const t of all) {
    if (seen.has(t.scene)) throw new Error(`retakes.json: two ${lang} retakes in ${t.scene}; one per scene`);
    if (!t.recorded.startsWith(t.keep)) throw new Error(`retakes.json: ${lang}/${t.scene}: keep is not the start of recorded`);
    seen.add(t.scene);
  }
  return all;
}
/** Whether a retake needs its own recording, or is only a shorter cut of the one there is. */
export const needsRecording = (t) => t.keep !== t.text;

/** The scenes as narration.<lang>.mp3 speaks them: every retaken cue back in its recorded words. */
export function recordedScenes(scenes, takes) {
  const back = scenes.map((s) => ({id: s.id, cues: [...s.cues]}));
  for (const t of takes) {
    const s = back.find((x) => x.id === t.scene);
    const i = s ? s.cues.indexOf(t.text) : -1;
    if (i < 0) throw new Error(`retakes.json: ${t.scene} has no cue that reads "${t.text}"`);
    s.cues[i] = t.recorded;
  }
  return back;
}

export function sha(s) {
  return createHash('sha256').update(s).digest('hex');
}
