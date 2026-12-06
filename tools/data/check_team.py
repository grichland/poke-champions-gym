"""Checks CG team files against a ruleset (data/rulesets/<name>.json, ids from data/ids.json, species abilities
and natures from data/). A team file is a list of teams, each a list of Showdown sets (species, item, ability,
moves, nature, evs, ...). Standard library only.

Set coherence (warnings, the team is not rejected): a nature, stat points or item that contradict the set's
moves, read against the move tables of engine/src/sim/data/generated.rs. The rules, and the cases deliberately
not flagged, are those of env/src/coherence.rs (`set_warnings` here follows it rule by rule).

A member may carry build alternatives (pcsa request O): {"species", "builds": [{...set..., "share": f}],
"confirmed": {"moves", "item", "ability"}}. Each build is checked as a set (its problems read "SPECIES build K:
..."), its species against the member's ("build species"), the confirmed parts against every build
("confirmed", an error), and Item Clause over the combinations of builds with a share above 0 (one within
the clause is enough; none is an "item clause" problem), as env/src/ruleset.rs does.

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
GENERATED = ROOT / "engine" / "src" / "sim" / "data" / "generated.rs"
STATS = ("hp", "atk", "def", "spa", "spd", "spe")

# set coherence: env/src/coherence.rs
K_RAISES_UNUSED = "warning: nature raises an attacking stat no move uses"
K_RAISES_NO_POINTS = "warning: nature raises an attacking stat with no points"
K_LOWERS_ONLY = "warning: nature lowers the only attacking stat"
K_POINTS_UNUSED = "warning: points in an attacking stat no move uses"
K_NO_INVESTMENT = "warning: attacks with no investment"
K_CHOICE_STATUS = "warning: Choice item with status moves"
K_VEST_STATUS = "warning: Assault Vest with status moves"
COHERENCE_KINDS = (K_CHOICE_STATUS, K_VEST_STATUS, K_RAISES_UNUSED, K_RAISES_NO_POINTS, K_LOWERS_ONLY,
                   K_POINTS_UNUSED, K_NO_INVESTMENT)
INVESTED, BULKY, NO_BULK, REAL_ATTACK_BP = 16, 60, 32, 60
NO_OWN_STAT = {"foulplay", "seismictoss", "nightshade", "superfang", "ruination", "endeavor", "finalgambit",
               "counter", "mirrorcoat", "metalburst", "comeuppance", "naturesmadness", "psywave", "bide",
               "guardianofalola", "dragonrage", "sonicboom"}
EITHER_STAT = {"photongeyser", "shellsidearm", "lightthatburnsthesky"}
SETUP_EXTRA = {"bellydrum": ("atk",), "filletaway": ("atk", "spa"), "curse": ("atk", "def"), "stockpile": ("def",)}
CHOICE_ITEMS = {"choiceband", "choicespecs", "choicescarf"}
CHOICE_OK = {"trick", "switcheroo", "healingwish", "lunardance", "memento", "partingshot", "transform"}
BOOST_INDEX = {"atk": 0, "def": 1, "spa": 2}  # in a move's boosts (atk, def, spa, spd, spe, accuracy, evasion)


def to_id(s) -> str:
    return re.sub(r"[^a-z0-9]+", "", str(s or "").lower())


def load(path: Path):
    return json.loads(path.read_text(encoding="utf-8"))


def read_moves(generated: Path) -> dict:
    """Per move id, what the coherence rules read from the engine tables: category, base power, the stat it
    uses ("atk", "spa", "def", "either" or None) and the stats a setup use of it raises."""
    def boosts(x):
        return [int(v) for v in x[len("Some(["):-2].split(",")] if x != "None" else None

    out = {}
    for line in generated.read_text(encoding="utf-8").splitlines():
        m = re.match(r'\s*MoveData \{ id: "([a-z0-9]+)"', line)
        if not m:
            continue
        mid = m.group(1)

        def g(p):
            return re.search(p, line).group(1)
        cat = g(r"category: Category::(\w+)")
        own = cat != "Status" and mid not in NO_OWN_STAT and g(r"damage: FixedDamage::(\w+)") == "None" \
            and g(r"ohko: Ohko::(\w+)") == "No" and g(r"offensive_pokemon_target: (\w+)") == "false"
        if not own:
            use = None
        elif mid in EITHER_STAT:
            use = "either"
        elif g(r"override_offensive_stat: (None|Some\(Stat::\w+\))") == "Some(Stat::Def)":
            use = "def"
        else:
            use = "atk" if cat == "Physical" else "spa"
        self_boost = boosts(g(r"self_boost: (None|Some\(\[[^\]]*\]\)), boosts: "))
        move_boosts = boosts(g(r"self_boost: (?:None|Some\(\[[^\]]*\]\)), boosts: (None|Some\(\[[^\]]*\]\))"))
        self_target = g(r"no_pp_boosts: \w+, target: Target::(\w+)") == "Self_"
        setup = set(SETUP_EXTRA.get(mid, ()))
        for b in ((move_boosts if cat == "Status" and self_target else None), self_boost):
            if b:
                setup |= {k for k, i in BOOST_INDEX.items() if b[i] > 0}
        out[mid] = {"cat": cat, "bp": int(g(r"base_power: (\d+)")), "use": use, "setup": setup}
    return out


def set_warnings(moves_data: dict, natures: dict, s: dict, max_moves: int) -> list:
    """The coherence warnings of one set, as (kind, message): env/src/coherence.rs `set_warnings`."""
    sp = to_id(s.get("species"))
    item = to_id(s.get("item"))
    moves = [to_id(m) for m in (s.get("moves") or []) if to_id(m)]
    known = [m for m in moves if m in moves_data]
    out = []
    status = [m for m in known if moves_data[m]["cat"] == "Status"]
    bad = [m for m in status if m not in CHOICE_OK]
    if item in CHOICE_ITEMS and bad:
        out.append((K_CHOICE_STATUS, f"{sp} {item}: {','.join(bad)}"))
    if item == "assaultvest" and status:
        out.append((K_VEST_STATUS, f"{sp} {item}: {','.join(status)}"))
    if "transform" in known or to_id(s.get("ability")) == "imposter":
        return out
    complete = len(moves) >= max_moves and len(known) == len(moves)
    used = [moves_data[m]["use"] for m in known if moves_data[m]["use"]]
    either = "either" in used

    def uses_stat(x):
        return either or x in used

    def setup(x):
        return any(x in moves_data[m]["setup"] for m in known)

    raw = s.get("evs")
    has_evs = isinstance(raw, dict)
    ev = {k: (raw.get(k) if has_evs and isinstance(raw.get(k), (int, float)) and not isinstance(raw.get(k), bool)
              and raw.get(k) >= 0 and raw.get(k) == int(raw.get(k)) else 0) for k in STATS}
    bulk = ev["hp"] + ev["def"] + ev["spd"]
    nat = natures.get(to_id(s.get("nature")))

    def num(v):
        return f"{v:g}"
    if nat and nat["plus"] in ("atk", "spa"):
        x = nat["plus"]
        other = "spa" if x == "atk" else "atk"
        trick_room = nat["minus"] == "spe" and ev["spe"] == 0
        if complete and not uses_stat(x):
            cat = "physical" if x == "atk" else "special"
            out.append((K_RAISES_UNUSED, f"{sp} {nat['name']}: no {cat} move ({','.join(known)})"))
        elif has_evs and ev[x] == 0 and (ev[other] >= INVESTED or bulk >= BULKY) and not trick_room and not setup(x):
            out.append((K_RAISES_NO_POINTS, f"{sp} {nat['name']}: {x}=0, {other}={num(ev[other])}, "
                                            f"hp+def+spd={num(bulk)}"))
    if nat and complete:
        only = [x for x in ("atk", "spa", "def") if x in used]
        real = any(moves_data[m]["use"] in ("atk", "spa", "def")
                   and (moves_data[m]["bp"] == 0 or moves_data[m]["bp"] >= REAL_ATTACK_BP) for m in known)
        if not either and len(only) == 1 and nat["minus"] == only[0] and real:
            out.append((K_LOWERS_ONLY, f"{sp} {nat['name']}: lowers {only[0]} ({','.join(known)})"))
    if has_evs and complete:
        for x in ("atk", "spa"):
            if ev[x] >= INVESTED and not uses_stat(x):
                out.append((K_POINTS_UNUSED, f"{sp} {x}={num(ev[x])}: no move uses it ({','.join(known)})"))
    if has_evs and complete and used:
        stats = [x for x in ("atk", "spa", "def") if x in used] or ["atk", "spa"]

        def idle(x):
            return ev[x] < INVESTED and not (nat and nat["plus"] == x) and not setup(x)
        if all(idle(x) for x in stats) and bulk < NO_BULK:
            pts = " ".join(f"{x}={num(ev[x])}" for x in stats)
            out.append((K_NO_INVESTMENT, f"{sp} {nat['name'] if nat else 'no nature'}: {pts}, hp+def+spd={num(bulk)}"))
    return out


class Ruleset:
    def __init__(self, name: str, ids_path: Path, generated: Path = GENERATED):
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
        self.moves_data = read_moves(Path(generated))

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
        problems += set_warnings(self.moves_data, self.natures, s, self.r["team"]["max_moves"])
        return sp

    def check_member(self, m, problems: list):
        """A member with build alternatives: each build as a set, its species and the confirmed parts."""
        sp = to_id(m.get("species"))
        if self.ids["species"].get(sp) is None:
            problems.append(("species unknown", sp))
            return None
        builds = m.get("builds")
        if not isinstance(builds, list) or not builds:
            problems.append(("builds", f"{sp} builds is not a non-empty list of sets"))
            return sp
        if len(builds) > MAX_BUILDS:
            problems.append(("builds", f"{sp} {len(builds)} builds (at most {MAX_BUILDS})"))
        conf = m.get("confirmed")
        for k, b in enumerate(builds):
            s = dict(b, species=sp) if isinstance(b, dict) and "species" not in b else b
            mine = []
            bs = self.check_set(s, mine)
            problems += [(kind, f"{sp} build {k}: {msg}") for kind, msg in mine]
            if bs is not None and bs != sp:
                problems.append(("build species", f"{sp} build {k}: {bs}"))
            try:
                miss = confirmed_missing(conf, s) if isinstance(s, dict) else ""
            except ValueError as e:
                problems.append(("confirmed", f"{sp}: {e}"))
                continue
            if miss:
                problems.append(("confirmed", f"{sp} build {k} lacks the confirmed {miss}"))
        return sp

    def check_team(self, team) -> list:
        """Every problem of one team: a list of sets, or a dated team object holding one under "team" (as
        env/src/ruleset.rs reads it)."""
        problems = []
        if isinstance(team, dict) and isinstance(team.get("team"), list):
            team = team["team"]
        if not isinstance(team, list):
            return [("team", "not a list")]
        t = self.r["team"]
        if not t["min"] <= len(team) <= t["max"]:
            problems.append(("team size", str(len(team))))
        species = [self.check_member(s, problems) if is_alternatives(s) else self.check_set(s, problems) for s in team]
        c = self.r["clauses"]
        if c["species_clause"]:
            bases = Counter(self.species_data[x]["baseSpecies"] for x in species if x in self.species_data)
            problems += [("species clause", b) for b, n in bases.items() if n > 1]
        if c["item_clause"] and any(is_alternatives(s) for s in team):
            held = [[to_id(b.get("item")) for b in s["builds"] if isinstance(b, dict) and not (isinstance(b.get("share"), (int, float)) and b["share"] <= 0)]
                    if is_alternatives(s) and isinstance(s.get("builds"), list) else [to_id(s.get("item")) if isinstance(s, dict) else ""]
                    for s in team]
            if not within_clause(held, c["item_clause"]):
                problems.append(("item clause", "no combination of the builds keeps Item Clause"))
        elif c["item_clause"]:
            held = Counter(to_id(s.get("item")) for s in team if isinstance(s, dict) and to_id(s.get("item")))
            problems += [("item clause", i) for i, n in held.items() if n > c["item_clause"]]
        if c["nickname_clause"]:
            names = Counter(s.get("name") for s in team if isinstance(s, dict) and s.get("name"))
            problems += [("nickname clause", x) for x, n in names.items() if n > 1]
        return problems


def is_alternatives(s) -> bool:
    """A member written with build alternatives (pcsa request O)."""
    return isinstance(s, dict) and "builds" in s


#: builds a member may list at most (env/src/teams.rs MAX_BUILDS: a build's index is reported as an int8)
MAX_BUILDS = 127


def confirmed_missing(conf, build) -> str:
    """The parts of a member's "confirmed" a build lacks ("move x, item y"); "" when it holds them all (or
    there is no "confirmed"). A malformed "confirmed" raises ValueError with env/src/teams.rs's reasons."""
    if conf is None:
        return ""
    if not isinstance(conf, dict):
        raise ValueError("confirmed is not an object")
    moves = conf.get("moves")
    if moves is not None and not isinstance(moves, list):
        raise ValueError("confirmed moves is not a list")
    has = {to_id(m) for m in (build.get("moves") or []) if isinstance(m, str)}
    miss = []
    for m in moves or []:
        if not isinstance(m, str):
            raise ValueError("confirmed moves: a move is not a string")
        if to_id(m) and to_id(m) not in has:
            miss.append(f"move {to_id(m)}")
    for k in ("item", "ability"):
        v = conf.get(k)
        if v is None:
            continue
        if not isinstance(v, str):
            raise ValueError(f"confirmed {k} is not a string")
        if to_id(v) != to_id(build.get(k)):
            miss.append(f"{k} {to_id(v)}")
    return ", ".join(miss)


def within_clause(held: list, n: int, m: int = 0, picked: tuple = ()) -> bool:
    """Whether one item per member (from each member's list) can be picked with no item more than n times
    (no item never counts)."""
    if m == len(held):
        return True
    for it in dict.fromkeys(held[m]):
        if it and picked.count(it) >= n:
            continue
        if within_clause(held, n, m + 1, picked + (it,)):
            return True
    return False


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("files", nargs="+")
    ap.add_argument("--ruleset", required=True, help="name under data/rulesets/ or a path")
    ap.add_argument("--ids", default=str(DATA / "ids.json"))
    ap.add_argument("--generated", default=str(GENERATED), help="engine move tables, for the coherence warnings")
    ap.add_argument("--show", type=int, default=10, help="examples to print per kind")
    a = ap.parse_args()
    rs = Ruleset(a.ruleset, Path(a.ids), Path(a.generated))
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
