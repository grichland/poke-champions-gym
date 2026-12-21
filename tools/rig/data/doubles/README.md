# Doubles tapes and teams

Tapes of doubles battles played on the Showdown oracle alone (`tools/showdown-oracle/oracle.js`). The sets below
were recorded on 2 Dec 2026 under format `gen9championsvgc2026regmd` (Showdown `8a85dddf9`), with the same commands,
sizes and seeds as their Reg M-C originals (`c0845f33d`); every tape of every set replays identically in the engine
(`rig/tests/doubles_tapes.rs`). Request and reply shapes: `tools/rig/CONTRACT.md` section 11. Coverage of all sets:
`tools/rig/results/doubles-tapes-summary.md`.

| Set | What | Made with |
|---|---|---|
| `tapes/` | 200 battles, singles ladder teams (`tools/rig/data/teams.json`), uniform random choices | `doubles_record.py --battles 200 --seed 1` |
| `tapes-doubles-pool/` | 400 battles, the doubles teams below, weighted random choices | `doubles_record.py --battles 400 --seed 2 --weighted --teams tools/rig/data/doubles/teams.json --out-dir tools/rig/data/doubles/tapes-doubles-pool` |
| `tapes-scenarios/` | 37 short scripted battles: tie of four, Follow Me vs Rage Powder, Lightning Rod (foe's and partner's move), Ally Switch, Wide Guard, Quick Guard, Instruct, After You, Quash, spread double KO, Symbiosis, Healer, Intimidate vs Substitute and Clear Body, Intimidate on two foes with Defiant, Stalwart's recharge turn (target in, target gone), Helping Hand twice, Healing Wish taken by Ally Switch, Aroma Veil, Sweet Veil, Flower Veil, Queenly Majesty and Armor Tail for the partner, Guard Dog, Red Card and Eject Button in a spread hit, Follow Me against Stalwart and Snipe Shot, Perish Song with four in (four faints, both sides replace), setters of equal Speed, Trick Room with four in, Explosion faints, a side with one Pokémon left, a Round pair, Magnetic Flux on two Plus Pokémon, one Mean Look user trapping both foes then fainting, a non-Ghost's Curse beside two No Guard foes of equal Speed | `tools/rig/gen/doubles_scenarios.py` |
| `heldout-a-ladder/` | 500 battles never used to fit the engine (held out), ladder teams, uniform | `doubles_record.py --battles 500 --seed 11 --out-dir tools/rig/data/doubles/heldout-a-ladder` |
| `heldout-a-pool/` | 500 held-out battles, the doubles teams, weighted | `doubles_record.py --battles 500 --seed 12 --weighted --teams tools/rig/data/doubles/teams.json --out-dir tools/rig/data/doubles/heldout-a-pool` |
| `tapes-regmd-pool/` | 500 battles, the generated M-D coverage teams (`coverage_teams.json` below: M-D's new Pokémon, items and Megas, 45 Commander teams), weighted; Commander activates in 39 battles, Costar and Storm Drain come up too | `doubles_record.py --battles 500 --seed 13 --weighted --teams tools/rig/data/doubles/coverage_teams.json --out-dir tools/rig/data/doubles/tapes-regmd-pool` (the file was then `python/champions_gym/data/teams_doubles_regmd.json`) |
| `teams.json` | 300 doubles teams made under Reg M-C (all legal in M-D) covering every doubles-relevant legal move and ability | `tools/rig/gen/doubles_teams.py --teams 300 --seed 1` (under M-C) |
| `coverage_teams.json` | 300 generated teams with M-D's new Pokémon, items and Megas, 45 of them Commander teams (Dondozo with a Commander Tatsugiri); random sets for engine checks, not real teams | `tools/rig/gen/doubles_teams.py --teams 300 --seed 1 --focus md --commander 45` |

All commands run from the repository root with `RIG_NODE=<node.exe>` and `SHOWDOWN_DIR=<pokemon-showdown checkout>`
set, scripts under `tools/rig/`. Same arguments, same bytes.

Random battles: battle i draws from `random.Random("doubles:<seed>:<i>")`: two teams of the team file, four of six
brought per side (the first two lead), the Showdown seed, then every choice, per position, position 0 first, the
second position drawn among what is still legal (no second Mega, no same switch-in, exactly `need` switches in a
replace). Uniform: every legal choice equally likely (Mega Evolution counts as its own choice). Weighted: still random
and legal, with weights favouring doubles-relevant status moves (8), spread and other relevant attacks (3), other
attacks (2), attacks on foes rather than the ally, helping moves (Heal Pulse, Instruct, After You, Pollen Puff...)
on the ally, and Follow Me, Rage Powder, Helping Hand when the left partner attacks. Hidden choices (contract
section 9) are never drawn.

Each tape is gzipped JSON lines, one record per line:

| `type` | Fields |
|---|---|
| `new` | `battle`, `run_seed`, `team_index` (indices into the team file), `request` (the `new` request sent: seed, teams, picks, format), `events`, `log`, `state` (the snapshot at the first decision); scenario tapes have `scenario`, `scenario_seed`, `about` instead of `run_seed` and `team_index` |
| `step` | `step` (0, 1, ...), `options` (both sides, before the step), `showdown` (Showdown's own request per side before the step, without the team list), `request` (the `step` request sent), `choices` (per side, one string per position), `events` (ordered random events with values), `log` (Showdown's protocol lines of the step), `state` (the snapshot after the step) |
| `end` | `battle`, `steps`, `turn`, `winner`, `capped` (cut at 400 steps, or a scenario stopped once its effect happened), `options` (after the last step) |
| `error` | `step`, `request`, `reply` (an oracle error; none in these tapes) |

Events marked `"moot": true` cannot change the battle (contract 11.7); the engine skips them. Logs leave out
client-only lines (`|uhtml|`, `|uhtmlchange|`, `|t:|`).

A second held-out batch (seeds 21 and 22, the same commands) is not kept; its results and how to make it again are
in `tools/rig/results/doubles-heldout.md`. Legal Reg M-C had no holder of Costar, Propeller Tail, Storm Drain,
Dancer, Lunar Dance or Eject Pack, so no scenario has them. The generated M-D coverage teams with M-D's new Pokémon, items and Megas
(45 Commander teams) are `coverage_teams.json` (`data/rulesets/README.md`); their tapes are `tapes-regmd-pool/`.

Checks: `python tools/rig/doubles_check.py <set>` replays every tape with its events forced (as recorded, with
shuffles by order only, and without moot events) and expects identical replies; `--perturb moot` answers every moot
event differently and expects nothing to change.

Reading one:
```python
import gzip, json
recs = [json.loads(l) for l in gzip.open("tools/rig/data/doubles/tapes/battle-0000.jsonl.gz", "rt", encoding="utf-8")]
```
