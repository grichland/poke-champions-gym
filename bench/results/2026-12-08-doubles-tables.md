# Doubles build table and bring counts: held-out measurement

Tool: `tools/showdown/tables.py` (`build`, `measure`), on a clean set written by `tools/showdown/clean.py`
(780 games with team sheets, 1,227 teams, 78 games held out by team groups). The tables are built from the 702
games that are not held out (1,088 teams) and scored on the 78 held-out games (139 teams). No held-out team
carries the same six builds as a training team. Margins are two standard errors.

Table sizes (training split): 166 species, 1,318 builds, 573 pairs. From all games: 169 species, 1,435
builds, 615 pairs.

## True build among the candidates

Unit: one member of one held-out team (834; 15 of a species the table lacks).

| Level | Share |
|---|---|
| The exact build (item, ability, nature, four moves) is a candidate | 70.0% ± 3.2 |
| It is the most common candidate | 24.2% ± 3.0 |
| Within the 3 most common | 39.1% ± 3.4 |
| Within the 10 most common | 58.3% ± 3.4 |
| Same item and ability among the candidates | 93.2% ± 1.7 |
| Same four moves among the candidates | 83.8% ± 2.6 |

With moves shown, among the candidates that hold them:

| Moves shown | Most common | Within 3 | Within 10 | Mean candidates left |
|---|---|---|---|---|
| 0 | 24.2% | 39.1% | 58.3% | 31.8 |
| 1 | 27.8% | 44.7% | 61.8% | 21.1 |
| 2 | 31.9% | 51.4% | 64.6% | 13.8 |

## True four among the 15

Unit: a held-out side on which four members were seen (126). The product rule weights a four by each member's
bring rate; the pair rule also uses how often two members are brought together.

| Measure | Product rule | Pair rule | Uniform |
|---|---|---|---|
| Rank 1 | 13.5% ± 6.1 | 11.9% ± 5.8 | 6.7% |
| Within 3 | 38.9% ± 8.7 | 34.1% ± 8.4 | 20.0% |
| Within 5 | 46.8% ± 8.9 | 42.9% ± 8.8 | 33.3% |
| Within 8 | 64.3% ± 8.5 | 68.3% ± 8.3 | 53.3% |
| Mean rank | 6.60 | 6.48 | 8.00 |

The two rules do not differ beyond the margins on 126 sides.

## True leads among the six pairs of the true four

| Measure | Lead rule | Uniform |
|---|---|---|
| Rank 1 | 27.8% ± 8.0 | 16.7% |
| Within 2 | 57.9% ± 8.8 | 33.3% |
| Within 3 | 73.0% ± 7.9 | 50.0% |

## Checks

- 54 tests in `tools/showdown/tests` pass.
- `build` (both splits) and `measure` each run twice give byte-identical files; the order of the games does
  not matter.
- The set built twice is byte-identical. A scan of the set for the names of its own games finds none.
- The builds file is read by the engine's loader (`env::sets::builds_file`, through `world_shares --builds`).
- 29 held-out sides showed fewer than four members and are not scored.

## Limits

- 780 games is a small sample: 53 species have one build, and three in ten true builds are not in the table.
- Stat points come from a fill rule, so builds that differ only in stat points are one build.
- A member that was brought but never came out counts as not brought; sides that ended early are left out of
  the bring counts.
- The shipped doubles pool holds most of the held-out teams, so tables built from that pool could not be
  tested this way.
