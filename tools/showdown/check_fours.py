"""Reference weights of the fours a side may bring, as exact fractions, for the Rust weights to be compared with.

usage: python tools/showdown/check_fours.py --brings COUNTS_FILE --out FILE [--set SET_DIR] [--teams TEAMS_FILE]...

For each roster (every team of the set's teams.json, then every team of each teams file) it writes, from the
functions of tables.py: the 15 product-rule weights and the 15 pair-rule weights (normalised over the 15), the
six lead weights of each four (normalised over the four's six pairs), and cases (members seen, two leads) with
their candidate fours and the combined weight (four weight times lead weight, normalised over the candidates)
under both rules. The cases of a roster: for each pair of leads, the leads alone, the leads and the lowest
other index, the leads and the two lowest. For each side of each game of the set it writes the cases the game
showed (the members seen as they came in), under both rules with and without the lead weight, and, for a side
with four seen, its four.

Output: JSON lines, a header then one line per roster and one per side; fractions as "n/d" text. Reads the set
itself (games.jsonl.gz, teams.json); writes only --out, whose folder must lie outside every git work tree or be
ignored there. Standard library only.
"""

import argparse
import json
import sys
from itertools import combinations
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from common import require_private_dir, run_guarded, to_id  # noqa: E402
from tables import TableError, lead_rule, pair_rule, product_rule, read_set, read_sides  # noqa: E402

FORMAT = 1
FOURS = list(combinations(range(6), 4))
LEAD_PAIRS = list(combinations(range(4), 2))
VARIANTS = (("product", product_rule, True), ("pair", pair_rule, True),
            ("product_no_lead", product_rule, False), ("pair_no_lead", pair_rule, False))


def frac(x) -> str:
    return "%d/%d" % (x.numerator, x.denominator)


def roster_problem(roster) -> str:
    if len(roster) != 6:
        return "not six members"
    if len({to_id(x) for x in roster}) != 6:
        return "two members of one species"
    return ""


class Roster:
    """The exact weights of one roster of six."""

    def __init__(self, brings, roster):
        self.roster = roster
        self.rule = {"product": dict(product_rule(brings, roster)), "pair": dict(pair_rule(brings, roster))}
        self.lead = {f: dict(lead_rule(brings, [roster[i] for i in f])) for f in FOURS}

    def case(self, seen, leads, variants=VARIANTS) -> dict:
        """The candidates and combined weights for members seen and two leads (roster indices)."""
        out = {"seen": sorted(seen), "leads": sorted(leads)}
        e = set(seen) | set(leads)
        if len(leads) != 2 or leads[0] == leads[1]:
            out["error"] = "leads"
            return out
        if len(e) > 4:
            out["error"] = "more than four"
            return out
        a, b = sorted(leads)
        cands = [f for f in FOURS if e <= set(f)]
        out["candidates"] = [list(f) for f in cands]
        for name, rule, lead in variants:
            base = self.rule[name.split("_")[0]]
            rows = [base[f] * (self.lead[f][(f.index(a), f.index(b))] if lead else 1) for f in cands]
            total = sum(rows)
            out[name] = [frac(w / total) for w in rows]
        return out

    def line(self) -> dict:
        cases = []
        for a, b in combinations(range(6), 2):
            rest = [i for i in range(6) if i not in (a, b)]
            for k in range(3):
                cases.append(self.case([a, b] + rest[:k], [a, b], VARIANTS[:2]))
        return {"product": [frac(self.rule["product"][f]) for f in FOURS],
                "pair": [frac(self.rule["pair"][f]) for f in FOURS],
                "lead": [[frac(self.lead[f][p]) for p in LEAD_PAIRS] for f in FOURS],
                "cases": cases}


def side_cases(r: Roster, side) -> list:
    """The cases a side showed: the members seen as they came in, from the two leads on."""
    roster = side["roster"]
    seen = [roster.index(x) for x in side["seen"]]
    if side["leads"] is None:
        return [r.case(seen, [])]
    leads = list(side["leads"])
    out, last = [], None
    for k in range(2, len(seen) + 1):
        e = sorted(set(leads) | set(seen[:k]))
        if e == last:
            continue
        last = e
        out.append(r.case(e, leads))
        if len(e) > 4:
            break
    return out or [r.case(leads, leads)]


def reference(brings, rosters, games=(), set_teams=()):
    """Header, roster lines and side lines. rosters: (source, species list); the first ones are the set's
    teams.json (set_teams) in order, so the games' team indices point there."""
    lines, made = [], []
    for k, (source, roster) in enumerate(rosters):
        e = {"roster": k, "source": source, "species": roster}
        why = roster_problem(roster)
        r = None
        if why:
            e["error"] = why
        else:
            r = Roster(brings, roster)
            e.update(r.line())
        made.append(r)
        lines.append(e)
    sides = []
    for i, g in enumerate(games):
        for side in read_sides(g, i, set_teams):
            t = side["team"]
            e = {"side": len(sides), "roster": t}
            r = made[t]
            if r is None:
                e["error"] = lines[t]["error"]
            else:
                if len(side["seen"]) == 4:
                    e["true_four"] = sorted(side["roster"].index(x) for x in side["seen"])
                e["cases"] = side_cases(r, side)
            sides.append(e)
    head = {"format": FORMAT, "fours": [list(f) for f in FOURS], "lead_pairs": [list(p) for p in LEAD_PAIRS],
            "variants": [v[0] for v in VARIANTS], "rosters": len(lines), "sides": len(sides)}
    return [head] + lines + sides


def teams_of(path) -> list:
    data = json.loads(Path(path).read_text(encoding="utf-8"))
    return [[s["species"] for s in (t["team"] if isinstance(t, dict) else t)] for t in data]


def main(argv=None) -> int:
    return run_guarded(_main, argv)


def _main(argv) -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--brings", required=True, help="the counts file (doubles_brings.json)")
    ap.add_argument("--out", required=True, help="the reference file to write (its folder outside git, or ignored)")
    ap.add_argument("--set", help="a clean set folder: its teams and the sides of its games")
    ap.add_argument("--teams", action="append", default=[], help="a teams file (may repeat)")
    a = ap.parse_args(argv)
    if not a.set and not a.teams:
        ap.error("give --set or --teams")
    out = Path(a.out).resolve()
    require_private_dir(out.parent, "--out")
    brings = json.loads(Path(a.brings).read_text(encoding="utf-8"))
    rosters, games, set_teams = [], [], []
    if a.set:
        games, set_teams, _, _ = read_set(a.set)
        rosters += [("set", [s["species"] for s in t]) for t in set_teams]
    for p in a.teams:
        rosters += [(Path(p).name, t) for t in teams_of(p)]
    try:
        lines = reference(brings, rosters, games, set_teams)
    except TableError as e:
        raise SystemExit("stopped: %s" % e) from None
    out.parent.mkdir(parents=True, exist_ok=True)
    with open(out, "w", encoding="utf-8", newline="\n") as f:
        for x in lines:
            f.write(json.dumps(x, ensure_ascii=False, separators=(",", ":")) + "\n")
    body = lines[1:]
    print(json.dumps({"rosters": lines[0]["rosters"], "sides": lines[0]["sides"],
                      "roster_errors": sum(1 for x in body if "roster" in x and "side" not in x and "error" in x),
                      "cases": sum(len(x.get("cases", [])) for x in body),
                      "case_errors": sum(1 for x in body for c in x.get("cases", []) if "error" in c)},
                     sort_keys=True))
    return 0


if __name__ == "__main__":
    sys.exit(main())
