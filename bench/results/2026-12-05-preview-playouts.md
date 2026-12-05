# Team preview by playouts: cost and plumbing (5 Dec 2026, after 0.9.0.dev8)

pcsa request L (`pcsa/docs/cg-requests-lookahead.md`), contracts/SCORER.md 0.6 section 2.3: with a scorer and
`previewplayouts=1`, after the one-call preview of section 2.2 our options are played out against their worlds
with the scorer's odds as both sides' policy, one call per playout turn, with successive halving of our
options, the whole preview within `previewms`.

**The scorer here is `env::scorer::Material`, a toy, plus an artificial 0.1 ms per position spent in the
scorer** (pcsa's network takes about 0.1 ms a position on the CPU). Material's odds are uniform over their
live actions and it gives no `ours`: their side plays its first choice every time and ours the built-in
one-turn worst case (`keepours`' fallback, engine steps at every decision), so its playouts are near-random
and short (about 11 positions each; a network's games should run longer, about 2 to 3 times fewer playouts in
the same time). These numbers check the cost, the time limit and the plumbing, not strength. A second run
gives Material uniform odds of our own actions (`--ours 1`: our side plays its first legal action, no
fallback steps), closer to a network's building cost per position.

## Setup

`bench/src/preview_playouts.rs`, one thread: our Battle at team preview from games on the shipped pool
(`python/champions_gym/data/teams.json`, seed 1, random picks, both seats), keeping 3 previews whose team holds
two Mega Stones, so that `onemega=1` gives **36 options** and no `onemega` **60**; `previewdraws=3` (pcsa's
setting: 180 worlds). Names `lookahead@previewplayouts=1,previewdraws=3[,onemega=1],previewms=5000|25000`,
`previewturns` 40 (default), `blend` 0.8 (default). Raw lines (the notes' `playouts` block per preview):
`2026-12-05-preview-playouts.jsonl`; logs `2026-12-05-pp-bench-5000.log`, `2026-12-05-pp-bench-25000.log`.

## Per preview (mean of 3; "final" the playouts each of the last two options played)

| `previewms` | options | `ours` | rounds (options x worlds per option, preview 0) | playouts | per option | final | positions | per playout | calls | ms building | ms scorer | ms total (max) | limit stopped a round | cut / capped playouts |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 5000 | 36 | none (fallback) | 36x4 18x14 9x28 5x54 3x80 2x132 | 1,293 | 35.9 | 286 | 13,722 | 10.6 | 161 | 2,299 | 1,378 | 4,471 (4,498) | 1 of 3 | 30 / 1 |
| 5000 | 36 | uniform | 36x4 18x21 9x49 5x99 3x184 2x347 | 2,515 | 69.9 | 617 | 28,304 | 11.8 | 189 | 810 | 2,841 | 4,453 (4,505) | 1 of 3 | 5 / 5 |
| 5000 | 60 | none (fallback) | 60x2 30x6 15x13 8x29 4x56 2x128* | 1,112 | 18.5 | 204 | 11,939 | 10.7 | 149 | 1,990 | 1,199 | 4,498 (4,503) | 3 of 3 | 33 / 0 |
| 5000 | 60 | uniform | 60x2 30x11 15x25 8x54 4x116 2x290 | 2,116 | 35.3 | 428 | 24,008 | 11.7 | 175 | 741 | 2,411 | 4,487 (4,496) | 1 of 3 | 47 / 3 |
| 25000 | 36 | none (fallback) | 36x24 18x84 9x156 5x293 3x503 2x812* | 7,731 | 214.8 | 1,565 | 80,086 | 10.4 | 206 | 13,586 | 8,034 | 22,460 (22,507) | 2 of 3 | 142 / 14 |
| 25000 | 36 | uniform | 36x25 18x153 9x340 5x652 3x1046 2x1734 | 13,308 | 369.7 | 3,260 | 148,200 | 11.7 | 220 | 6,269 | 14,884 | 22,157 (22,547) | 1 of 3 | 4 / 30 |
| 25000 | 60 | none (fallback) | 60x14 30x47 15x113 8x113 4x133 2x217 | 6,404 | 106.7 | 998 | 65,981 | 10.3 | 193 | 14,188 | 6,622 | 22,260 (22,496) | 2 of 3 | 294 / 8 |
| 25000 | 60 | uniform | 60x12 30x56 15x140 8x215 4x659 2x2048* | 13,760 | 229.3 | 3,026 | 155,931 | 11.6 | 203 | 5,262 | 15,650 | 22,455 (22,516) | 2 of 3 | 357 / 29 |

(`*`: the time limit stopped that round; its unfinished playouts took the value of their last position.)

- **The limit holds**: the slowest preview took 4,505 ms of 5,000 and 22,547 ms of 25,000 (the margin is a
  tenth of the limit, at least 100 ms); every time includes section 2.2's call (6,480 positions for 36 options
  and 10,800 for 60: 0.65 s and 1.08 s in the scorer, 0.13 s and 0.2 s building).
- **Successive halving as planned**: round 1 gets the fewest draws per option (2 to 4 at 5,000 ms, 11 to 25
  at 25,000 ms; 0.9 of the time left less the margin, shared evenly by the six rounds and the first round's
  cost predicted with 30 positions a playout before any has been played); the last two options get the most
  (hundreds to thousands of playouts each). A round larger than predicted is cut (the last round, mostly):
  that happened in 13 of 24 previews, its unfinished playouts valued where they stood.
- **Building**: about 30 to 45 µs a position when the scorer gives our odds (the step with its events for our
  seat, the choices, the arrays; somewhat more than section 2.2's 18 µs since a playout step plays the
  engine and emits its rows), about 170 to 220 µs without (the fallback steps each of our actions against
  each of their choices at every decision). With pcsa's network, which gives `ours`, the uniform rows are
  the closer estimate: at 25,000 ms about two thirds of the time is the scorer's.
- **Memory**: a playout holds its State (3,328 bytes) and our view (8,264 bytes); at most 4,096 playouts are
  in flight in a round (the 60-option, 25,000 ms run reached the cap: 2 x 2,048), about 47 MB.
- `failed` was 0 in every preview; `preview_fallback` 0.

## What pcsa can expect

pcsa's network: about 0.1 ms a position in the scorer, our odds given, games longer than Material's. With
`previewplayouts=1,previewdraws=3,onemega=1,previewms=25000`: section 2.2 first (about 0.8 s), then some
13,000 playouts' worth of positions if its games were as short as Material's, more likely 5,000 to 7,000
playouts of 20 to 30 positions: round 1 about 15 to 25 worlds per option for the 36 options, the last two
options some 1,000 or more playouts each. The answer comes within `previewms` (25 s), so pcsa's wait at
preview should be `previewms` plus its own margin. Per-call overhead in the scorer (Python, batching) is
predicted from the calls as measured and enters the plan; a round makes as many calls as its longest
playout has decisions (25 to 40 here, at most `previewturns` plus the replacements).
