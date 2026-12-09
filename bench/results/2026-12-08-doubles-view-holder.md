# Doubles view: an item or ability that healed is marked on its holder, gate run

Branch `fix-shell-bell-view` on top of commit `1e8ed7e`. A release build. Development desktop, other work
running on it.

## What was wrong

- **Shell Bell.** The engine's heal row after a move named, as its `of`, the first of the move's targets. When
  the move hit another Pokémon than its first target (a redirect, a spread move), the doubles view put Shell
  Bell on the wrong Pokémon. In the recorded doubles battles 22 of 169 Shell Bell heals were marked on the wrong
  Pokémon; after the change 0 are.
- **Abilities that heal their holder.** For Water Absorb, Volt Absorb, Dry Skin, Earth Eater (absorbing a move)
  and Cheek Pouch (after a resist Berry or Fling) the HP row is on the holder and `of` names the other Pokémon.
  The view marked the Pokémon named in `of`, so the attacker or ally got the holder's ability.

## The change

- `engine/src/sim/moves.rs`: after-move effects get the last of the move's targets, the Pokémon hit. This also
  corrects Magician after a redirect.
- `players/src/doubles/view.rs`: an item whose row is a heal is the healed Pokémon's; the five abilities above
  are marked on the Pokémon the row is on. Every other item and ability keeps the old rule.

## Tests

| What | Result | Baseline |
|---|---|---|
| Rust, `cargo test --offline --release --workspace --no-fail-fast` | 129 test binaries, 940 passed, 1 failed, 4 ignored | 127 binaries, 908 passed, 1 failed, 4 ignored |
| Python, each `python/tests/test_*.py` | the baseline's output | |

The failure is the baseline's. New tests: `players/tests/doubles_shell_bell.rs` (4),
`players/tests/doubles_ability_holder.rs` (28: for each case one test that the holder is marked and one that the
other Pokémon is left as it was). Four broken variants of the view's HP arm, built in a copy of the tree, each
fail 14 of the 28.

## What is unchanged

- The four singles reference lines: identical.
- The six sets of recorded doubles battles through `rig_doubles`: identical (2,137 battles, 33,691 steps).
- `tower vs max_damage`, shipped pool, seed 2: identical.

## What changed

Built-in players read the opponent's abilities and items from the view, so a few decisions differ. Win rates,
turns and refusals are the same on every line; `auto` and `steps` move:

| Line (20,000 games) | auto before | auto after | steps before | steps after |
|---|---|---|---|---|
| tower vs max_damage, rig teams, seed 1 | 63312 | 63320 | 177003 | 177007 |
| tower vs max_damage, shipped pool, seed 1 (1 and 16 threads) | 36629 | 36629 | 149950 | 149954 |
| tower vs random, shipped pool, seed 1 | 26548 | 26548 | 151010 | 151016 |
| max_damage vs random, shipped pool, seed 1 | 27345 | 27339 | 137590 | 137585 |

On the rig line the difference was traced in a copy of the tree: with the view change removed the line is the
old one; the opposing abilities in the deciding seat's view differed in 95 of 20,981 episodes and a decision
differed in 47.

## Known limits

- The list of abilities whose row is on their holder is fixed (five today); a new engine ability of that kind
  must be added to it.
- Magician after a spread move takes from another target than Showdown does; not changed here.
