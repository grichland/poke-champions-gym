"""Repairs natures and stat points that contradict a set's moves, in a CG team file (one team per line).

Natures and stat points are never revealed in a ranked game, so pools read from battles guess them. This tool
changes only `nature` and `evs`; species, item, ability, moves and gender stay as written. Rules, per member
with four moves (attacking moves counted per stat: Body Press uses Defence; Foul Play and fixed-damage moves
use neither):
  H1  two or more attacking moves, all of one category, and the nature lowers the stat they use
  H2  the nature raises Attack or Sp. Atk and no move uses it
      H1/H2 repair: the nature keeps its raised stat and lowers the unused attacking stat instead (Jolly ->
      Timid); if it raised the unused attacking stat, it raises the used one (Modest -> Adamant, Brave ->
      Quiet). Points in the unused attacking stat go to the used one up to 32, then HP, then the lower of
      Def / Sp. Def.
  H3  16 or more points in an attacking stat no move uses: moved the same way
  H4  fewer than 60 points: the written rule of showdown_sheets.rule_spread (nature after H1/H2)
  H5  three or more attacking moves of one category and exactly one of the other, and a nature that lowers the
      majority's stat (not when the majority's stat has no points and HP and the defences hold 60 or more):
      a nature that lowers a defence instead (the one with the higher base stat): Naive / Hasty when the
      nature raised Speed, else the one raising the majority's stat (Rash / Mild, Naughty / Lonely); the
      minority's points go to the majority's stat up to 32, then HP, then the lower of Def / Sp. Def.
Left alone (counted): members with fewer than four moves; for H1 to H3 also mixed attackers (both attacking
stats used) and walls (at most one attacking move); H5 judges only mixed attackers.

Unchanged teams keep their exact text; a changed team is written in the file's own compact layout.
Move categories come from the engine tables (engine/src/sim/data/generated.rs), or from a Showdown checkout
(--showdown DIR, its data/moves.ts) when the tables are not there.

usage: python tools/pools/repair_spreads.py IN.json --out OUT.json [--report report.json] [--check]
Standard library only."""

import argparse
import json
import re
import sys
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(Path(__file__).resolve().parent))
from showdown_sheets import NO_OWN_STAT, STATS, Names, rule_spread, to_id  # noqa: E402

ATTACK = ("atk", "spa")


class ShowdownMoves(Names):
    """Names with the move table read from a Showdown checkout's data/moves.ts instead of the engine tables."""

    def __init__(self, data_dir: Path, showdown: Path):
        self.species = json.loads((data_dir / "species.json").read_text(encoding="utf-8"))
        self.natures = json.loads((data_dir / "natures.json").read_text(encoding="utf-8"))
        self.items, self.abilities, self.gender, self.moves = {}, {}, {}, {}
        text = (showdown / "data" / "moves.ts").read_text(encoding="utf-8")
        for m in re.finditer(r"^\t(\w+): \{(.*?)^\t\},", text, re.S | re.M):
            body = m.group(2)
            cat = re.search(r'category: "(\w+)"', body)
            if cat:
                self.moves[m.group(1)] = {"name": m.group(1), "cat": cat.group(1), "bp": 0,
                                          "def": "overrideOffensiveStat: 'def'" in body}


def uses(names, s) -> Counter:
    c = Counter()
    for m in s["moves"]:
        md = names.moves.get(to_id(m))
        if not md or md["cat"] == "Status" or to_id(m) in NO_OWN_STAT:
            continue
        c["def" if md["def"] else ("atk" if md["cat"] == "Physical" else "spa")] += 1
    return c


def kind(names, s):
    """'few_moves', 'mixed', 'wall' or None (a member the hard checks judge), and the move counts."""
    c = uses(names, s)
    if len(s["moves"]) < 4:
        return "few_moves", c
    if c["atk"] and c["spa"]:
        return "mixed", c
    if sum(c.values()) <= 1:
        return "wall", c
    return None, c


def flags(names, s):
    """Hard checks H1..H4 that fire on a member, and its leave-alone kind."""
    k, c = kind(names, s)
    if k == "few_moves":
        return [], k
    nat = names.natures[to_id(s["nature"])]
    plus, minus = nat["plus"], nat["minus"]
    out = []
    if k is None:
        cats = [x for x in ("atk", "spa", "def") if c[x]]
        if sum(c.values()) >= 2 and len(cats) == 1 and minus == cats[0]:
            out.append("H1")
        if plus in ATTACK and not c[plus]:
            out.append("H2")
        if any(s["evs"][x] >= 16 and not c[x] for x in ATTACK):
            out.append("H3")
    if k == "mixed" and h5_split(c) and h5_fires(s, c, minus):
        out.append("H5")
    if sum(s["evs"].values()) < 60:
        out.append("H4")
    return out, k


def h5_split(c):
    """(majority, minority) attacking stat of a 3+ / 1 split, or None."""
    for maj, mnr in (("atk", "spa"), ("spa", "atk")):
        if c[maj] >= 3 and c[mnr] == 1:
            return maj, mnr
    return None


def h5_fires(s, c, minus):
    maj, _ = h5_split(c)
    ev = s["evs"]
    wall = ev[maj] == 0 and ev["hp"] + ev["def"] + ev["spd"] >= 60  # a bulky set, not a mistaken attacker
    return minus == maj and not wall


def nature_by(names, plus, minus):
    for v in names.natures.values():
        if v["plus"] == plus and v["minus"] == minus:
            return v["name"]
    raise KeyError((plus, minus))


def move_points(names, s, ev, src, used):
    """Moves src's points to `used` up to 32, then HP, then the lower of Def / Sp. Def, then the other."""
    pts, ev[src] = ev[src], 0
    base = names.species[to_id(s["species"])]["baseStats"]
    low = min(("def", "spd"), key=lambda x: (ev[x], base[x]))
    for t in ([used] if used else []) + ["hp", low, "spd" if low == "def" else "def"]:
        add = min(pts, 32 - ev[t])
        ev[t] += add
        pts -= add
    return ev


def repair(names, s):
    """(new set, rules applied); the set unchanged and [] when nothing fires."""
    fired, k = flags(names, s)
    if not fired:
        return s, []
    _, c = kind(names, s)
    new = dict(s)
    ev = dict(s["evs"])
    used = "atk" if c["atk"] else ("spa" if c["spa"] else None)
    unused = {"atk": "spa", "spa": "atk"}.get(used, "atk")
    if "H1" in fired or "H2" in fired:
        nat = names.natures[to_id(s["nature"])]
        plus, minus = nat["plus"], nat["minus"]
        target = used or ("def" if c["def"] else None)
        plus2 = target if plus == unused and target else plus
        minus2 = unused if minus == target else minus
        if plus2 == minus2:  # e.g. a Defence-only attacker: lower the other attacking stat
            minus2 = "spa" if plus2 != "spa" else "atk"
        new["nature"] = nature_by(names, plus2, minus2)
        if ev[unused]:
            ev = move_points(names, s, ev, unused, used)
    if "H3" in fired:
        for x in ATTACK:
            if ev[x] >= 16 and not c[x]:
                ev = move_points(names, s, ev, x, used)
    if "H5" in fired:
        maj, mnr = h5_split(c)
        nat = names.natures[to_id(s["nature"])]
        base = names.species[to_id(s["species"])]["baseStats"]
        lower = "def" if base["def"] >= base["spd"] else "spd"
        new["nature"] = nature_by(names, "spe" if nat["plus"] == "spe" else maj, lower)
        if ev[mnr]:
            ev = move_points(names, s, ev, mnr, maj)
    if "H4" in fired:
        ev, _ = rule_spread(names, {**s, "nature": new["nature"]})
    new["evs"] = {x: ev[x] for x in STATS}
    return new, fired


def read_pool(path: Path):
    """(lines, newline, [(line index, team)]): teams are the lines between the brackets, each a list of sets or
    a dated object holding them under "team" (docs/guide.md, "Dated teams and builds")."""
    raw = path.read_bytes().decode("utf-8")
    nl = "\r\n" if "\r\n" in raw else "\n"
    lines = raw.split(nl)
    teams = []
    for i, line in enumerate(lines):
        t = line.strip()
        if t.startswith("[{") or t.startswith('{"'):
            teams.append((i, json.loads(t.rstrip(","))))
    assert json.loads(raw) == [t for _, t in teams], "not one team per line"
    return lines, nl, teams


def sets_of(entry) -> list:
    """A team's sets: the entry itself, or a dated object's "team"."""
    return entry["team"] if isinstance(entry, dict) else entry


def dumps_team(team) -> str:
    return json.dumps(team, ensure_ascii=False, separators=(",", ":"))


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("pool")
    ap.add_argument("--out", help="repaired pool (same layout); omit with --check")
    ap.add_argument("--report", help="JSON file listing every change")
    ap.add_argument("--check", action="store_true", help="only count what the hard checks flag")
    ap.add_argument("--data", default=str(ROOT / "data"))
    ap.add_argument("--generated", default=str(ROOT / "engine" / "src" / "sim" / "data" / "generated.rs"))
    ap.add_argument("--showdown", help="Showdown checkout, for move categories when --generated is missing")
    a = ap.parse_args()

    gen = Path(a.generated)
    names = Names(Path(a.data), gen) if gen.is_file() else ShowdownMoves(Path(a.data), Path(a.showdown))
    lines, nl, teams = read_pool(Path(a.pool))
    counts, alone, changes = Counter(), Counter(), []
    for li, entry in teams:
        team = sets_of(entry)
        new_team = []
        for m, s in enumerate(team):
            fired, k = flags(names, s)
            alone[k or "judged"] += 1
            for f in fired:
                counts[f] += 1
            if a.check or not fired:
                new_team.append(s)
                continue
            r, rules = repair(names, s)
            new_team.append(r)
            changes.append({"team": len([1 for x, _ in teams if x < li]), "member": m, "species": s["species"],
                            "rules": rules, "moves": s["moves"], "kind": k,
                            "before": {"nature": s["nature"], "evs": s["evs"]},
                            "after": {"nature": r["nature"], "evs": r["evs"]}})
        if new_team != team:
            end = "," if lines[li].rstrip().endswith(",") else ""
            lines[li] = dumps_team(dict(entry, team=new_team) if isinstance(entry, dict) else new_team) + end
    summary = {"teams": len(teams), "members": sum(len(sets_of(t)) for _, t in teams), "flags": dict(sorted(counts.items())),
               "members_by_kind": dict(sorted(alone.items())), "members_changed": len(changes)}
    print(json.dumps(summary))
    if a.report:
        Path(a.report).write_text(json.dumps({"summary": summary, "changes": changes}, indent=1,
                                             ensure_ascii=False) + "\n", encoding="utf-8")
    if a.out and not a.check:
        out = nl.join(lines)
        assert len(json.loads(out)) == len(teams)
        Path(a.out).write_bytes(out.encode("utf-8"))
    return 0


if __name__ == "__main__":
    sys.exit(main())
