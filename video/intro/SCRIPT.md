# 00 intro - script and captions

The narration, the burned-in captions and the scene cuts of the English intro clip (`00-intro.mp4`) all come from
this file. The Japanese clip (`00-intro.mp4` in the `ja` folder) comes from `SCRIPT.ja.md` the same way,
with the same scene ids. Each `##` heading is a scene; each `-` line under it is one caption cue,
spoken in order. The narration sent to the voice is the cues joined with a space, so a caption can
never say something the voice does not.

The clip is built as pain-point bubbles. After the soul line, `frame` says what is coming. Each
question scene then opens with a short lead-in line, spoken over a "question n of 7" card; the
quoted cue after it is the question a team actually asks, drawn as a speech bubble; and the cues
after that are the mechanism that answers it. The quote marks are what tells the composition which
cue is the question, and they also decide who speaks it: the narrator (Klara) answers, but the
question is heard in a second voice (Mark), recorded on its own (`audio/question.en.<scene>.mp3`)
and put in place of the narrator's reading of it, so the clip sounds like someone asking and
someone replying. The questions mirror the seven sections of "The problems it solves" in
`README.md`; `safe` and `lean` are the two halves of the second one.

It is written to be spoken, not read: short sentences and contractions. The voice is never sped
up; `scripts/build-timing.mjs` only shortens long pauses and opens a short gap between scenes, so
the music can come up.

`scripts/build-timing.mjs` reads this file together with the character alignment the voice came
back with and the silences in the cached audio, and writes `data/timing.en.json`: one start and end per cue, one start per scene. Edit a
cue and the cached narration no longer matches; the timing build refuses to run until the change is
listed in `retakes.json`, which records that one line (`bash render.sh --generate lines`), or the
whole voice is regenerated (`bash render.sh --generate voice --force`). A listed line that is not
recorded yet is left out of the clip, words and caption both.

Every claim is taken from `README.md`, `harness-bootstrap/assets/claude/hooks/README.md`,
`tools/harness-view/README.md`, `tools/harness-view/RUBRIC.md` and
`spec-builder/reference/agentic-loop.md`. A mechanism that needs an intake flag is either named
with its flag on screen (`hooks_strict`, `long`) or left out of the narration. The narration
deliberately speaks no count: counts move between releases, and a figure baked into a voice cannot
be re-derived. The figures shown on screen are listed in the generated block at the bottom.

Icons are Heroicons v2.2.0 (MIT, Tailwind Labs), vendored as path data in
`fframes/src/icons.rs` with the licence beside it in `fframes/src/icons.LICENSE`.

## open

- Give an AI agent a repo it can actually understand,
- and a harness it can't escape.

## frame

- Teams putting agents on real work keep asking the same few questions.
- Here they are, with what answers each one.

## team

- First, the team.
- "I want an agent team that fits my project."
- harness-bootstrap reads your code first, then asks what the repo is for: code, research, strategy, or docs.
- The main session does the work. A read-only reviewer checks the risky changes. The rest of the team is opt-in.
- It finds skills that match your stack, and wires each one to the seat that needs it.

## safe

- Next, safety and cost.
- "I want it safe, without it overthinking or burning tokens."
- Hooks block in the shell, so no model gets a say.
- A force push to main? Refused, by default.

## lean

- verify-plan reads the diff and asks only for the checks it needs.
- The ledger won't re-review what already passed, and review rounds are capped.
- Every seat pins its model, effort and tools.

## keys

- Then, secrets.
- "I'm worried about leaking keys."
- protect-secrets blocks reads of env files and keys.
- env-read runs a command with the values loaded, and redacts them from the output.

## loop

- Now, how the work flows.
- "Traditional SDLC makes every task a struggle, and AI-DLC ends up half-hearted."
- Here the spec is the oracle of one loop: requirement, task, implement, verify, review, done.
- Ceremony follows the change: a small edit stays inline, a schema change gets the guarded flow.

## spec

- Then, the spec.
- "I want specs a human can confirm and an AI can understand."
- spec-builder writes one contract: a plain-words sheet the client answers, and an index agents read first.
- Anything unknown is flagged, never invented.

## control

- Next, seeing inside.
- "I want to understand and control how the agents work, in depth."
- harness-view draws every agent, rule, hook and module as a live graph, read off disk.
- Switch any part off safely, and every finished subagent run is archived.

## assess

- And last, the check.
- "Once built, it's too much to check, slow to fix, and the score is vague."
- harness-view assess turns that into a worklist, with what to fix first, and what changed since last time.
- Every finding has a rule ID, its file and line, and the fix, from a published rubric.

## close

- A repo it can actually understand. A harness it can't escape.

## On-screen figures

Generated by `python video/intro/derive_figures.py` from the same functions
`scripts/check_numbers.py` uses, and policed by that script like any other document. Do not edit by
hand: re-run the deriver, then re-render. Because this file is the scene source recorded in
`video/RENDERED.json`, a figure that moves here makes `scripts/check_media.py` flag the clip as stale.

[//]: # (figures:begin)
- team scene: a run installs 1 to 17 of the 18 seats; purpose profiles code, research, strategy, docs
- safe scene: 27 hooks; guardrail eval 569/569 per hook flavour, on a strict scaffold
- lean scene: review bounded at 2 rounds; spawn depth 2, at most 4 concurrent subagents
- loop scene: tiers Inline (main session), Direct (main session), Standard (main session), Guarded (main session, then reviewer)
- spec scene: 6 core sections, up to 8 optional
- assess scene: 31 rubric rules in 6 categories, a high finding weighs 12; worklist shows SAF-01, COST-01, COST-02, scored 88/100
[//]: # (figures:end)
