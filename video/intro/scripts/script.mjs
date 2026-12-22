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

export const scriptFile = (lang) => path.join(HERE, lang === 'en' ? 'SCRIPT.md' : `SCRIPT.${lang}.md`);
export const narrationFile = (lang) => path.join(AUDIO, `narration.${lang}.mp3`);
export const alignmentFile = (lang) => path.join(AUDIO, `narration.${lang}.alignment.json`);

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

// The exact string sent to the voice: every cue, in order. English cues are joined by one space,
// Japanese ones by nothing, as each language is written.
export function narrationText(scenes, lang) {
  return scenes.flatMap((s) => s.cues).join(lang === 'ja' ? '' : ' ');
}

export function sha(s) {
  return createHash('sha256').update(s).digest('hex');
}
