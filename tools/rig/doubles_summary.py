#!/usr/bin/env python3
"""Coverage of the doubles tapes (tools/rig/data/doubles/tapes): what the random battles exercised, and which
doubles-relevant moves and abilities legal in Reg M-C never came up. Writes a Markdown report.

    RIG_NODE=<node.exe> SHOWDOWN_DIR=<pokemon-showdown checkout> \\
        python tools/rig/doubles_summary.py tools/rig/data/doubles/tapes --out tools/rig/results/doubles-tapes-summary.md

Showdown is asked (through node) for move targets and Mega abilities; the legal pools are tools/rig/data/stage5.json.
"""
import argparse
import collections
import glob
import gzip
import json
import os
import statistics
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import driver  # noqa: E402

# a move's target type that only means something with two Pokemon a side
SPREAD = {"allAdjacent", "allAdjacentFoes"}
DOUBLES_TARGETS = SPREAD | {"adjacentAlly", "adjacentAllyOrSelf", "allies", "randomNormal"}
DOUBLES_MOVES = {
    "followme", "ragepowder", "spotlight", "allyswitch", "helpinghand", "wideguard", "quickguard", "matblock",
    "craftyshield", "afteryou", "quash", "instruct", "fakeout", "feint", "protect", "detect", "spikyshield",
    "kingsshield", "banefulbunker", "silktrap", "burningbulwark", "obstruct", "tailwind", "trickroom", "dragondarts",
    "beatup", "pollenpuff", "healpulse", "decorate", "coaching", "aromaticmist", "howl", "lifedew", "perishsong",
    "snipeshot", "expandingforce", "skillswap", "entrainment", "doodle", "healingwish", "lunardance", "lastrespects",
    "icywind", "electroweb", "snarl", "struggle", "acupressure", "gearup", "magneticflux", "flowershield",
    "rototiller", "junglehealing", "teatime", "courtchange", "ragingfury", "outrage", "thrash", "petaldance",
    "terrainpulse", "psychicterrain", "electricterrain", "grassyterrain", "mistyterrain", "haze", "clearsmog",
    "spore", "sleeppowder", "encore", "taunt", "imprison", "reflect", "lightscreen", "auroraveil", "safeguard",
}
DOUBLES_ABILITIES = {
    "intimidate", "friendguard", "telepathy", "plus", "minus", "powerofalchemy", "receiver", "lightningrod",
    "stormdrain", "battery", "powerspot", "flowerveil", "healer", "symbiosis", "commander", "costar", "hospitality",
    "victorystar", "aromaveil", "sweetveil", "pastelveil", "steelyspirit", "dancer", "stalwart", "propellertail",
    "curiousmedicine", "defiant", "competitive", "rattled", "guarddog", "innerfocus", "owntempo", "oblivious",
    "scrappy", "mirrorarmor", "pressure", "neutralizinggas", "unnerve", "shadowtag", "arenatrap", "magnetpull",
    "prankster", "queenlymajesty", "dazzling", "armortail", "psychicsurge", "electricsurge", "grassysurge",
    "mistysurge", "drizzle", "drought", "sandstream", "snowwarning", "cloudnine", "airlock", "zerotoherodo",
    "perishbody", "wanderingspirit", "mummy", "lingeringaroma", "trace", "imposter",
}

NODE_HELPER = r"""
const path = require('path');
const {Dex} = require(path.join(process.env.SHOWDOWN_DIR, 'dist', 'sim', 'dex'));
const dex = Dex.forFormat('gen9championsvgc2026regmc');
const inp = JSON.parse(require('fs').readFileSync(0, 'utf8'));
const out = {targets: {}, names: {}, mega: {}, abilityNames: {}};
for (const id of inp.moves) { const m = dex.moves.get(id); out.targets[id] = m.target; out.names[id] = m.name; }
for (const st of inp.stones) {
  const it = dex.items.get(st);
  if (it.megaStone) {
    for (const sp of Object.values(typeof it.megaStone === 'string' ? {a: it.megaStone} : it.megaStone)) {
      const s = dex.species.get(sp);
      out.mega[s.id] = Object.values(s.abilities).map(a => dex.abilities.get(a).id);
    }
  }
}
for (const a of inp.abilities) out.abilityNames[a] = dex.abilities.get(a).name;
process.stdout.write(JSON.stringify(out));
"""


def mid(name):
    return "".join(c for c in name.lower() if c.isalnum())


def showdown_data(stage5):
    abilities = sorted({a for sp in stage5["species"] for a in sp["abilities"]} | DOUBLES_ABILITIES)
    inp = {"moves": sorted(set(stage5["moves"]) | DOUBLES_MOVES), "stones": stage5["stones"], "abilities": abilities}
    r = subprocess.run([driver.NODE, "-e", NODE_HELPER], input=json.dumps(inp), capture_output=True, text=True,
                       encoding="utf-8", check=True)
    return json.loads(r.stdout)


def read_tapes(d):
    for p in sorted(glob.glob(os.path.join(d, "*.jsonl.gz"))):
        yield p, [json.loads(line) for line in gzip.open(p, "rt", encoding="utf-8")]


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("tapes")
    ap.add_argument("--out", default=os.path.join(driver.REPO, "tools", "rig", "results", "doubles-tapes-summary.md"))
    args = ap.parse_args()
    with open(driver.STAGE5, encoding="utf-8") as f:
        stage5 = json.load(f)
    sd = showdown_data(stage5)
    targets = sd["targets"]
    legal_moves = set(stage5["moves"])
    legal_abilities = {a for sp in stage5["species"] for a in sp["abilities"]}
    for abil in sd["mega"].values():
        legal_abilities.update(abil)

    C = collections.Counter()
    turns, steps_per = [], []
    winners = collections.Counter()
    move_uses = collections.Counter()
    ability_field = collections.Counter()  # steps an ability stood on the field
    ability_shown = collections.Counter()  # log lines naming the ability
    shuffles = collections.Counter()
    shuffle_what = collections.Counter()
    event_keys = collections.Counter()
    target_draws = collections.Counter()
    megas = collections.Counter()
    raw = collections.Counter()
    n_tapes = 0
    for path, recs in read_tapes(args.tapes):
        n_tapes += 1
        end = recs[-1]
        if end.get("type") == "end":
            C["ended"] += not end.get("capped")
            C["capped"] += bool(end.get("capped"))
            turns.append(end.get("turn") or 0)
            steps_per.append(end.get("steps") or 0)
            winners[end.get("winner")] += 1
        else:
            C["errors"] += 1
        for r in recs:
            if r.get("type") not in ("new", "step"):
                continue
            log = r.get("log", [])
            for e in r.get("events", []):
                event_keys[e["key"]] += 1
                if e["key"] == "shuffle":
                    shuffles[len(e["items"])] += 1
                    shuffle_what[(e["what"], len(e["items"]))] += 1
                elif e["key"] == "target":
                    target_draws[e.get("move") or ("effect:" + e.get("effect", ""))] += 1
                elif e["key"] == "raw":
                    raw[e.get("effect", "")] += 1
            if r.get("type") == "step":
                opts = r["options"]
                kinds = [opts[s]["kind"] for s in driver.SIDES]
                if kinds.count("replace") == 2:
                    C["both_sides_replace"] += 1
                for s in driver.SIDES:
                    o = opts[s]
                    if o["kind"] == "replace":
                        flagged = sum(po["kind"] == "switch" for po in o["active"])
                        C["replace_requests"] += 1
                        if flagged == 2:
                            C["replace_two_positions"] += 1
                            C["replace_two_positions_need2"] += o["need"] == 2
                            C["replace_two_positions_need1"] += o["need"] == 1
                    if o["kind"] == "turn":
                        npass = sum(po["kind"] == "pass" for po in o["active"])
                        C["turn_one_position_empty"] += npass == 1
                        if any(po.get("hidden") for po in o["active"]):
                            C["turn_hidden_choices"] += 1
                        if any(po.get("trapped") for po in o["active"]):
                            C["turn_trapped_position"] += 1
                    for c in r["choices"].get(s, []):
                        if c.endswith(" mega"):
                            C["mega_chosen"] += 1
                        if c.startswith("move") and c.split()[2:3] and c.split()[2].startswith("-"):
                            C["ally_targeted_choice"] += 1
            for line in log:
                parts = line.split("|")
                tag = parts[1] if len(parts) > 1 else ""
                if tag == "move" and len(parts) > 3:
                    m = mid(parts[3])
                    move_uses[m] += 1
                    if targets.get(m) in SPREAD:
                        C["spread_move_uses"] += 1
                    if any(p.startswith("[spread]") for p in parts[4:]):
                        C["spread_hits_two_or_more"] += 1
                    if len(parts) > 4 and parts[4] == "" and targets.get(m) in ("normal", "any", "adjacentFoe"):
                        C["single_target_move_no_target"] += 1
                elif tag == "-singleturn" and len(parts) > 3:
                    what = parts[3].replace("move: ", "")
                    C["singleturn:" + mid(what)] += 1
                elif tag == "-activate" and len(parts) > 3:
                    what = parts[3].replace("move: ", "").replace("ability: ", "")
                    C["activate:" + mid(what)] += 1
                elif tag == "swap":
                    C["swap"] += 1
                elif tag == "-mega" and len(parts) > 3:
                    megas[mid(parts[3])] += 1
                elif tag == "faint":
                    C["faints"] += 1
                if "ability: " in line or tag == "-ability":
                    for seg in parts[2:]:
                        if seg.startswith("[from] ability: ") or seg.startswith("ability: "):
                            ability_shown[mid(seg.split("ability: ", 1)[1])] += 1
                    if tag == "-ability" and len(parts) > 3:
                        ability_shown[mid(parts[3])] += 1
                if "[from] ability: Lightning Rod" in line or "[from] ability: Storm Drain" in line:
                    C["redirect_ability_absorb"] += 1
            # double faints within one step
            if sum(1 for line in log if line.startswith("|faint|")) >= 2:
                C["steps_two_or_more_faints"] += 1
            state = r.get("state")
            if state:
                for s in driver.SIDES:
                    side = state["sides"][s]
                    for a in side["active"]:
                        if a is not None:
                            mon = side["pokemon"][a]
                            if not mon["fainted"]:
                                ability_field[mon["ability"]] += 1
    protect_ids = {"protect", "detect", "spikyshield", "kingsshield", "banefulbunker", "silktrap", "burningbulwark",
                   "obstruct"}
    redirect_ids = {"followme", "ragepowder", "spotlight"}

    def uses(ids):
        return sum(move_uses[i] for i in ids)

    lines = []
    w = lines.append
    w("# Doubles tapes: coverage")
    w("")
    w(f"Tapes: `{os.path.relpath(args.tapes, driver.REPO).replace(os.sep, '/')}` ({n_tapes} battles, recorded by "
      "`tools/rig/doubles_record.py --battles 200 --seed 1`; format `gen9championsvgc2026regmc`, teams from "
      "`tools/rig/data/teams.json`, uniformly random legal choices per position). Generated by "
      "`tools/rig/doubles_summary.py`.")
    w("")
    w("## Battles")
    w("")
    w("| What | Count |")
    w("|---|---|")
    w(f"| battles finished | {C['ended']} of {n_tapes} (capped {C['capped']}, errors {C['errors']}) |")
    w(f"| winners | p1 {winners['p1']}, p2 {winners['p2']}, tie {winners['tie']} |")
    if turns:
        w(f"| turns | total {sum(turns)}, mean {statistics.mean(turns):.1f}, median {statistics.median(turns)}, "
          f"min {min(turns)}, max {max(turns)} |")
        w(f"| decisions (steps) | total {sum(steps_per)}, mean {statistics.mean(steps_per):.1f} |")
    w(f"| faints | {C['faints']} |")
    w(f"| Mega Evolutions | {sum(megas.values())} ({len(megas)} species); Mega chosen {C['mega_chosen']} times |")
    w("")
    w("## Doubles mechanics")
    w("")
    w("| What | Count | How counted |")
    w("|---|---|---|")
    w(f"| spread-move uses | {C['spread_move_uses']} | `|move|` lines of moves targeting allAdjacent / allAdjacentFoes |")
    w(f"| spread moves hitting 2+ targets | {C['spread_hits_two_or_more']} | `[spread]` on the move line |")
    w(f"| redirection moves used | {uses(redirect_ids)} | Follow Me {move_uses['followme']}, Rage Powder "
      f"{move_uses['ragepowder']}, Spotlight {move_uses['spotlight']} |")
    w(f"| redirection by ability | {C['redirect_ability_absorb']} | `[from] ability: Lightning Rod / Storm Drain` |")
    w(f"| Protect-family uses | {uses(protect_ids)} | Protect {move_uses['protect']}, Detect {move_uses['detect']}, "
      f"others {uses(protect_ids - {'protect', 'detect'})} |")
    w(f"| Protect blocks | {C['activate:protect']} | `|-activate|...|move: Protect` |")
    w(f"| Wide Guard uses / blocks | {move_uses['wideguard']} / {C['activate:wideguard']} | |")
    w(f"| Quick Guard uses / blocks | {move_uses['quickguard']} / {C['activate:quickguard']} | |")
    w(f"| Helping Hand uses / boosts | {move_uses['helpinghand']} / {C['singleturn:helpinghand']} | "
      "`-singleturn` lines |")
    w(f"| Ally Switch uses / swaps | {move_uses['allyswitch']} / {C['swap']} | `|swap|` lines |")
    w(f"| Fake Out uses | {move_uses['fakeout']} | |")
    w(f"| Tailwind / Trick Room uses | {move_uses['tailwind']} / {move_uses['trickroom']} | |")
    w(f"| Intimidate activations | {ability_shown['intimidate']} | log lines naming the ability |")
    w(f"| moves aimed at the ally (target -1/-2 chosen) | {C['ally_targeted_choice']} | random choices |")
    w(f"| replace requests | {C['replace_requests']} | per side |")
    w(f"| double-faint replacements (both positions flagged) | {C['replace_two_positions']} | "
      f"need 2: {C['replace_two_positions_need2']}, need 1 (one must pass): {C['replace_two_positions_need1']} |")
    w(f"| both sides replace at once | {C['both_sides_replace']} | steps |")
    w(f"| steps with 2+ faints | {C['steps_two_or_more_faints']} | |")
    w(f"| turns with one position empty | {C['turn_one_position_empty']} | per side, fainted and no replacement |")
    w(f"| turns with a trapped position | {C['turn_trapped_position']} | |")
    w(f"| turns with hidden choices (contract 9) | {C['turn_hidden_choices']} | not drawn by the recorder |")
    w("")
    w("## Random events")
    w("")
    w("| Key | Count |")
    w("|---|---|")
    for k, v in sorted(event_keys.items(), key=lambda kv: -kv[1]):
        w(f"| `{k}` | {v} |")
    w("")
    w("Speed-tie shuffles by number tied (`shuffle` events):")
    w("")
    w("| Tied | Count | actions | pokemon | handlers |")
    w("|---|---|---|---|---|")
    for n in sorted(shuffles):
        w(f"| {n} | {shuffles[n]} | {shuffle_what[('action', n)]} | {shuffle_what[('pokemon', n)]} | "
          f"{shuffle_what[('handler', n)]} |")
    for n in (2, 3, 4):
        if n not in shuffles:
            w(f"| {n} | 0 | 0 | 0 | 0 |")
    w("")
    tt = sorted(target_draws.items(), key=lambda kv: -kv[1])
    w(f"Random target draws (`target` events): {sum(target_draws.values())}, over {len(tt)} moves/effects. Most "
      "frequent: " + ", ".join(f"{k} {v}" for k, v in tt[:12]) + ".")
    w("")
    if raw:
        w("Unclassified draws (`raw`): " + ", ".join(f"{k or '?'} {v}" for k, v in raw.most_common()) + ".")
    else:
        w("Unclassified draws (`raw`): none.")
    w("")
    w("Mega Evolutions by species: " + ", ".join(f"{k} {v}" for k, v in megas.most_common()) + ".")
    w("")
    w("## Never occurred")
    w("")
    w("Doubles-relevant moves legal in M-C (`stage5.json` moves) that no Pokemon used. Relevant = target type "
      f"{', '.join(sorted(DOUBLES_TARGETS))}, or on the curated list in `doubles_summary.py`.")
    w("")
    rel_moves = sorted(m for m in legal_moves if targets.get(m) in DOUBLES_TARGETS or m in DOUBLES_MOVES)
    never_m = [m for m in rel_moves if not move_uses[m]]
    used_m = [m for m in rel_moves if move_uses[m]]
    w(f"{len(never_m)} of {len(rel_moves)} never used:")
    w("")
    w(", ".join(f"{sd['names'].get(m, m)} ({targets.get(m)})" for m in never_m) + ".")
    w("")
    w(f"Used ({len(used_m)}): " + ", ".join(f"{sd['names'].get(m, m)} {move_uses[m]}" for m in used_m) + ".")
    w("")
    w("Doubles-relevant abilities legal in M-C (base and Mega abilities of `stage5.json` species) by whether they "
      "stood on the field and whether the log ever named them:")
    w("")
    rel_ab = sorted(a for a in legal_abilities if a in DOUBLES_ABILITIES)
    never_field = [a for a in rel_ab if not ability_field[a] and not ability_shown[a]]
    field_silent = [a for a in rel_ab if ability_field[a] and not ability_shown[a]]
    shown = [a for a in rel_ab if ability_shown[a]]
    name = lambda a: sd["abilityNames"].get(a, a)  # noqa: E731
    w(f"- never seen ({len(never_field)}): not on the field at any decision and never named in the log: "
      + (", ".join(name(a) for a in never_field) or "none") + ".")
    w(f"- on the field, never named in the log ({len(field_silent)}): "
      + (", ".join(f"{name(a)} ({ability_field[a]} position-steps)" for a in field_silent) or "none") + ".")
    w(f"- named in the log ({len(shown)}): " + (", ".join(f"{name(a)} {ability_shown[a]}" for a in shown) or "none")
      + ".")
    w("")
    w("The teams are singles (BSS) ladder teams, so doubles support moves are rare; scenario generators should "
      "target the lists above.")
    w("")
    os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
    with open(args.out, "w", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(lines))
    print(args.out)


if __name__ == "__main__":
    main()
