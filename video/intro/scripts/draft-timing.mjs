// A stand-in for the narration, so the picture can be built and judged before a voice is paid for.
// Writes data/timing.<lang>.json from SCRIPT.md / SCRIPT.ja.md with "draft": true and no voice in
// it. English lines are timed by the free Windows voice where there is one (nothing is kept);
// Japanese has no local voice here, so its lines are timed by character count at the pace the
// Japanese narrator measured in the previous recording. A draft is never a release.
//
//   node scripts/draft-timing.mjs [en|ja]
import {readFileSync, writeFileSync} from 'node:fs';
import {spawnSync} from 'node:child_process';
import path from 'node:path';
import {HERE, LANGS, readScript} from './script.mjs';
import {place} from './place.mjs';

const JA_CHARS_PER_S = 6.1; // measured: 165 s cut, narrator Konoha, pauses inside a cue included
const EN_WORDS_PER_S = 2.74; // measured the same way; used where Windows speech is missing

function windowsSpeech(lines) {
  if (process.platform !== 'win32') return null;
  const ps = `$ErrorActionPreference='Stop'; Add-Type -AssemblyName System.Speech
$j = [Console]::In.ReadToEnd() | ConvertFrom-Json
foreach ($l in $j) { $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; $m = New-Object IO.MemoryStream
$f = New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(16000, 'Sixteen', 'Mono')
$s.SetOutputToAudioStream($m, $f); $s.Speak($l); [Console]::Out.WriteLine(($m.Length / 32000).ToString([Globalization.CultureInfo]::InvariantCulture)); $s.Dispose() }`;
  const r = spawnSync('powershell', ['-NoProfile', '-Command', ps], {input: JSON.stringify(lines), encoding: 'utf8'});
  const out = String(r.stdout).trim().split(/\s+/).map(Number);
  // The synthesiser leaves most of a second of silence after a line.
  return r.status === 0 && out.length === lines.length && out.every((x) => x > 0) ? out.map((x) => Math.max(0.6, x - 0.7)) : null;
}

const want = process.argv.slice(2).filter((a) => LANGS.includes(a));
for (const lang of want.length ? want : LANGS) {
  const scenes = readScript(lang);
  const lines = scenes.flatMap((s) => s.cues);
  const spoken = lang === 'en' ? windowsSpeech(lines) : null;
  const len = spoken ?? lines.map((l) => (lang === 'ja' ? [...l].length / JA_CHARS_PER_S : l.split(' ').length / EN_WORDS_PER_S));
  const t = place(scenes, len, lang);
  writeFileSync(path.join(HERE, 'data', `timing.${lang}.json`), JSON.stringify({
    comment: 'A DRAFT by scripts/draft-timing.mjs: estimated line lengths, no narration. Do not edit.',
    lang, draft: true, ...t, segments: [], speech: t.cues.map((c) => [c.start, c.end]),
  }, null, 2) + '\n');
  console.log(`  draft   ${lang}: ${t.cues.length} cues, ${t.scenes.length} scenes, ${t.total}s (${spoken ? 'Windows speech' : 'estimated'})`);
}
