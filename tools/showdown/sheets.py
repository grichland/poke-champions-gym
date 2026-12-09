"""Champions Gym teams from the open team sheets of Showdown doubles replays.

Each side's `|showteam|` line becomes a team of six sets in sheet order through tools/pools/showdown_sheets.py
(`parse_packed`, `Names`, `to_cg`, `usage_spread`, `rule_spread`). Stat points per member: `usage_spread` with the
shipped pool's options (USAGE_OPTIONS) and the --usage files, else `rule_spread`; the same sheet always gets the
same points. Gender: the sheet's, else the one the `|poke|` line showed, else `to_cg`'s rule.

The team list holds the distinct teams (six sets in order: species, item, ability, moves, nature, gender, stat
points), sorted by the SHA-256 of each team's own text, so a team's number does not depend on file names or the
order of reading. Teams are checked with tools/data/check_team.py against --ruleset.

Run alone it writes the team list of every doubles replay with both sheets and prints counts only:
usage: python tools/showdown/sheets.py --raw DIR [DIR ...] --usage chaos.json [...] --ruleset NAME --out teams.json
Standard library only.
"""

import argparse
import json
import sys
from collections import Counter, defaultdict
from pathlib import Path
from types import SimpleNamespace

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from common import ROOT, sha256_bytes, to_id, require_private_dir, run_guarded  # noqa: E402

sys.path.insert(0, str(ROOT / "tools" / "pools"))
import showdown_sheets as ss  # noqa: E402
from check_team import Ruleset  # noqa: E402  (showdown_sheets puts tools/data on the path)

# the shipped pool's stat-point options (tools/pools/showdown_sheets.py defaults)
USAGE_OPTIONS = {"min_weight": 100.0, "min_share": 0.2, "lead": 1.25}
FILL_RULE = {"name": "showdown_sheets usage_spread else rule_spread", "version": 1}
DATA = ROOT / "data"
GENERATED = ROOT / "engine" / "src" / "sim" / "data" / "generated.rs"

R_NAME = "a name the vocabulary does not hold"
R_RULESET = "a team the ruleset refuses"
R_SHAPE = "a sheet without six members"


class Refused(Exception):
    """A sheet that cannot become a team; args[0] is the reason."""


def team_text(team) -> str:
    return ss.dumps_team(team)


def team_hash(team) -> str:
    return sha256_bytes(team_text(team).encode("utf-8"))


def same_sets_key(team) -> tuple:
    """The team's sets in any order, each set's moves as a set, gender aside: teams with the same key are the same
    six builds. Used only to join teams for the held-out split; the team list keeps moves in sheet order."""
    return tuple(sorted(json.dumps(dict({k: v for k, v in s.items() if k != "gender"},
                                        moves=sorted(s.get("moves") or [])),
                                   ensure_ascii=False, sort_keys=True) for s in team))


class Sheets:
    """Sheets to filled teams, with the vocabulary and the ruleset check."""

    def __init__(self, usage_paths, ruleset: str, data: Path = DATA, generated: Path = GENERATED):
        self.names = ss.Names(Path(data), Path(generated))
        self.rs = Ruleset(ruleset, Path(data) / "ids.json", Path(generated))
        self.spreads = ss.load_usage(list(usage_paths))
        self.opts = SimpleNamespace(**USAGE_OPTIONS)
        self.cache = {}

    def points(self, raw):
        """(evs, source) for one sheet member; source is "usage" or the rule's branch."""
        key = (to_id(raw["species"]), to_id(raw["item"]), to_id(raw["nature"]),
               tuple(to_id(m) for m in raw["moves"]))
        if key not in self.cache:
            ev, info = (ss.usage_spread(self.spreads, key[0], key[2], ss.stat_uses(self.names, raw), self.opts)
                        if self.spreads else (None, "no usage files"))
            if ev is not None:
                self.cache[key] = (ev, "usage")
            else:
                ev, branch = ss.rule_spread(self.names, raw)
                self.cache[key] = (ev, "rule:" + branch)
        ev, source = self.cache[key]
        return dict(ev), source

    def team(self, packed: str, poke: dict):
        """(team, sources) from a packed sheet and the side's `|poke|` genders (species id -> M/F/"").
        Raises Refused with the reason."""
        mons = ss.parse_packed(packed)
        try:
            team = ss.to_cg(self.names, {"poke": poke}, mons)
        except ValueError:
            raise Refused(R_NAME) from None
        if len(team) != 6:
            raise Refused(R_SHAPE)
        sources = []
        for set_, raw in zip(team, mons):
            set_["evs"], source = self.points(raw)
            sources.append(source)
        return team, sources

    def mons(self, packed: str):
        return ss.parse_packed(packed)

    def refusals(self, team) -> list:
        """The ruleset's problems with a team (warnings left out)."""
        return [p for p in self.rs.check_team(team) if not p[0].startswith("warning")]

    def vocabulary_ids(self) -> set:
        """Ids of every species (also each form's base species), move, item and ability name the tables hold."""
        base = {s.get("baseSpecies") for s in self.names.species.values()} - {None}
        return (set(self.names.species) | base | set(self.names.moves) | set(self.names.items)
                | set(self.names.abilities))


class TeamList:
    """Distinct teams, numbered by the order of their hashes."""

    def __init__(self):
        self.teams = {}  # hash -> (team, sources)

    def add(self, team, sources) -> str:
        h = team_hash(team)
        self.teams.setdefault(h, (team, sources))
        return h

    def order(self) -> list:
        return sorted(self.teams)

    def numbers(self) -> dict:
        return {h: i for i, h in enumerate(self.order())}

    def as_list(self) -> list:
        return [self.teams[h][0] for h in self.order()]

    def source_counts(self) -> dict:
        """Stat points of the listed teams' members: from usage, and from the rule by branch."""
        rule = Counter()
        usage = 0
        for team, sources in self.teams.values():
            for s in sources:
                if s == "usage":
                    usage += 1
                else:
                    rule[s.split(":", 1)[1]] += 1
        return {"usage": usage, "rule": dict(sorted(rule.items()))}


def pool_text(teams) -> str:
    """The shipped pool's layout: one team per line."""
    return "[\n" + ",\n".join(team_text(t) for t in teams) + "\n]\n"


def read_sides(log: str):
    """(sheets, poke) of a log: the first `|showteam|` per side, and per side species id -> gender shown."""
    sheets, poke = {}, defaultdict(dict)
    for line in log.split("\n"):
        f = line.split("|")
        if len(f) < 4 or f[0] != "":
            continue
        if f[1] == "poke":
            parts = [x.strip() for x in f[3].split(",")]
            g = next((x for x in parts[1:] if x in ("M", "F")), "")
            poke[f[2]][to_id(parts[0])] = g
        elif f[1] == "showteam" and f[2] not in sheets:
            sheets[f[2]] = "|".join(f[3:])
    return sheets, poke


def replay_files(dirs):
    """Every replay JSON under the folders (index files and private folders left out), each once."""
    seen = {}
    for d in dirs:
        for p in Path(d).resolve().rglob("*.json"):
            if p.name.endswith("_index.json") or "clean-private" in p.parts:
                continue
            seen[str(p)] = p
    return [seen[k] for k in sorted(seen)]


def main(argv=None) -> int:
    return run_guarded(_main, argv)


def _main(argv) -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--raw", nargs="+", required=True, help="folders of replay JSON files")
    ap.add_argument("--usage", nargs="*", default=[], help="Smogon chaos usage files, summed")
    ap.add_argument("--ruleset", required=True, help="name under data/rulesets/ or a path")
    ap.add_argument("--out", required=True, help="the team list, pool layout")
    a = ap.parse_args(argv)
    require_private_dir(Path(a.out).resolve().parent, "--out")
    sh = Sheets(a.usage, a.ruleset)
    tl = TeamList()
    counts = Counter()
    for p in replay_files(a.raw):
        try:
            data = p.read_bytes()
        except OSError:  # its message names the file: counted, never shown
            counts["an unreadable file"] += 1
            continue
        try:
            r = json.loads(data.decode("utf-8"))
        except ValueError:
            counts["not a replay file"] += 1
            continue
        log = r.get("log") if isinstance(r, dict) else None
        if not isinstance(log, str):
            counts["not a replay file"] += 1
            continue
        if "\n|gametype|doubles" not in "\n" + log:
            counts["not doubles"] += 1
            continue
        sheets, poke = read_sides(log)
        if not ("p1" in sheets and "p2" in sheets):
            counts["no team sheets"] += 1
            continue
        for side in ("p1", "p2"):
            counts["sides"] += 1
            try:
                team, sources = sh.team(sheets[side], poke.get(side, {}))
            except Refused as e:
                counts["side left out: " + e.args[0]] += 1
                continue
            if sh.refusals(team):
                counts["side left out: " + R_RULESET] += 1
                continue
            tl.add(team, sources)
    Path(a.out).write_text(pool_text(tl.as_list()), encoding="utf-8", newline="\n")
    print(json.dumps({"counts": dict(sorted(counts.items())), "teams": len(tl.teams),
                      "stat_points": tl.source_counts()}, sort_keys=True))
    return 0


if __name__ == "__main__":
    sys.exit(main())
