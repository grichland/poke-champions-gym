# Doubles tapes

`tapes/battle-NNNN.jsonl.gz`: 200 random doubles battles played on the Showdown oracle alone
(`tools/showdown-oracle/oracle.js`, format `gen9championsvgc2026regmc`). The request and reply shapes are
`tools/rig/CONTRACT.md` section 11. Coverage: `tools/rig/results/doubles-tapes-summary.md`.

Made with (same seed, same bytes):
```
RIG_NODE=<node.exe> SHOWDOWN_DIR=<pokemon-showdown checkout> python tools/rig/doubles_record.py --battles 200 --seed 1
```
Battle i draws from `random.Random("doubles:<seed>:<i>")`: two teams of `tools/rig/data/teams.json` (six each, all
legal in Reg M-C), four of six brought per side (the first two lead), the Showdown seed, then every choice:
uniformly random per position, position 0 first, the second position drawn among what is still legal (no second
Mega, no same switch-in, exactly `need` switches in a replace). Mega Evolution counts as its own choice. Hidden
choices (contract section 9) are never drawn.

Each file is gzipped JSON lines, one record per line:

| `type` | Fields |
|---|---|
| `new` | `battle`, `run_seed`, `team_index` (indices into teams.json), `request` (the `new` request sent: seed, teams, picks, format), `events`, `log`, `state` (the snapshot at the first decision) |
| `step` | `step` (0, 1, ...), `options` (both sides, before the step), `showdown` (Showdown's own request per side before the step, without the team list), `request` (the `step` request sent), `choices` (per side, one string per position), `events` (ordered random events with values), `log` (Showdown's protocol lines of the step), `state` (the snapshot after the step) |
| `end` | `battle`, `steps`, `turn`, `winner`, `capped` (cut at 400 steps), `options` (after the last step) |
| `error` | `step`, `request`, `reply` (an oracle error; none in these tapes) |

Logs leave out client-only lines (`|uhtml|`, `|uhtmlchange|`, `|t:|`). Every tape replays identically with its events
forced: `python tools/rig/doubles_check.py tools/rig/data/doubles/tapes`.

Reading one:
```python
import gzip, json
recs = [json.loads(l) for l in gzip.open("tools/rig/data/doubles/tapes/battle-0000.jsonl.gz", "rt", encoding="utf-8")]
```
