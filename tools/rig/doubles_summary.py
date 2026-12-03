#!/usr/bin/env python3
"""Coverage of doubles tape sets: what each set exercised, side by side, and which doubles-relevant moves and
abilities legal in Reg M-D never came up in any of them. Writes a Markdown report.

    RIG_NODE=<node.exe> SHOWDOWN_DIR=<pokemon-showdown checkout> python tools/rig/doubles_summary.py \\
        ladder=tools/rig/data/doubles/tapes pool=tools/rig/data/doubles/tapes-doubles-pool \\
        scenarios=tools/rig/data/doubles/tapes-scenarios --out tools/rig/results/doubles-tapes-summary.md

Relevant moves and abilities, legal pools and move targets come from tools/rig/gen/doubles_pool.js (Showdown data).
"""
import argparse
import collections
import glob
import gzip
import json
import os
import re
import statistics
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import driver  # noqa: E402

SPREAD = {"allAdjacent", "allAdjacentFoes"}
PROTECTS = {"protect", "detect", "spikyshield", "kingsshield", "banefulbunker", "silktrap", "burningbulwark", "obstruct"}


def mid(name):
    return "".join(c for c in name.lower() if c.isalnum())


def pool_data():
    js = os.path.join(driver.REPO, "tools", "rig", "gen", "doubles_pool.js")
    r = subprocess.run([driver.NODE, js, "data"], capture_output=True, text=True, encoding="utf-8", check=True)
    return json.loads(r.stdout)


class SetStats:
    def __init__(self, name, path, moves):
        self.name, self.path, self.mv = name, path, moves
        self.c = collections.Counter()
        self.turns, self.steps = [], []
        self.move_uses = collections.Counter()
        self.ab_field = collections.Counter()
        self.ab_shown = collections.Counter()
        self.shuffles = collections.Counter()
        self.megas = collections.Counter()
        self.keys = collections.Counter()
        self.tapes = 0
        for p in sorted(glob.glob(os.path.join(path, "*.jsonl.gz"))):
            self.read([json.loads(line) for line in gzip.open(p, "rt", encoding="utf-8")])

    def read(self, recs):
        c = self.c
        self.tapes += 1
        end = recs[-1]
        if end.get("type") == "end":
            c["ended"] += bool(not end.get("capped"))
            c["stopped"] += bool(end.get("capped"))
            self.turns.append(end.get("turn") or 0)
            self.steps.append(end.get("steps") or 0)
        else:
            c["errors"] += 1
        for r in recs:
            if r.get("type") not in ("new", "step"):
                continue
            for e in r.get("events", []):
                self.keys[e["key"]] += 1
                if e.get("moot"):
                    c["moot_" + e["key"]] += 1
                if e["key"] == "shuffle":
                    self.shuffles[(e["what"], len(e["items"]))] += 1
            if r.get("type") == "step":
                for s in driver.SIDES:
                    o = r["options"][s]
                    if o["kind"] == "replace":
                        c["replace_requests"] += 1
                        if sum(po["kind"] == "switch" for po in o["active"]) == 2:
                            c["replace_both"] += 1
                            c["replace_both_one_passes"] += o["need"] == 1
                    if o["kind"] == "turn" and any(po.get("hidden") for po in o["active"]):
                        c["hidden_offered"] += 1
                    for ch in r["choices"].get(s, []):
                        p = ch.split()
                        if p[0] == "move" and len(p) > 2 and p[2].startswith("-"):
                            c["ally_target_choice"] += 1
                if sum(1 for o in r["options"].values() if o["kind"] == "replace") == 2:
                    c["both_sides_replace"] += 1
            log = r.get("log", [])
            for i, line in enumerate(log):
                parts = line.split("|")
                tag = parts[1] if len(parts) > 1 else ""
                if tag == "move" and len(parts) > 3:
                    m = mid(parts[3])
                    self.move_uses[m] += 1
                    if self.mv.get(m, {}).get("target") in SPREAD:
                        c["spread_uses"] += 1
                    if "[spread]" in line:
                        c["spread_two_plus"] += 1
                        foe = "p2" if parts[2].startswith("p1") else "p1"
                        f = set()
                        for nxt in log[i + 1:]:
                            if nxt.startswith("|move|"):
                                break
                            if nxt.startswith(f"|faint|{foe}"):
                                f.add(nxt.split("|")[2][:3])
                        c["spread_double_ko"] += len(f) == 2
                elif tag == "-singleturn" and len(parts) > 3:
                    c["singleturn:" + mid(parts[3].replace("move: ", ""))] += 1
                elif tag == "-activate" and len(parts) > 3:
                    c["activate:" + mid(parts[3].replace("move: ", "").replace("ability: ", ""))] += 1
                elif tag == "swap":
                    c["swap"] += 1
                elif tag == "-mega" and len(parts) > 3:
                    self.megas[mid(parts[3])] += 1
                elif tag == "faint":
                    c["faints"] += 1
                for seg in parts[2:]:
                    mm = re.match(r"(?:\[from\] )?ability: (.+)", seg)
                    if mm:
                        self.ab_shown[mid(mm.group(1))] += 1
                if tag == "-ability" and len(parts) > 3:
                    self.ab_shown[mid(parts[3])] += 1
                    if parts[3] == "Intimidate":
                        c["intimidate"] += 1
            st = r.get("state")
            if st:
                for s in driver.SIDES:
                    side = st["sides"][s]
                    for a in side["active"]:
                        if a is not None and not side["pokemon"][a]["fainted"]:
                            self.ab_field[side["pokemon"][a]["ability"]] += 1


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("sets", nargs="+", help="name=directory of tapes")
    ap.add_argument("--out", default=os.path.join(driver.REPO, "tools", "rig", "results", "doubles-tapes-summary.md"))
    args = ap.parse_args()
    d = pool_data()
    mv = d["moves"]
    rel_moves = sorted({m for sp in d["species"] for m in sp["moves"] if mv[m]["why"]})
    rel_ab = sorted({a for sp in d["species"] for a in sp["abilities"] + sp["megaAbilities"]
                     if d["abilities"].get(a, {}).get("why")})
    sets = [SetStats(n, p, mv) for n, p in (x.split("=", 1) for x in args.sets)]
    rows = []

    def row(label, f, how=""):
        rows.append((label, [f(s) for s in sets], how))

    def med(x):
        return statistics.median(x) if x else 0

    row("tapes", lambda s: s.tapes)
    row("battles finished / stopped early / errors", lambda s: f"{s.c['ended']} / {s.c['stopped']} / {s.c['errors']}",
        "scenario tapes stop once their effect happened")
    row("turns (total, median)", lambda s: f"{sum(s.turns)}, {med(s.turns)}")
    row("decisions (steps)", lambda s: sum(s.steps))
    row("faints", lambda s: s.c["faints"])
    row("Mega Evolutions", lambda s: sum(s.megas.values()))
    row("spread-move uses", lambda s: s.c["spread_uses"], "moves targeting allAdjacent / allAdjacentFoes")
    row("spread moves hitting 2+", lambda s: s.c["spread_two_plus"], "`[spread]` on the move line")
    row("spread move knocking out both foes", lambda s: s.c["spread_double_ko"])
    row("Follow Me / Rage Powder / Spotlight used", lambda s: " / ".join(
        str(s.move_uses[m]) for m in ("followme", "ragepowder", "spotlight")))
    row("Lightning Rod / Storm Drain shown", lambda s: f"{s.ab_shown['lightningrod']} / {s.ab_shown['stormdrain']}")
    row("Protect-family used / blocks", lambda s: f"{sum(s.move_uses[m] for m in PROTECTS)} / {s.c['activate:protect']}")
    row("Wide Guard used / blocks", lambda s: f"{s.move_uses['wideguard']} / {s.c['activate:wideguard']}")
    row("Quick Guard used / blocks", lambda s: f"{s.move_uses['quickguard']} / {s.c['activate:quickguard']}")
    row("Helping Hand used / boosts", lambda s: f"{s.move_uses['helpinghand']} / {s.c['singleturn:helpinghand']}")
    row("Ally Switch used / swaps", lambda s: f"{s.move_uses['allyswitch']} / {s.c['swap']}")
    row("After You / Quash / Instruct taking effect", lambda s: f"{s.c['activate:afteryou']} / {s.c['activate:quash']} / "
        f"{s.c['singleturn:instruct']}")
    row("Fake Out / Tailwind / Trick Room used", lambda s: " / ".join(
        str(s.move_uses[m]) for m in ("fakeout", "tailwind", "trickroom")))
    row("Intimidate activations", lambda s: s.c["intimidate"])
    row("Symbiosis / Friend Guard / Telepathy shown", lambda s: " / ".join(
        str(s.ab_shown[a]) for a in ("symbiosis", "friendguard", "telepathy")))
    row("moves aimed at the ally", lambda s: s.c["ally_target_choice"], "choices with location -1/-2")
    row("replace requests (per side)", lambda s: s.c["replace_requests"])
    row("both positions replaced / one must pass", lambda s: f"{s.c['replace_both']} / {s.c['replace_both_one_passes']}")
    row("both sides replace at once", lambda s: s.c["both_sides_replace"])
    row("turns with hidden choices offered", lambda s: s.c["hidden_offered"], "never drawn by the recorder")
    for n in (2, 3, 4):
        row(f"shuffles of {n} (action / pokemon / handler)", lambda s, n=n: " / ".join(
            str(s.shuffles[(w, n)]) for w in ("action", "pokemon", "handler")))
    row("`target` events (moot)", lambda s: f"{s.keys['target']} ({s.c['moot_target']})")
    row("`shuffle` events (moot)", lambda s: f"{s.keys['shuffle']} ({s.c['moot_shuffle']})")
    row("`insert` events", lambda s: s.keys["insert"])
    row("`raw` (unclassified) events", lambda s: s.keys["raw"])
    row(f"relevant moves used (of {len(rel_moves)})", lambda s: sum(1 for m in rel_moves if s.move_uses[m]))
    row(f"relevant abilities named in the log (of {len(rel_ab)})", lambda s: sum(1 for a in rel_ab if s.ab_shown[a]))
    row(f"relevant abilities on the field (of {len(rel_ab)})", lambda s: sum(1 for a in rel_ab if s.ab_field[a]))

    out = ["# Doubles tapes: coverage", "",
           "Generated by `tools/rig/doubles_summary.py` "
           + " ".join(f"`{s.name}={os.path.relpath(s.path, driver.REPO).replace(os.sep, '/')}`" for s in sets) + ".", "",
           "Sets: `ladder` = 200 battles, singles ladder teams (`tools/rig/data/teams.json`), uniform random choices "
           "(`doubles_record.py --battles 200 --seed 1`); `pool` = 400 battles, generated doubles teams "
           "(`tools/rig/data/doubles/teams.json`), weighted choices (`--battles 400 --seed 2 --weighted --teams ...`); "
           "`scenarios` = the hand scenarios of `tools/rig/gen/doubles_scenarios.py`; `regmd` = 500 battles, the generated "
           "M-D doubles coverage teams (`tools/rig/data/doubles/coverage_teams.json`, 45 Commander teams), weighted choices "
           "(`--battles 500 --seed 13 --weighted --teams ...`).", "",
           "Relevant moves and abilities are Showdown's data read by `tools/rig/gen/doubles_pool.js` (target types "
           "spread / ally / ally side / random, handlers reading allies, several foes, redirection, turn order or "
           "spread hits, plus a short named list), limited to what a legal species can have.", "",
           "| What | " + " | ".join(s.name for s in sets) + " | Note |",
           "|---|" + "---|" * len(sets) + "---|"]
    for label, vals, how in rows:
        out.append(f"| {label} | " + " | ".join(str(v) for v in vals) + f" | {how} |")
    out.append("")
    any_move = lambda m: sum(s.move_uses[m] for s in sets)  # noqa: E731
    any_ab = lambda a: sum(s.ab_shown[a] for s in sets)  # noqa: E731
    any_field = lambda a: sum(s.ab_field[a] for s in sets)  # noqa: E731
    never_m = [m for m in rel_moves if not any_move(m)]
    never_a = [a for a in rel_ab if not any_ab(a) and not any_field(a)]
    silent_a = [a for a in rel_ab if not any_ab(a) and any_field(a)]
    name_a = lambda a: d["abilities"][a]["name"]  # noqa: E731
    out += ["## Never occurred in any set", "",
            f"Relevant moves never used ({len(never_m)} of {len(rel_moves)}): "
            + (", ".join(f"{mv[m]['name']} ({mv[m]['target']})" for m in never_m) or "none") + ".", "",
            f"Relevant abilities never on the field and never named ({len(never_a)} of {len(rel_ab)}): "
            + (", ".join(name_a(a) for a in never_a) or "none") + ".", "",
            f"On the field but never named in the log ({len(silent_a)}; most act without a message, so this shows "
            "they were present, not that their rule ran): "
            + (", ".join(f"{name_a(a)} ({any_field(a)} position-steps)" for a in silent_a) or "none") + ".", ""]
    for s in sets:
        nm = [m for m in rel_moves if not s.move_uses[m]]
        out.append(f"- `{s.name}` alone: {len(nm)} relevant moves never used, "
                   f"{sum(1 for a in rel_ab if not s.ab_shown[a] and not s.ab_field[a])} relevant abilities never seen.")
    out.append("")
    os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
    with open(args.out, "w", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(out))
    print(args.out)


if __name__ == "__main__":
    main()
