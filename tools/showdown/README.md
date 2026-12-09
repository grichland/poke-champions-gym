# Showdown replay tools

Tools that turn public Showdown doubles replays into a *clean set* for the doubles ingestor
(`docs/doubles-plan.md` 4.5, `docs/doubles-interface.md` section 5). Standard library only, except `rows.py` and
`check_rows.py`, which need numpy and the champions_gym wheel of this repository; run them with any Python 3.10 or
later from the repository root.

| Tool | What it does |
|---|---|
| `fetch.py` | downloads replays of the given formats from the public replay search into a private folder |
| `sheets.py` | turns each side's open team sheet into a Champions Gym team, with stat points filled |
| `clean.py` | turns raw replays into a clean set: battle lines with no names, teams, counts |
| `tables.py` | builds the doubles build table and bring counts from a clean set, and measures them on its held-out games |
| `rows.py` | turns a clean set into row files: every asked decision as the deciding seat's open observation and its labels |
| `check_rows.py` | checks row files against their clean set, and runs the one-turn check on its games |
| `common.py` | Showdown ids, file hashes and the private-folder check the tools share |

## Privacy rules

Raw replays hold usernames, replay ids, nicknames and chat.

- Raw replays and anything derived from them that holds a name or an id stay in a folder outside every git work
  tree, or one that `git check-ignore` reports as ignored. `fetch.py --out`, `clean.py --out` and the private map
  folder (`<raw>/clean-private`) are refused otherwise.
- No tool prints a username, a replay id, a file name that holds one, a nickname or a chat line. The console and
  the logs get counts only. A raw file that cannot be read is counted, not named; any other error is shown by its
  type, the system's reason and the code lines only, never by its message (which may name a file).
- A clean set holds no name and no id. `clean.py` checks this before it writes anything (see below) and writes
  nothing when a check fails.
- Tests use made-up replays only (`tests/made_up.py`); the downloader is tested against a fake site and never
  touches the network in tests.

## fetch.py

```
python tools/showdown/fetch.py --format FORMAT [--format ...] --out DIR --max-new N
       [--before T] [--until T] [--delay S] [--dry-run]
```

- Pages the replay search of each format newest first, with `before` set to the upload time of the last row of
  the page before; stops at an empty page or at `--until`. `--max-new` counts the new replays of all formats
  together: the run stops when it is reached, and later formats are not read.
- Saves `<out>/<format>/<id>.json` and merges the search rows into `<out>/<format>_index.json`. A replay file that
  exists is not fetched again, so an interrupted run can simply be repeated.
- One request at a time, `--delay` seconds apart (default 1.0, at least 0.5), at most 5 tries per request with
  waits of 2, 4, 8 and 16 seconds; a 404 is not retried, nor an answer that is not the replay asked for (it
  counts as a failed request). The run stops after 20 failed requests in a row.
- User agent `champions-gym-replays`. Counts and times go to the console and `<out>/fetch-log.jsonl`.
- `--dry-run` is index only: it reads the search, merges the rows into the index and logs the counts it would
  reach, and fetches no replay.
- `T` is unix seconds or an ISO date and time (UTC when no zone is given).

## sheets.py

```
python tools/showdown/sheets.py --raw DIR [DIR ...] --usage chaos.json [...] --ruleset NAME --out teams.json
```

- Each `|showteam|` becomes six sets in sheet order through `tools/pools/showdown_sheets.py` (`parse_packed`,
  `Names`, `to_cg`). Stat points: `usage_spread` with the shipped pool's options (minimum weight 100, share 0.2,
  lead 1.25) over the `--usage` files, else `rule_spread`. Gender: the sheet's, else the `|poke|` line's, else
  `to_cg`'s rule.
- The team list holds the distinct teams sorted by the SHA-256 of each team's text; a team's number is its index.
- Teams are checked with `tools/data/check_team.py` against `--ruleset`. Left out, counted: a name the
  vocabulary does not hold; a team the ruleset refuses; a sheet without six members; an unreadable file.
- Run alone, it writes the team list in the pool layout and prints counts.

## clean.py

```
python tools/showdown/clean.py --raw DIR [DIR ...] --usage chaos.json [...] --ruleset NAME --out SET_DIR
```

Reads every replay JSON under the raw folders (index files and `clean-private` folders are skipped). A game is
left out for the first reason that applies, in this order: an unreadable file; not a replay file; not doubles;
no team sheets; never started; a name the vocabulary does not hold (sheet, or a move or item named in a `move`,
`-item` or `-enditem` line); an Illusion user; Ally Switch used; a move the actions cannot express (`-zpower`); a team the
ruleset refuses; not cleanable (with a count per cause). Not cleanable includes a `-kind` line the cleaner does
not know (neither kept nor in its dropped list) and free text: a part of a kept field that is not an ident, a
number, an hp, an engine name (species, move, item, ability, nature) or a known type, status, stat or battle
word.

A kept game keeps only the battle kinds (with `-fieldactivate`) and the header kinds listed in `clean.py`
(`KEPT`). Every Pokemon ident (`p1a: Nick`, `p1: Nick`, also after `[of] `) and the name after `[wisher] `
becomes the roster member's species as on the team, tied by the
species of the `switch`, `drag` or `replace` line that brought the nickname in; side idents become `p1: p1`;
`win` names `p1` or `p2`; the `-message` forms "forfeited.", "forfeited the series." and "lost due to
inactivity." name `p1` or `p2`, and other messages are dropped. Every other field is copied unchanged.

The set folder holds:

- `games.jsonl.gz`: one JSON record per line with `lines`, `teams`, `format` (0 ladder, 1 best of three, from the
  game's own `bestof` line), `series` (a number within the set, -1 for none), `series_game` (1 to 3, 0 unknown),
  `rating` (two numbers, -1 empty), `winner` (0, 1, -1 none), `end` (0 played out, 1 forfeit, 2 inactivity,
  3 the log stops), `held_out`. Games are in the order of the SHA-256 of their lines and teams; the index of a
  game is its episode. Identical records are kept once and counted.
- `teams.json`: the team list, one team per line. A team's gender is the one its game's sheet or preview showed,
  which may change from game to game, so the games of one series often name different teams that differ in gender only;
  the held-out rule joins them (see below).
- `manifest.json`: versions, stat-point options, usage file names and SHA-256, the ruleset, the held-out rule and
  counts. It names no replay, player or time of play.

Beside each raw folder, `<raw>/clean-private/<set name>.json` maps each episode to its raw file(s), for
debugging; it never goes into the set.

**Held out.** Teams are joined when they met, when they carry the same six builds in any order (each set's
moves as a set, gender left aside; the team list still keeps moves in sheet order), and when their games share
a series. The groups of games are walked in the order of their smallest episode; a group is held
out when the held-out games stay at or under one tenth of all games, else it is skipped.

**Privacy checks** run on every write, and any failure stops the run:

- structural: every ident-shaped or `[wisher]` field of a kept line holds a roster species, or `p1`/`p2` for a
  side;
  `win` and the three messages hold `p1` or `p2`; every value of the team list comes from the engine's tables;
- a scan: no kept line, manifest value or team list value holds a player name or nickname of that game (4
  letters or more, not a species, move, item or ability name) as a whole word, nor the replay id or its number.
  In a game's lines and teams the names are looked for outside the parts that are wholly a fixed word of the game
  (a line's kind, a known tag, a roster species in an ident, an engine name or battle word, the `win` and message
  forms, a team's keys and table values), so a player name or nickname that is also such a word (a battle
  keyword, type, status, stat or nature word, one word of a move's name) is not searched there; it is a hit
  anywhere else, also in the server text of `tier` and `rule` lines, which is not masked. The ids are looked for
  in the text as written.

## tables.py

```
python tools/showdown/tables.py build --set SET_DIR --out DIR [--split train|all]
python tools/showdown/tables.py measure --set SET_DIR --out DIR [--also-pool TEAMS_FILE]
```

Reads a clean set (`games.jsonl.gz`, `teams.json`, `manifest.json`) and nothing else; `--out` is refused inside
a git work tree unless ignored there. `train` uses the games with `held_out` 0 and their teams, `all` every
game; `all` is what would ship.

**What a side showed.** A side's roster is its team's six sets. A member is named by the ident of a `switch`,
`drag` or `replace` line (the cleaner wrote the roster species there, so a Mega or form needs no mapping); an
ident that names no roster member of its side stops the tool, which gives the game's index only. The leads are
the members of the side's `switch` lines before the first `turn` (two, else "leads not clear"); the members
seen are the distinct members of its `switch`, `drag` and `replace` lines; a side is fully seen when four were
seen.

**`doubles_builds.json`**, the builds-file form the engine reads (`BuildTable::from_json`):
`{"<Species>": [{<set as in teams.json>, "count": N}, ...]}`. One entry per distinct build (item, ability,
nature, the moves as a set, stat points); moves sorted; gender from the first team in team order. `count` is
the number of distinct teams carrying the build. Most common first, ties by the entry's JSON text; species
sorted.

**`doubles_brings.json`**: `{"format": 1, "per_species": {...}, "per_pair": {...}, "sides": {...}}`, counts only.
Per species: `roster` and `brought` over fully seen sides (the six held it; it was among the four),
`led_roster` and `led` over sides with two clear leads (the six held it; it led). Per pair `"A|B"` (sorted):
fully seen sides whose six held both (`roster`) and that brought both (`brought_both`); pairs with `roster`
under 5 are left out. `sides`: read, fully seen, three seen, two or fewer, more than four (with the kinds of
line that showed the extra members), leads not clear.

`tables.meta.json`: the set's manifest SHA-256, the split, counts of games, teams, species, builds, pairs and
sides. Every file is byte-identical for the same input, whatever the order of the games. The order of the teams
changes only the gender written in `doubles_builds.json` (taken from the first team in team order).

**Weights** (one function each, exact fractions):

- rate of a species: `(brought + 1) / (roster + 2)`, 0.5 for a species not in the file (`species_rate`);
- product rule: the rates of a four times one minus the rates of the two left out, normalised over the 15
  fours (`product_rule`);
- pair rule: the product rule times, for each pair of the four the file holds,
  `((brought_both + 1) / (roster + 2)) / (rate A x rate B)` clipped to 0.25 .. 4, normalised (`pair_rule`);
- leads given a four: the product of `min(1, (led + 1) / (led_roster x rate + 2))` of the two, normalised over
  the six pairs (`lead_rule`).

**measure** stops if a team (its six builds in any order, moves as a set, gender aside, as the cleaner joins
teams) is in both a held-out game and another game, counts the held-out teams that carry the same six builds as
a train team by the build table's key (level aside; 0 on a set the cleaner wrote), builds both tables from the train
games in memory and writes `measure.json` (every count) and `measure.md`:

1. true build among the candidates, per member of a held-out team, over all members and over those whose
   species is in the table: the exact build (item, ability, nature, moves) is a candidate, its rank by count
   (the candidate with its stat points too when there is one, else the best of those matching; ties share the
   worse rank) at 1, within 3, within 10; stat points that differ from every match, counted; same item and
   ability; same four moves; the same with 0, 1 or 2 moves shown (the first r of the sorted moves rotated by
   the team index; candidates must hold them), with the mean number of candidates left;
2. true four, per fully seen held-out side, for both rules: its rank among the 15 (ties share the worse rank),
   shares at rank 1, within 3, 5 and 8, mean rank, mean weight and mean log weight, beside a uniform choice;
3. true leads, per fully seen side with two clear leads: the rank of the true pair among the six of the true
   four, shares at rank 1, within 2 and 3, beside a uniform choice;
4. sides not fully seen, counted only;
5. with `--also-pool`, how many held-out teams the file holds with the same six builds in any order (and with
   stat points set aside), a count only.

Every share comes with its number of units and a margin of two standard errors.

## check_fours.py

```
python tools/showdown/check_fours.py --brings doubles_brings.json --out FILE [--set SET_DIR] [--teams TEAMS_FILE]...
```

Writes the reference the engine's four-from-six weights (`env/src/doubles/versions/fours.rs`) are compared
with: for every roster of the given set and team files, the weights of `tables.py` as exact fractions (`n/d`
text), one JSON line each. Per roster: the 15 product weights, the 15 pair weights, the six lead weights of
each four, and the combined weight of each candidate four for sets of seen members and leads. Per side of a
set's games: the same for what the side showed, and its true four when four were seen. `--out` is refused
inside a git work tree unless ignored there. A roster with two members of one species is written as an error.

The comparison is the ignored test `fours_agree` of `env/tests/doubles_versions.rs`, which reads the counts
file and the reference from the environment variables `FOURS_BRINGS` and `FOURS_REFERENCE`:

```
cargo test --release -p env --test doubles_versions fours_agree -- --ignored --nocapture
```

It prints the values compared and the disagreements per kind (relative 1e-12) and fails on any. A small
made-up counts file with its reference is in `env/tests/data` and is compared by the ordinary tests.

Known limit: the reference finds a pair only under its sorted key `"A|B"`, as `tables.py` writes it; the engine
reads either order.

## rows.py

```
python tools/showdown/rows.py --set SET_DIR --out DIR [--threads N] [--chunk G] [--max-rows N] [--max-seconds S]
       [--replace]
```

Reads the set through `champions_gym.DoublesReplays` (with `PYTHONPATH=python` after `bash tools/build/python-ext.sh`),
in set order and in chunks of `--chunk` games (default 512), on `--threads` workers (default 1). Each chunk is
stepped to its end; at every step the pending seat's open observation and labels of every game with a decision
left are kept, after `doubles_open_check` passes on them.

- **Rows**: one row per asked decision, a game's rows together in decision order, games in episode order. The
  arrays are the nineteen of the open observation (`doubles_open_spec()["arrays"]`), the ten labels of
  `ReplayLabels`, then `cut` and `held_out` (uint8, the game's value on every row). `slot` is rewritten to the
  game's index in the set, so `(slot, episode)` is unique across files.
- **Files**: `rows-00000.npz`, `rows-00001.npz`, ...; a file is closed when the next game would pass `--max-rows`
  (default 100,000); a game is never split, and one larger than the cap stops the run. The boundaries depend on
  the games' row counts only. The writer is deterministic (entries in name order, a fixed date, deflate level 1,
  `.npy` 1.0, no pickles; written as `.part` and renamed): the same set gives byte-identical files for any
  `--chunk` and `--threads` on one machine.
- **Checks** before a chunk's rows go to a file (a failure stops the run with exit 1, names the episode and
  writes no more files): shapes and dtypes; `kind` 1 or 2, `pending` 1, `seat` 0 or 1, `has_decision` 1;
  `decision` 0, 1, 2, ... in each game; the allowed sets are 0/1, inside the pair mask, and meet in at least one
  legal pair; `pair` is -1 or the one pair both sets name; `cut`, `held_out`, `format`, `series_game` equal within
  a game, `team`, `completed`, `rating`, `outcome` within a seat of a game, and the two seats' `team` swapped.
- **`manifest.json`** (sorted keys, no time, no path, no name): the tool and its version, the interface, the spec
  hash and vocabulary sizes; `ingest` (the reader's version and fill rules, the set's stat-point options and fill
  rule); `set` (the set manifest's SHA-256, ruleset, games, held-out rule); the number of teams; every array's
  shape and dtype; what `slot` means; per file its rows, games and SHA-256; per game its episode, decisions,
  file, first row, teams, cut and cut cause, forfeit, completed sides, held out, format, series, series game and
  end; the counts (games read, kept, held out, rows, decisions by kind, label classes, position classes, games
  cut, forfeits, ties, the forfeit check's counts); games left out by reason (the set manifest's and the
  environment's) with the environment's episodes; cuts by cause and by line kind.
- `--out` must lie outside every git work tree or be ignored there, and is refused when it holds row files or a
  manifest, unless `--replace` (which deletes only those). `--max-seconds` (default 0, none) stops between
  chunks: no manifest, the finished counts and "stopped", exit 2.
- The console gets counts only, the seconds and the peak working set of the process.

## check_rows.py

```
python tools/showdown/check_rows.py --set SET_DIR --rows DIR [--rows DIR2] [--ratings] [--turns SAMPLES]
       [--stop-overall 0.80] [--stop-turn1 0.90] [--stop-reading 0.03] [--min-tested 5000] [--threads N]
       [--max-seconds S]
```

Eight counts, each must be 0 (exit 1 otherwise):

1. with two folders: files whose SHA-256 differ, manifests that differ, names in one only;
2. `DoublesReplays` stepped to the end against the files: every row at the same game and decision, every array
   compared by its bytes; rows missing, extra and different by array;
3. `doubles_open_check` on each file: failing files;
4. the checks of `rows.py`, re-derived from the arrays: failing rows;
5. the manifest against the files: each file's rows, games and SHA-256, each game's entry, the counts (and the
   ones only the environment knows against its report);
6. a forbidden word (`rating`, `name`, `id`, `replay`, `time`, `date`, `path`) as a key of the manifest, of a game
   entry or of the counts, or as a word of a file name;
7. held out: teams in a held-out and in another game, series with games on both sides;
8. per row, the game-level labels re-derived from the set's own `games.jsonl`: `outcome`, `forfeit` (an explicit
   forfeit only), `rating`, `format`, `series_game`, `team`, `held_out`.

`--turns SAMPLES` runs `DoublesReplays.turn_check(SAMPLES, 0)` in chunks of 64 games and prints the tested and
inside turns by game turn (1 to 9, 10 and up) and overall, the skipped steps by reason, the shown HP values with
no interval, the failing turns by cause and turn, the failing games by the cause of their first failing turn,
the same by format, and the stop numbers marked proposed: a verdict only from `--min-tested` tested turns on.
`--ratings` prints the sides of the games in the files by rating band, to the console only. `--max-seconds`
stops between files or chunks: the finished counts and "stopped", exit 2, not a pass.

## Tests

```
python -m pytest -p no:cacheprovider -q tools/showdown/tests
```

They need no engine build and no network. The tests of `rows.py` and `check_rows.py` need numpy (they skip
without it) and run on a fake `champions_gym` of made-up games; one test also runs `rows.py` with the real wheel on
a few engine games when the wheel and the bench tool `doubles_replay_check` are built.
