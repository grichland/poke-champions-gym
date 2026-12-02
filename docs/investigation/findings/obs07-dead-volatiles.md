# obs 0.7: the dead volatile bits

F3-5 had 87 volatile bits (pcsa's list, `obs/src/vols.rs`). `contracts/MODEL.md` section 8 said "26 of the 87
volatile bits ... can never be non-zero in Champions". That count came from the 26 bits marked `Rule::Never` in
`vols.rs` (the reader could not set them), not from a legality check. This file checks each bit against the
Reg M-C tables.

## Method

A bit is dead when nothing legal in Reg M-C can set it:
- a move counts only if it is in `legal.moves` of `data/rulesets/regmc-singles.json` and some legal team
  species can learn it (`learnsets.by_species`);
- an ability counts only if some legal species (`legal.species`, Megas included) has it (`data/species.json`).
  Copying an ability (Trace, Role Play, Skill Swap, Receiver, Transform / Imposter) still needs a legal holder;
- an item counts if it is in `legal.items`; a species form if it is in `legal.species`.

Ids come from `data/ids.json`. Each bit's setters were listed from Showdown's moves, abilities and items
(`addVolatile` / `volatileStatus` callers). The legal move callers are Copycat, Instruct and Sleep Talk. They call
only moves already in someone's set, so they add no setters. Metronome, Assist, Me First, Mirror Move and Nature
Power are not legal. As a second check, none of the 13 dead moves is in the engine's `MOVES` table
(`engine/src/sim/data/generated.rs`), and none of their conditions, nor `slowstart` or `iceface`, is in its
`CONDITIONS` table.

The check is a script run with `cg-venv\Scripts\python.exe` on 1 Dec 2026, regmc-singles (regmc-doubles has the
same legal lists).

## Result: 27 dead bits

| Bit(s) | Only setters | Why dead |
|---|---|---|
| nightmare | move Nightmare | move not legal |
| laserfocus | move Laser Focus | move not legal |
| telekinesis | move Telekinesis | move not legal |
| embargo | move Embargo | move not legal |
| tarshot | move Tar Shot | move not legal |
| magmastorm | move Magma Storm | move not legal |
| clamp | move Clamp | move not legal |
| thundercage | move Thunder Cage | move not legal |
| defensecurl | move Defense Curl | move not legal |
| silktrap | move Silk Trap | move not legal |
| burningbulwark | move Burning Bulwark | move not legal |
| obstruct | move Obstruct | move not legal |
| magiccoat | move Magic Coat | move not legal |
| protosynthesis, protosynthesis{atk,def,spa,spd,spe} | ability Protosynthesis (Booster Energy needs it) | the ability is in `legal.abilities` but no legal species has it, and it cannot be copied |
| quarkdrive, quarkdrive{atk,def,spa,spd,spe} | ability Quark Drive | same |
| slowstart | ability Slow Start | no legal species has it (Regigigas is not legal) |
| iceface | ability Ice Face / form Eiscue-Noice | Eiscue is not legal; Ice Face cannot be copied |

All 27 are removed in 0.7 (`N_VOLS` = 60, the Pokemon row 295 floats).

## Where this differs from the old `Rule::Never` list

| Bit | Old | Now |
|---|---|---|
| typeadd | Never | live: Trick-or-Treat (Gourgeist forms) and Forest's Curse (Trevenant) are legal and learnable. The Battle now holds it (`Active::added_type`), and `vols.rs` reads it (`Rule::TypeAdd`) |
| illusion | Never | legal (Zoroark, Hisuian Zoroark). Kept and set for OUR rows only (`Rule::Illusion`): the Battle knows our own Illusion user entered disguised (another brought Pokemon of ours had not fainted) until its `-end illusion` row (`Active::illusion`, set by the builder). An opposing disguise is not known while it lasts (the log shows the imitated Pokemon until `-end illusion`), so the bit stays 0 on their rows |
| protosynthesis, quarkdrive (the two base bits) | read (`Cond`) | dead (see above) |

## The 60 bits, in writing order

confusion, encore, taunt, torment, disable, substitute, leechseed, yawn, perish0, perish1, perish2, perish3,
attract, curse, destinybond, protect, endure, flinch, focusenergy, charge, magnetrise, smackdown, ingrain,
aquaring, healblock, gastroacid, throatchop, saltcure, syrupbomb, octolock, noretreat, trapped,
partiallytrapped, bind, wrap, firespin, whirlpool, sandtomb, infestation, snaptrap, lockedmove, uproar,
stockpile1, stockpile2, stockpile3, minimize, roost, powertrick, typechange, typeadd, disguise, flashfire,
illusion, kingsshield, spikyshield, banefulbunker, glaiverush, followme, ragepowder, imprison.

`illusion` is 0 on the opponent's rows (never shown while it lasts).

## Re-run under Reg M-D (2 Dec 2026)

The same check against `data/rulesets/regmd-singles.json` (and regmd-doubles, the same result), with the
M-D `data/ids.json` and learnsets; script `bench/results/2026-12-02-view-deadvols.py`, log
`bench/results/2026-12-02-view-deadvols-regmd-singles.log`.

- **Revived, 3:** `magmastorm` (Magma Storm, legal and learnable: Heatran), `thundercage` (Thunder Cage:
  Regieleki), `slowstart` (Regigigas has Slow Start).
- **Still dead, 24:** the other 10 moves (none legal), Protosynthesis and Quark Drive with their stat bits (no
  legal holder; Booster Energy is not legal either), Ice Face (no legal holder, Eiscue-Noice not legal).
- None of M-D's new moves, items or the new ability (Special Order) sets a removed bit. Doodle copies an
  ability, which still needs a legal holder.

So `N_VOLS` is 63 and a Pokémon row 312 floats; the three bits return at their places in pcsa's order
(`magmastorm` after `infestation`, `thundercage` after `snaptrap`, `slowstart` after `flashfire`), and every
row column after F3-5 moves by 3. The Battle keeps no volatile for Slow Start: its bit is read as
`players::view::slow_start` (the ability shown, counter 5 from entry), from the Battle as shown, so it is
the same in both fills.
