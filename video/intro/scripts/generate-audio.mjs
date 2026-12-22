// Record the narration with ElevenLabs, once per language, into audio/. Costs API credit, so it only
// runs behind an explicit flag (render.sh --generate) and skips a recording already cached.
//
//   node scripts/generate-audio.mjs [en|ja] --plan      # what would be sent, and how long it is; no key, no call
//   node scripts/generate-audio.mjs [en|ja] [--force]
//
// Music and effects are not here: scripts/score.py synthesises them, free and the same every time.
//
// The key is read from ../../.env (ELEVENLABS_API_KEY) or the environment. It is held in memory,
// sent only in the xi-api-key header, and never printed, logged or written anywhere.
import {existsSync, readFileSync, writeFileSync, mkdirSync} from 'node:fs';
import path from 'node:path';
import {HERE, AUDIO, LANGS, readScript, narrationText, sha, narrationFile, alignmentFile} from './script.mjs';

const API = 'https://api.elevenlabs.io/v1';

// One model, one call per language, no fallback and no retry: a second attempt is a second charge,
// and that is a person's decision. eleven_v3's stability is a mode, not a dial: 0.5 is "natural".
const MODEL = {model_id: 'eleven_v3', voice_settings: {stability: 0.5, similarity_boost: 0.75, use_speaker_boost: true}};

const VOICES = {
  // The narrator has to sound like someone who knows the subject, not a friendly host.
  // "Klara - Tech Executive & Scientist", a voice-library voice: crisp, articulate and authoritative,
  // a West Coast American woman.
  en: {voice_id: 'KLdWtAstZMPBbfqaBs59', name: 'Klara'},
  // "Konoha - Professional JP Explainer", a native Japanese woman from the voice library, Kanto
  // accent, a calm mid-range voice built for explainers.
  ja: {voice_id: 'T7yYq3WpB94yAuOXraRi', name: 'Konoha'},
};

function apiKey() {
  if (process.env.ELEVENLABS_API_KEY) return process.env.ELEVENLABS_API_KEY.trim();
  const envFile = path.resolve(HERE, '..', '..', '.env');
  if (existsSync(envFile)) {
    for (const line of readFileSync(envFile, 'utf8').split(/\r?\n/)) {
      const m = line.match(/^\s*ELEVENLABS_API_KEY\s*=\s*"?([^"\s]+)"?\s*$/);
      if (m) return m[1];
    }
  }
  throw new Error('ELEVENLABS_API_KEY is not set (looked in the environment and the repo .env)');
}

let calls = 0;
async function post(url, body, key) {
  calls += 1;
  const res = await fetch(url, {
    method: 'POST',
    headers: {'xi-api-key': key, 'content-type': 'application/json'},
    body: JSON.stringify(body),
  });
  if (!res.ok) {
    // The response body never echoes the key, but keep the message short regardless.
    const detail = (await res.text()).slice(0, 400);
    throw new Error(`${url.replace(API, '')} -> HTTP ${res.status}: ${detail}`);
  }
  return res;
}

// Bytes from the API are written only after they prove to be audio: an MP3 starts with an ID3 tag
// or an MPEG frame sync, and nothing here needs more than 20 MB. A proxy error page or a changed
// response shape then fails loudly instead of landing in a committed .mp3.
const MAX_AUDIO = 20 * 1024 * 1024;
function audioBytes(buf, what) {
  const b = Buffer.from(buf);
  const id3 = b.length > 3 && b.toString('latin1', 0, 3) === 'ID3';
  const sync = b.length > 2 && b[0] === 0xff && (b[1] & 0xe0) === 0xe0;
  if (!(id3 || sync)) throw new Error(`${what}: response is not MP3 audio`);
  if (b.length > MAX_AUDIO) throw new Error(`${what}: ${b.length} bytes exceeds the ${MAX_AUDIO}-byte cap`);
  return b;
}

const manifestPath = path.join(AUDIO, 'ASSETS.json');
function loadManifest() {
  return existsSync(manifestPath) ? JSON.parse(readFileSync(manifestPath, 'utf8')) : {};
}
function saveManifest(m) {
  // No timestamp: this file is committed, and a volatile byte makes every diff noise.
  writeFileSync(manifestPath, JSON.stringify(m, null, 2) + '\n');
}

async function voice(key, lang, force) {
  const out = narrationFile(lang);
  const text = narrationText(readScript(lang), lang);
  const m = loadManifest();
  const same = m.narration?.[lang]?.text_sha256 === sha(text);
  if (existsSync(out) && !force) {
    console.log(`  cached  ${path.basename(out)}${same ? '' : '  (SCRIPT changed: pass --force to regenerate)'}`);
    return;
  }
  const v = VOICES[lang];
  const raw = path.join(HERE, 'out', 'raw', `narration.${lang}.${sha(text).slice(0, 12)}.json`);
  if (existsSync(raw)) {
    console.log(`  raw reply for this text is already here, nothing sent: ${path.basename(raw)}`);
  } else {
    const res = await post(
      `${API}/text-to-speech/${v.voice_id}/with-timestamps?output_format=mp3_44100_128`,
      {text, model_id: MODEL.model_id, voice_settings: MODEL.voice_settings},
      key,
    );
    const body = await res.text();
    // What was paid for is on disk before anything looks at it.
    mkdirSync(path.dirname(raw), {recursive: true});
    writeFileSync(raw, body);
    console.log(`  saved   ${path.basename(raw)}, characters billed: ${res.headers.get('character-cost') ?? 'not reported'}`);
  }
  const j = JSON.parse(readFileSync(raw, 'utf8'));
  if (!j.alignment?.characters?.length) throw new Error(`${lang}: no character alignment in the reply (kept in out/raw)`);
  writeFileSync(out, audioBytes(Buffer.from(String(j.audio_base64 ?? ''), 'base64'), 'narration'));
  writeFileSync(alignmentFile(lang), JSON.stringify({alignment: j.alignment}, null, 0) + '\n');
  const m2 = loadManifest();
  m2.narration = m2.narration && !m2.narration.voice_id ? m2.narration : {};
  m2.narration[lang] = {endpoint: 'POST /v1/text-to-speech/{voice_id}/with-timestamps',
    voice_id: v.voice_id, voice_name: v.name, model_id: MODEL.model_id, voice_settings: MODEL.voice_settings,
    text_sha256: sha(text)};
  saveManifest(m2);
  console.log(`  wrote   ${path.basename(out)} + ${path.basename(alignmentFile(lang))}`);
}

const args = process.argv.slice(2);
const picked = args.filter((a) => LANGS.includes(a));
const langs = picked.length ? picked : LANGS;
if (args.includes('--plan')) {
  let n = 0;
  for (const l of langs) {
    const text = narrationText(readScript(l), l);
    const len = [...text].length;
    n += len;
    const have = loadManifest().narration?.[l]?.text_sha256 === sha(text) && existsSync(narrationFile(l));
    console.log(`  ${l}  ${VOICES[l].name}  ${len} characters${have ? ', already recorded' : ''}`);
  }
  console.log(`  ${n} characters in all; nothing was sent`);
} else {
  mkdirSync(AUDIO, {recursive: true});
  const key = apiKey();
  try {
    for (const l of langs) await voice(key, l, args.includes('--force'));
  } finally {
    console.log(`  ElevenLabs calls this run: ${calls}`);
  }
}
