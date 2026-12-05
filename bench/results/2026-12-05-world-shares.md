# Worlds that follow the counts (5 Dec 2026, 0.9.0.dev9)

pcsa request M (`pcsa/docs/cg-requests-lookahead.md`): in pcsa run 20261205-010648-run (`worlds=16`, the shipped
pool) Glimmora led; the pool holds it with Focus Sash in 47 of 86 sets (55%), Glimmoranite 31, Air Balloon 8,
but the turn-1 worlds gave Focus Sash 28% of their weight, Glimmoranite 72%. It held a Sash. The cause: the
exponential race drew each world on its own, so with a few worlds a member's build shares could be far from its
counts. New: `worlds::Strata` (env/src/worlds.rs), compared with 53f0b10 (0.9.0.dev8, built from `git archive`
in a scratch folder).

## The draw, and why stratified rather than importance weights

The race was already unbiased: a build won in proportion to its count among those that pass. The miss was
variance (16 independent draws), which importance weights do not reduce: a world's weight carrying the
probability of its builds over how they were drawn would leave the race's weights all equal, and with any other
proposal it adds variance. So request M's option (b): per opposing Pokémon, the worlds holding it are laid on
[0, 1) by weight (an order of their own per Pokémon, so two Pokémon's draws are not paired), each at the middle
of its length moved by one offset from the battle's key; its builds are laid on [0, 1) by count, grouped by item
(items by summed count). A world takes the build under its point. When that build is excluded (a reveal, an
evidence check, Item Clause), the point's place inside that build's interval is read on [0, 1) again, until a
build passes: each build's territory is then exactly its count share among the builds that pass, and a world's
build changes only when a build on its own way is excluded (the race's property that request G relies on: a
world keeps its builds from one decision to the next until a check deletes one; `worlds_stay_through_a_battle`
and `a_reveal_replaces_only_the_build_it_contradicts` pass unchanged). A first version laid only the passing
builds on [0, 1); it was as accurate but moved other worlds' builds whenever any build was excluded, so it failed
`worlds_stay_through_a_battle`. One change of behaviour: when an opposing Pokémon enters and the possible threes
narrow, the draws are made over the worlds left, so a surviving world can keep its id with another build
(SCORER.md 0.5.3 section 7). Item Clause against items another of theirs showed is now applied to the whole
draw (it excludes those builds for every world), not world by world.

## Share error

`world_shares --games 400 --seed 5 --threads 16` (tower against max_damage on the shipped pool; at every decision
of each seat, team preview included, the opponent's worlds with the default checks): for each opposing Pokémon
with table builds that pass the checks, the largest |item share across the worlds holding it − the item's count
share among those builds| (builds holding an item another of theirs showed left out, as the draw does).
Member-decisions: 4,800 at preview, 32,122 at turns. Logs `2026-12-05-mn-shares.log` (53f0b10, then the first
version) and `2026-12-05-mn-m2.log` (the final draw).

Shipped pool's table:

| worlds | where | 53f0b10 mean | p90 | max | new mean | p90 | max |
|---|---|---|---|---|---|---|---|
| 5 | turns | 0.201 | 0.508 | 0.998 | 0.162 | 0.467 | 0.998 |
| 16 | turns | 0.130 | 0.316 | 0.893 | 0.079 | 0.192 | 0.800 |
| 24 | turns | 0.105 | 0.260 | 0.800 | 0.058 | 0.134 | 0.800 |
| 16 (20 at preview) | preview | 0.129 | 0.267 | 0.614 | 0.066 | 0.146 | 0.611 |
| 24 | preview | 0.124 | 0.257 | 0.592 | 0.063 | 0.139 | 0.634 |

pcsa's `builds=` file (`assets/sets/lookahead_builds.json` of 5 Dec: the shipped pool plus live sightings
counted 5 times; 197 species, 5,919 counted sets):

| worlds | where | 53f0b10 mean | p90 | max | new mean | p90 | max |
|---|---|---|---|---|---|---|---|
| 16 | turns | 0.132 | 0.328 | 0.910 | 0.081 | 0.197 | 0.923 |
| 24 | turns | 0.107 | 0.261 | 0.833 | 0.058 | 0.135 | 0.833 |
| 16 (20) | preview | 0.131 | 0.267 | 0.592 | 0.068 | 0.139 | 0.751 |
| 24 | preview | 0.125 | 0.258 | 0.592 | 0.065 | 0.141 | 0.801 |

Reading: the mean and the 90th percentile fall by about 40-50% at every count. What is left is the grain of the
worlds and Item Clause, not the draw: a member held by few worlds (after their second Pokémon entered, an
unseen one is in 4 of 16 worlds, so its shares move in steps of a quarter; `worlds=5` gives most members one or
two worlds, hence its small gain) and, within a world, Item Clause against an item a member drawn before holds
(two of theirs whose builds mostly share an item cannot both hold it, so the later one's shares legitimately
differ from its own counts; the largest errors at preview are such pairs). For a member none of whose builds is
excluded and whose draws passed over nothing, the error is within one world's weight share in every case
(`env/tests/world_shares.rs`, `item_shares_follow_the_table_in_played_games`).

The live case as a test (`glimmora_holds_focus_sash_as_often_as_the_pool`): their six as in battle 5, Glimmora
leading at turn 1, the shipped pool, 16 worlds: over 64 keys the worlds' Focus Sash share is 0.549 on average
(the pool 0.547), and within one world's weight (0.1 here) of it for every key; Glimmoranite and Air Balloon the
same. With pcsa's counts (52 / 31 / 8, also x1,000 and x1,000,000): the same bound at 16 and 24 worlds
(`a_builds_file_with_counts_is_followed`).

Time: `worlds` itself takes 124 us per call at 16 worlds (53f0b10: 136), 171 us at 24 (190): the same within
noise (16 threads at once, `us_per_call`).

## Win rate against tower

`players_run --a <player> --b tower --games 1000 --seed 4411 --threads 16`, lines in
`2026-12-05-world-shares.jsonl` (field `label`), logs `2026-12-05-mn-win1.log` and `-win2.log`. Margin of one
rate: about 1.5 points. "rig teams": both seats draw from `tools/rig/data/teams.json` (the default).

| Player (teams) | 53f0b10 win % | new win % | 53f0b10 us/decision (16 threads) | new |
|---|---|---|---|---|
| `lookahead` (5 worlds; rig teams) | 65.5 | 66.3 | 25,504 | 24,512 |
| `lookahead` (shipped teams) | 65.3 | 65.5 | 25,941 | 26,661 |
| `lookahead@builds=` shipped pool (rig teams: the live situation, opponents outside the table) | 66.4 | 66.2 | 32,828 | 33,764 |
| `lookahead@worlds=16` (shipped teams) | 65.4 | 65.4 | 66,201 | 63,842 |
| `lookahead@worlds=16,builds=` shipped pool (rig teams) | 66.9 | 66.9 | 66,099 | 69,912 |

Every pair is within one margin: strength did not drop (nor rise measurably: against tower the builds of the
opposing team matter little to the default reward search, as the earlier `builds=` and `movefix` runs showed).
`builds_incomplete` is 0 in every run.

## Time per decision, one thread

`lookahead_speed --name lookahead --games 40 --seed 1 --threads 1 --rounds 5 --teams
python/champions_gym/data/teams.json --also 'lookahead@worlds=16;lookahead@worlds=24'`, best of 5
(`2026-12-05-mn-speed-old.log`, `-speed-new.log`). The recorded decisions are the default player's own games,
which differ a little between the builds (361 decisions, 335 searched, against 364 and 338).

| Player | 53f0b10 us/decision | new |
|---|---|---|
| `lookahead` (5 worlds, depth 2) | 13,713 | 12,874 |
| `lookahead@worlds=16` | 31,341 | 30,092 |
| `lookahead@worlds=24` | 46,792 | 44,670 |

The draw costs nothing measurable (the worlds are a few hundred microseconds of a decision; the search in them
is the rest). The notes' `item_shares` are computed only when `search_notes` is asked.

## Reference results that changed

- `env/tests/scorer_depth.rs` `GOLDEN` (depth-1 digests over three configurations' decisions): the two cases
  with worlds (`lookahead`, `lookahead@worlds=2,samples=2`) change, because their worlds hold other builds; the
  one-world case keeps its digest (no build is drawn there).
- `env/tests/scorer_budget.rs` `DIGESTS` (`budget_ms=0` at depth 2 and 3 with 2 and 3 worlds): both change for
  the same reason.
- No other test pinned a world draw: `worlds_stay_through_a_battle`, `a_reveal_replaces_only_the_build_it_contradicts`,
  `a_restart_gives_the_same_worlds`, the evidence, speed and complete-build tests pass unchanged.
