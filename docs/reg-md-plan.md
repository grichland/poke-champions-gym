# Plan: moving CG to Regulation M-D

Status 2 Dec 2026: **in progress on branch `reg-md`** (user's go-ahead). Data step done against Showdown `8a85dddf9`
(log `bench/results/2026-12-02-regmd-data.log`). Rule for every choice below: **the game wins over
Showdown** (user's decision). Showdown stays the data source and the differential reference; each place it
differs from the game is a recorded override with its in-game source, and the rig lists it as expected.

Facts marked *measured* come from a dry run of the repo's own generators in a scratch clone against Showdown
`fa76963dc` (2 Dec 2026, 10:18 UTC), logs `bench/results/2026-12-02-mdplan-*.log`. Facts marked *reported* come
from web sources (listed at the end) and are not yet checked in the game.

## 1. What M-D is

- **Live:** 2 Dec 2026 02:00 UTC to 3 Mar 2027 01:59 UTC (version 1.3.0).
- **24 Pokémon:**
  - Grumpig, Flygon, Zangoose, Seviper, Kecleon
  - Regirock, Regice, Registeel, Regigigas, Regieleki, Regidrago
  - Latias, Latios, Heatran
  - Porygon-Z, Cryogonal
  - Cobalion, Terrakion, Virizion
  - Greninja (Battle Bond)
  - Grafaiai, Flamigo, Dondozo
  - Tatsugiri (3 forms)
- **4 Megas** (stones Latiasite, Latiosite, Heatranite and Tatsugirinite; one Tatsugirinite serves all three
  forms):

  | Mega | Stats | Ability |
  |---|---|---|
  | Mega Latias | 80/100/120/140/150/110 | Levitate |
  | Mega Latios | 80/130/100/160/120/110 | Levitate |
  | Mega Heatran | 91/120/106/175/141/67, 570 kg | Water Compaction |
  | Mega Tatsugiri | 68/65/90/135/125/92 | **Special Order** (new: +1 SpA on entering) |

- **8 items:** Choice Band, Choice Specs, Assault Vest, Weakness Policy, Toxic Orb, Flame Orb, Adrenaline Orb,
  Mirror Herb.
- **Balance patch, applied in the game to every regulation** (official JP notice: 全てのレギュレーション):
  - Accuracies: Screech 85→100, Metal Sound 85→100, Steel Wing 90→100, Frost Breath 90→100.
  - Rock Slide: 90→95 accuracy, flinch 30→20%.
  - Flash Fire: its boost now survives Mega Evolution. Showdown (412331b, after the plan was first written) goes
    further: the boost stays until the Pokémon switches out, even if it loses the ability. CG follows that,
    marked provisional.
  - Stalwart: now also ignores substitutes (not screens).
  - Learnset additions: Psych Up (many), Slack Off (Emboar), Roost (Beedrill, Hydreigon), Tailwind (Emolga),
    Wonder Room (Umbreon), Play Rough (7 Eeveelutions).
- **Toxic Boost:** 2× in the game (medium-high confidence; Serebii, Bulbapedia, Victory Road). The official
  notice does not list it.
- **Rule table:** identical to M-C (*measured*: same 28 rules, team, level, clauses and mega fields). No
  restricted clause is needed: none of the new species is restricted.

## 2. Measured from the dry run

| Item | Result |
|---|---|
| ids appended | 32 species (392..423), 10 moves (516..525), 12 items (167..178), 1 ability (`specialorder`) |
| New moves | conversion, conversion2, crushgrip, doodle, dragonenergy, lusterpurge, magmastorm, mistball, orderup, thundercage |
| regmd-singles | 414 species (319 team species), 525 moves, 178 items, 317 abilities; overrides 0; structure differences 0 |
| `changed_handlers` | 17 (list below) |
| Learnsets of existing species | 34 species gain moves, none lose any. Matches the official list, except **Spiritomb gains Psych Up in Showdown**, which the official list does not name |
| Dead volatile bits revived | 3: `magmastorm` (Heatran), `thundercage` (Regieleki), `slowstart` (Regigigas). The other 24 stay dead |
| Greninjite | maps Greninja and Greninja-Bond to Mega Greninja |
| Choice Band, Choice Specs | `is_choice: true` from the generator, so the generic lock covers them |

**Generator bug found:** `gen_sim_data.js` stops at `species tatsugiricurlymega: ability specialorder`.
Showdown marks Special Order `isNonstandard: "Future"` in its base data, and the table builder drops
nonstandard abilities. Fix in `tools/data/common.js` `modIds`: an ability that a table species has is a row.
This was tried in scratch and works.

**M-C is retired** (user's decision, 2 Dec 2026: "M-D takes over completely, we aren't and can't play M-C
anymore"). For the record, Showdown's M-C would no longer be the game's M-C anyway: Showdown now runs it as mod
`champions` plus a ban list of the 12 new items and stones, which makes all 26 new species legal under M-C.

The 17 changed handlers:
- **M-D (6):** `abilities/flashfire` (onEnd and its condition), `conditions/flashfire`, `abilities/stalwart onModifyMove`,
  `abilities/toxicboost onBasePower`.
- **Showdown fixes since our pinned commit `c0845f33d` (23 Oct), not M-D:**
  - trapping immunity: Block, Mean Look, Octolock, Jaw Lock, Spirit Shackle (`runTrappingImmunity`, #12456 and #12506);
  - Last Resort `onDisableMove` ("Champions: Disable Last Resort if it can't be used", #12469).
- **Fixes in Showdown's engine code (`sim/`), which `handlers.json` does not track:**
  - Struggle recoils even at 0 damage (#12332);
  - Illusion with a form change;
  - Synchronoise with a typeless attacker.

## 3. What has to change

### 3.1 Data and generators
- `tools/data/common.js`:
  - add the Special Order fix;
  - set `DEFAULT_FORMAT` to `gen9championsbssregmd`;
  - give `SHOWDOWN_DIR` a working default (today it names another machine). Same for `tools/obs/gen_learnsets.py:14`,
    `tools/pools/style_pools.py:11`, `tools/showdown-oracle/oracle.js:8`, `tools/prob/sd_prob.js:8` and
    `sd_tables.js:7`.
- Run `gen_sim_data.js`, `gen_data.js`, `gen_ruleset.js` for regmd singles and doubles, `gen_learnsets.py`, and
  `damage_fixture.js` (`data/rulesets/README.md`, steps 1-9).
- Then rerun `gen_sim_data.js --handlers record` once the engine follows all 17 handlers.
- `env/src/ruleset.rs`:
  - replace the regmc entries in `EMBEDDED` with regmd;
  - set `DEFAULT_SINGLES` and `DEFAULT_DOUBLES` to regmd;
  - update the asserted counts at `:589-594` to regmd's.
- Delete `data/rulesets/regmc-*.json` (they stay in git history). The engine would refuse them anyway once the
  tables change (`tables_hash`).
- `ids.json` stays append-only: M-C's rows keep their numbers.

**Where the name M-C is written, and what happens to it:**
- `cg.RULESETS` and `test_rulesets.py:169`: these become regmd only.
- The tests that pin regmc counts or names: `test_rulesets.py`, `env/tests/doubles_choices.rs:199`,
  `env/src/ruleset.rs` tests.
- The comments that say "Reg M-C": `vols.rs`, `obs/src/lib.rs:869,1163`, `doubles.py`, `env.py`.
- The investigation docs and old `bench/results` logs stay as they are, as history.

### 3.2 Engine (singles and doubles share it)

**Items** (code locations from the engine inventory):

| Item | Work | Edge cases to test |
|---|---|---|
| Choice Band, Choice Specs | `IMPLEMENTED_ITEMS`; 1.5× in `ModifyAtk`/`ModifySpA` (`items.rs:558`); add them where only `CHOICESCARF` is named (`items.rs:362`, `:607`) | lock set on the Mega turn and kept through the form change; locked move at 0 PP, disabled, Encored or Taunted → Struggle only; Trick or Switcheroo hands over a lock-to-be (the lock starts at the next move); Knock Off removes it (Unburden); Klutz or Magic Room suspend it; switching clears it; lock plus Gorilla Tactics does not double up |
| Assault Vest | `IMPLEMENTED_ITEMS`; 1.5× Sp. Def; status moves disabled in `options.rs` (`disable_pass`) | Struggle when every move is status; Tricked onto a status user; Klutz or Magic Room lift the block; a status move called through Sleep Talk or Copycat |
| Weakness Policy | `DamagingHit` arm, `type_mod > 0`, +2 Atk and +2 SpA, `use_item` (`items.rs:689`) | not through a Substitute; not on 0 damage or fixed-damage moves; each hit of a multi-hit move; ordering against Sturdy and Focus Sash; at +6 it does not trigger; consuming it triggers Unburden; a foe's Mirror Herb copies its boosts |
| Toxic Orb, Flame Orb | `item_residual` arm (order 28.3, already read from the table); Fling arms (`items.rs:138`) | Poison or Steel types (Toxic Orb) and Fire types (Flame Orb) are not statused; already statused; Magic Guard; Poison Heal; Guts and Toxic Boost (2×); Safeguard does not block one's own Orb; Comatose and Purifying Salt; the reveal must reach the player's view |
| Adrenaline Orb | item `AfterBoost` arm modelled on Rattled (`abilities.rs:~708`), +1 Spe, `use_item` | Intimidate blocked by Clear Body, Inner Focus or Mirror Armor (Showdown needs a real Attack change; the game is unknown, U8); Speed already at +6 means not consumed; Contrary |
| Mirror Herb | foe after-boost recording plus copy on AfterMove, AfterMega and switch-in, like Opportunist (`abilities.rs:689-705`, `:2663`; share `Position.opp_boosts`) | copies only increases; not its own boosts; against Opportunist on the other side; copies Special Order's +1 SpA and Weakness Policy's +2/+2 |

- **Fixed-size array:** `items::TRIGGERS: [AtomicU32; 170]` (`items.rs:16`) is too small for 179 rows. It clamps
  silently, so size it from the table.

**Abilities:**
- **Special Order:** a new arm, onStart +1 SpA. Unknown U1: does it fire on Mega Evolution? Showdown says
  yes; the game is unknown. Its flags are 0, so Trace, Role Play and Skill Swap can copy it.
- **Flash Fire:**
  - keep the volatile when the new form is a Mega (`abilities.rs:2628` via `set_ability_with` `:3049`);
  - apply the boost when the attacker is a Mega (`conds.rs:757`);
  - the case that matters: Heatran triggers Flash Fire, then Mega Evolves (it becomes Water Compaction) and
    keeps the Fire boost.
- **Stalwart:** a `ModifyMove` arm setting `BYPASSSUB` (not `infiltrates`, which would also skip screens).
  Remove it from `INERT_ABILITIES` (`env/src/hidden.rs:38-41`), because it now matters in singles.
- **Toxic Boost:** `abilities.rs:1278`, 1.5× → 2×.
- **Battle Bond:**
  - the `greninjabond` row now exists;
  - check the "fainted by a move" gate (`abilities.rs:~846`);
  - once per battle (`abb::BOND`);
  - no boost when the foe has no Pokémon left;
  - after a Mega, the ability is Protean and the boosts stay (reported);
  - no Ash form.
- **Commander:**
  - in singles it does nothing (Showdown returns early when the game type is not doubles; the game is
    unknown, U5);
  - in doubles it has no code at all, though `IMPLEMENTED_ABILITIES` lists it. That is a false "implemented",
    so remove it from the list until the code exists (D5).
- **Already in the code and newly reachable, so test them:** Slow Start (Regigigas), Transistor 1.3×,
  Dragon's Maw, Justified, Download, Color Change, Protean, Unburden (Grafaiai), Costar (doubles), Storm Drain,
  Unaware, Water Veil, Levitate, Light Metal, Ice Body, Gluttony, Toxic Boost plus Orb.

**Moves:**

| Move | Code needed |
|---|---|
| Magma Storm, Thunder Cage | partial trap (the conditions exist); revived obs bits |
| Mist Ball, Luster Purge | table secondaries only, probably no code (check) |
| Crush Grip, Dragon Energy | power from HP |
| Doodle | copies the target's ability to the user (and ally) |
| Conversion, Conversion 2 | type change; Conversion 2 depends on the last move |
| Order Up | boost depends on the Tatsugiri commanding (doubles); in singles, damage only |

- **Data-only changes:** the accuracy and flinch numbers (Rock Slide, Screech, Metal Sound, Steel Wing, Frost Breath).
- **Showdown fixes since the pin:** the 6 trapping and Last Resort handlers, plus Struggle recoil at 0 damage,
  Illusion with a form change, and Synchronoise. Port each one, or show it doesn't apply. Last Resort is a
  Champions-specific fix.

**Megas and forms:**
- The Tatsugiri forms are 3 species and 3 Megas sharing one stone.
- Greninja-Bond is a separate species that shares Greninja's base species: Species Clause treats them as
  one, and its Ability is fixed to Battle Bond.
- Mega lookup by exact `(from, mega)` pair works once the generator emits the `398 → 157` pair (*measured*).

**Doubles Commander:**
- **Engine:** the state (Tatsugiri inside Dondozo, untargetable, no moves; Dondozo +2 to every stat, cannot
  switch), redirection (Showdown fa76963), and the `commanded` and `commanding` conditions.
- **Elsewhere:** the doubles action layout (Tatsugiri's turn is a pass) and a doubles observation bit (D5).

### 3.3 Player's view (`battle/`), emit and the live path
- **`battle/src/legal.rs` `move_blocked`:** an Assault Vest arm (held, not ignored, status move). With every
  move blocked, Struggle.
- **`battle/src/items.rs` `SPENT_NON_BERRIES`:** add Weakness Policy, Adrenaline Orb and Mirror Herb (otherwise a
  spent item still shows as held).
- **Orb reveals:** check that an Orb's status row reveals the item (`track.rs:75-83`).
- **Weakness Policy and Adrenaline Orb boost rows:** attribute them to the item.
- **`emit/src/view.rs`:** list Weakness Policy, Adrenaline Orb and Mirror Herb as used up when they act (`:245`);
  Orb statuses carry the item (`:791`). `emit/src/check.rs` must pass for each.
- **Phone wording:** none of these messages has been recorded, so `tools/phone/convert.py` has no template and they
  would arrive as `unread`:
  - each of the 8 items;
  - Water Compaction, Special Order, Battle Bond;
  - the new Megas;
  - Flash Fire after Mega Evolution.

  These need recordings from the phone (U7). I cannot make them: no phone or adb.
- **`pcsa`** (the controller, outside this repo, not edited by me) must learn the new names, sprites and Mega
  forms before live play under M-D.

### 3.4 Observation and labels
- **Volatile bits:** the 3 revived bits make `N_VOLS` 63 and rows **312** floats. This changes the CSV, `layout.rs`,
  the layout hash, `LAYOUT_HASH_07` in `test_neural.py`, `MODEL.md` and the pcsa-former example (D2).
- **Vocab:** species 393→425, moves 516→526, items 168→180, abilities 319→320 (the *measured* rows plus the
  "none" rows). The layout hash does not change, but `neural.py` refuses a model whose vocab differs. A trained
  model needs its embedding tables extended; old rows keep their meaning.
- **`opp_prior` (`obs/src/lib.rs:553-584`):** an opponent whose Assault Vest is known cannot pick status moves.
  An unknown item must still allow them.
- **`surely_usable`, `locked_into`:** they use `is_choice`, so Band and Specs work. Check the tests that assert
  Choice Scarf is the only choice item (`battle/tests/legal.rs:485-489`, `players/tests/estimate.rs:113`).
- **Damage and speed (`players/src/estimate.rs`):**
  - Band and Specs 1.5× attack (`:458-488`, 6144);
  - Assault Vest 1.5× Sp. Def when known (`:490-501`);
  - Flash Fire's boost read from the bit, now also on a Mega;
  - Toxic Boost 2× (`:376`);
  - Special Order and Water Compaction are stat changes, already carried by boosts.
- **`env/src/lookahead.rs:157`:** names only Choice Scarf; add Band and Specs.
- **The style pilots (`env/src/style/*`)** already name Choice Band and Weakness Policy. Review that they behave
  sensibly once those items exist.
- **`MODEL.md`:** the text "no legal holder in Reg M-C" for Slow Start (`:403`, `:420`) becomes wrong; fix it.

### 3.5 Players, pools and tests that pin draws
- **Team pools:** the 430 singles and 300 doubles teams (built under M-C) are all legal under M-D, which is a
  superset; check them with the M-D checker. They stay the packaged pools, described as M-D pools without the
  new Pokémon or items. A pool that uses the new content is D4.
- **Random teams (`players::gen` without a ruleset):** they draw from every table row, so appending rows changes
  every draw. Re-record:
  - `python/tests/test_teams_builtin.py:163-177` (sha256 over 600 acts);
  - the reference lines in `env/tests`;
  - the speed baselines.
- **`env/src/hidden.rs:89` `other_item`:** it picks the first non-stone item. Check that it still picks an inert
  one.

### 3.6 Rig, probability check, tapes
- **Format constants:** `tools/showdown-oracle/oracle.js:16,19`, `tools/rig/doubles_record.py:30` and
  `tools/rig/gen/doubles_pool.js:21` are M-C. They move to M-D.
- **Showdown commit:** pinned in `generated.rs`, `learnsets.rs`, `SOURCE.json`, `MODEL.md:588`,
  `tools/rig/CONTRACT.md:3`, `THIRD_PARTY_NOTICES.md` and `sd_prob.js:162`. It moves to `fa76963dc` or later.
- **Tapes:** the 1,637 doubles tapes (`rig/tests/doubles_tapes.rs`) and the singles rig files were recorded at
  `c0845f33d`. Accuracy and flinch changed, so re-record them all.
- **Probability check:** rerun it (`bench/src/prob_check.rs`), because Rock Slide's accuracy and flinch and the
  four 100% moves changed.
- **Rig scenarios:** add one for each new item and Ability, and for Flash Fire through Mega Evolution, Stalwart
  against a Substitute, and Battle Bond.
- **Expected differences:** each place the game and Showdown differ (U1 to U8 as they resolve) goes into the rig's
  expected-difference list, so it doesn't count as a failure.

### 3.7 Versions and docs
- **Wheel:** bump the version (0.9.0.dev0 proposed). The vocab change alone breaks loading trained models.
- **`MODEL.md`:** 0.7 becomes 0.8, or the change folds into 0.7 (D2). `MODEL-DOUBLES.md` 0.2 → 0.3 if
  Commander gets a bit. `LIVE.md` changes only if a new event kind is needed (none expected:
  `item`/`status`/`boost`/`ability`/`mega` cover the new rows).
- **Docs:**
  - `data/README.md`;
  - `data/rulesets/README.md` (counts, the M-B section, a new "Showdown no longer freezes the old regulation" note);
  - `README.md`;
  - `PROJECT.md` (DD10, DS5, DS8, the "M-D arrives as data" line at `:312`, which is now wrong);
  - `obs/README.md`;
  - `docs/neural-player.md`;
  - `gaps/INDEX.md`.

## 4. Decisions needed from you

| # | Question | Recommendation |
|---|---|---|
| D1 | What happens to M-C | **Decided:** M-D replaces it completely; no M-C ruleset is kept (section 3.1) |
| D2 | Contract for the 3 revived volatile bits | **Decided:** fold into 0.7 |
| D3 | Defaults | **Decided:** `regmd-singles` and `regmd-doubles` are the only rulesets |
| D4 | Team pool for M-D | **Decided:** keep the existing pools (still legal) and add generated M-D pools; the doubles pool includes Commander teams |
| D5 | Doubles Commander | **Decided:** implemented in this change, with a commanding bit in the doubles observation (doubles contract 0.3) |
| D6 | Branch | **Decided:** `reg-md` from `obs-0.7`; wheel 0.9.0.dev0 |
| D7 | Where the game is unknown | **Decided:** follow Showdown, marked provisional in code and in the rig's expected-difference list |

## 5. Unknowns: what Showdown says, and how to settle each

| # | Unknown | Showdown | How to settle |
|---|---|---|---|
| U1 | Special Order on Mega Evolution, not only on switch-in | fires (Start event on form change) | an in-game test, or a community report |
| U2 | Battle Bond Greninja's fixed recruit set (moves, nature, points, item) | n/a | wait for the sites to list it, or read it in game; this matters only for pools |
| U3 | Spiritomb gaining Psych Up | yes | the in-game move list (the official list does not name it) |
| U4 | Toxic Boost 2×: since when; is it in 1.3.0? | 2× | already 2× in both; the timing doesn't change the engine |
| U5 | Commander in singles | no effect | an in-game test; Showdown is likely right |
| U6 | Weakness Policy, Mirror Herb, Adrenaline Orb, Orbs: any Champions-specific behaviour | Scarlet/Violet behaviour | nothing reported; follow Scarlet/Violet until something says otherwise |
| U7 | The exact phone wording of every new message | n/a | phone recordings (only you can make these) |
| U8 | Adrenaline Orb when Intimidate's Attack drop is blocked | consumed (Clear Body, Hyper Cutter, Inner Focus, Mirror Armor); kept only when the drop is capped at -6. CG follows this, provisional | Scarlet/Violet research (Bulbapedia blocked our fetches) or a test |
| U11 | Weakness Policy when Atk and SpA are both +6 | consumed anyway (no stage check). Bulbapedia says Scarlet/Violet keeps it; CG follows Showdown, provisional | an in-game test |
| U9 | The "minor bug fixes" in 1.3.0 | n/a | unlisted; nothing to do until one shows in play |
| U10 | Whether the game still offers M-C at all | n/a | settled: it can't be played; M-C is retired |

**Showdown's M-D work is new and mostly untested** (2 Dec: tests only for Flash Fire, Stalwart and the Commander
redirect). Before the final check, pull Showdown again, re-run the generators, and review every Champions commit
after `8a85dddf9`.

## 6. Order of work, with checks

1. **Data.**
   - Generator fix, then the M-D tables and rulesets.
   - The regmc files deleted.
   - Check: regmd at 414/319/525/178/317 legal. No existing id moved (the `ids.json` diff only appends). Every
     packaged pool passes regmd.
   - Learnset diff equals section 2.
2. **Engine items, Abilities, moves and the Showdown fixes**, each with a unit test for the edge cases in 3.2.
   Then `--handlers record`, and the 17 `changed_handlers` drop to 0.
3. **Player's view, emit, observation, estimate and lookahead.** The fill-alignment, range and mask checks from
   the 0.7 final check, run under regmd with teams that hold the new items.
4. **Rulesets in the gym, defaults and pools.**
   - `test_rulesets.py` with both checkers agreeing team by team.
   - Played games under regmd with `BatchEnv(...).unimplemented() == 0` and `DoublesEnv(...).counters()['problems'] == 0`.
5. **Rig and probability check.** Re-record against the new Showdown. Every difference is either fixed or listed as
   expected with its in-game source.
6. **Docs, contract, wheel**, then the release check as on 2 Dec: Rust and Python tests, the played check, and the
   wheel installed into a clean environment.

Every run goes in a visible window with a log under `bench/results/`, under 10 minutes each.

**Rough size:**
- Steps 1 and 4: about a day of work.
- Step 2: the bulk (8 items, 4 Abilities, 8 moves, Commander in doubles, about 8 Showdown fixes).
- Step 5: depends on how many differences the rig finds.

## Sources
- Official:
  - https://news.pokemon-home.com/en/page/878.html (M-D rules)
  - https://news.pokemon-home.com/ja/page/882.html (patch notes, JP)
  - https://www.pokemon.com/us/news/regulation-set-m-d-is-now-live-in-pokemon-champions
- Showdown:
  - commits 273d6e7, d5a4a8f, a3f2e8a, 0f3a631 and fa76963 (data and balance changes)
  - commits 75b873fd9, a99ea8717, 41ba4797f and 4148c1187 (fixes since the pin)
- Serebii:
  - https://www.serebii.net/pokemonchampions/newabilities.shtml
  - https://www.serebii.net/pokemonchampions/megaabilities.shtml
  - https://www.serebii.net/abilitydex/toxicboost.shtml
  - https://www.serebii.net/pokedex-champions/ (the four Megas)
- Others:
  - Nintendo Life, VICE, GameWith (JP and EN), Game8 JP, 4Gamer, onemorecatch, pocketmonsters.net
  - a Victory Road post on X, seen only as a search snippet
