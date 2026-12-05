"""Checks CG team files against a ruleset (data/rulesets/<name>.json, ids from data/ids.json, species abilities
and natures from data/). A team file is a list of teams, each a list of Showdown sets (species, item, ability,
moves, nature, evs, ...). Standard library only.

usage: python tools/data/check_team.py <teams.json> [more files] --ruleset regmd-singles [--show 10]
Exit status 1 when a team fails."""

import argparse
import json
import re
import sys
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
DATA = ROOT / "data"
STATS = ("hp", "atk", "def", "spa", "spd", "spe")


def to_id(s) -> str:
    return re.sub(r"[^a-z0-9]+", "", str(s or "").lower())


def load(path: Path):
    return json.loads(path.read_text(encoding="utf-8"))


class Ruleset:
    def __init__(self, name: str, ids_path: Path):
        p = Path(name)
        self.path = p if p.is_file() else DATA / "rulesets" / f"{name}.json"
        r = load(self.path)
        ids = load(ids_path)
        self.r = r
        self.ids = {t: ids[t] for t in ("species", "moves", "items", "abilities")}
        legal = r["legal"]
        self.team_species = set(legal["team_species"])
        self.any_species = set(legal["species"])
        self.moves = set(legal["moves"])
        self.items = set(legal["items"])
        self.abilities = set(legal["abilities"])
        self.learn = {int(s): set(m) for s, m in r["learnsets"]["by_species"].items()}
        self.required_item = {int(s): set(i) for s, i in r.get("required_item", {}).items()}
        self.species_data = load(DATA / "species.json")
        self.natures = load(DATA / "natures.json")

    def check_set(self, s, problems: list):
        """Appends (kind, message) for one set; returns the species id or None."""
        if not isinstance(s, dict):
            problems.append(("set", "not an object"))
            return None
        sp = to_id(s.get("species"))
        sid = self.ids["species"].get(sp)
        if sid is None:
            problems.append(("species unknown", sp))
            return None
        if sid not in self.team_species:
            kind = "species battle-only" if sid in self.any_species else "species not legal"
            problems.append((kind, sp))
        item = to_id(s.get("item"))
        if item:
            iid = self.ids["items"].get(item)
            if iid is None:
                problems.append(("item unknown", item))
            elif iid not in self.items:
                problems.append(("item not legal", item))
        if sid in self.required_item and self.ids["items"].get(item) not in self.required_item[sid]:
            problems.append(("required item", f"{sp} holds {item or 'nothing'}"))
        ab = to_id(s.get("ability"))
        aid = self.ids["abilities"].get(ab)
        if not ab or aid is None:
            problems.append(("ability unknown", ab))
        elif aid not in self.abilities:
            problems.append(("ability not legal", ab))
        elif ab not in self.species_data.get(sp, {}).get("abilities", {}).values():
            # Showdown's validator accepts the first ability of the Mega the held stone gives, and rewrites the
            # set to the species' first ability (sim/team-validator.ts validateSet)
            mega = self.species_data.get(sp, {}).get("megas", {}).get(item)
            first = self.species_data.get(sp, {}).get("abilities", {}).get("0")
            if mega and self.species_data.get(mega, {}).get("abilities", {}).get("0") == ab:
                problems.append(("warning: Mega's ability, Showdown rewrites it", f"{sp} {ab} -> {first}"))
            else:
                problems.append(("ability not of species", f"{sp} {ab}"))
        moves = [to_id(m) for m in (s.get("moves") or []) if to_id(m)]
        if not 1 <= len(moves) <= self.r["team"]["max_moves"]:
            problems.append(("move count", f"{sp} {len(moves)}"))
        if not self.r["clauses"]["duplicate_moves"] and len(set(moves)) != len(moves):
            problems.append(("duplicate move", f"{sp} {moves}"))
        for m in moves:
            mid = self.ids["moves"].get(m)
            if mid is None:
                problems.append(("move unknown", m))
            elif mid not in self.moves:
                problems.append(("move not legal", m))
            elif sid in self.learn and mid not in self.learn[sid]:
                problems.append(("move not learnable", f"{sp} {m}"))
        nature = to_id(s.get("nature"))
        if nature and nature not in self.natures:
            problems.append(("nature unknown", nature))
        sp_rule = self.r["stat_points"]
        evs = s.get("evs") or {}
        total = 0
        for k, x in evs.items():
            if k not in STATS or not isinstance(x, int) or x < 0:
                problems.append(("stat points", f"{sp} {k}={x}"))
                continue
            total += x
            if sp_rule["per_stat"] is not None and x > sp_rule["per_stat"]:
                problems.append(("stat points per stat", f"{sp} {k}={x}"))
        if sp_rule["total"] is not None and total > sp_rule["total"]:
            problems.append(("stat points total", f"{sp} {total}"))
        ivs = s.get("ivs")
        if ivs and sp_rule["ivs"] is not None and any(ivs.get(k, sp_rule["ivs"]) != sp_rule["ivs"] for k in STATS):
            problems.append(("ivs", f"{sp} {ivs}"))
        lv = s.get("level")
        lvr = self.r["level"]
        if lv is not None and not (isinstance(lv, int) and lvr["min"] <= lv <= lvr["max"]):
            problems.append(("level", f"{sp} {lv}"))
        return sp

    def check_team(self, team) -> list:
        problems = []
        if not isinstance(team, list):
            return [("team", "not a list")]
        t = self.r["team"]
        if not t["min"] <= len(team) <= t["max"]:
            problems.append(("team size", str(len(team))))
        species = [self.check_set(s, problems) for s in team]
        c = self.r["clauses"]
        if c["species_clause"]:
            bases = Counter(self.species_data[x]["baseSpecies"] for x in species if x in self.species_data)
            problems += [("species clause", b) for b, n in bases.items() if n > 1]
        if c["item_clause"]:
            held = Counter(to_id(s.get("item")) for s in team if isinstance(s, dict) and to_id(s.get("item")))
            problems += [("item clause", i) for i, n in held.items() if n > c["item_clause"]]
        if c["nickname_clause"]:
            names = Counter(s.get("name") for s in team if isinstance(s, dict) and s.get("name"))
            problems += [("nickname clause", x) for x, n in names.items() if n > 1]
        return problems


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("files", nargs="+")
    ap.add_argument("--ruleset", required=True, help="name under data/rulesets/ or a path")
    ap.add_argument("--ids", default=str(DATA / "ids.json"))
    ap.add_argument("--show", type=int, default=10, help="examples to print per kind")
    a = ap.parse_args()
    rs = Ruleset(a.ruleset, Path(a.ids))
    failed_any = False
    for f in a.files:
        # a dated team object {"date", "source", "id", "team"} is checked as its sets
        teams = [t.get("team") if isinstance(t, dict) else t for t in load(Path(f))]
        kinds, examples, bad = Counter(), {}, 0
        for i, team in enumerate(teams):
            problems = rs.check_team(team)
            bad += any(not k.startswith("warning") for k, _ in problems)
            for kind, msg in problems:
                kinds[kind] += 1
                examples.setdefault(kind, [])
                if len(examples[kind]) < a.show:
                    examples[kind].append(f"team {i}: {msg}")
        sets = sum(len(t) for t in teams if isinstance(t, list))
        print(f"{f}: {len(teams)} teams, {sets} sets, ruleset {rs.r['name']}: {len(teams) - bad} pass, {bad} fail")
        for kind, n in kinds.most_common():
            print(f"  {kind}: {n}")
            for e in examples[kind]:
                print(f"    {e}")
        failed_any = failed_any or bad > 0
    return 1 if failed_any else 0


if __name__ == "__main__":
    sys.exit(main())
