"""Open team sheets from Showdown doubles replays to CG teams, with stat points chosen for every member.

Reads replay JSON files (Showdown's replay API: "log", "uploadtime") from one or more folders and takes each
`|showteam|<side>|<packed team>` line. One team per distinct six-species lineup: when a lineup shows several
different sheets (species, item, ability, moves or nature differ; gender is ignored), the sheet seen on the
most sides wins, then the higher player rating (`|player|` line), then the later upload; the representative
side is the highest rated, then latest, side showing it. Names are matched to CG's display names
(species.json, the engine tables) by lowercase letters and digits; a team with a name that does not resolve is
left out, and so is a team the ruleset's checker (tools/data/check_team.py) rejects. Gender: the species'
only gender, else the sheet's, else the one the battle showed (`|poke|`).

Sheets never show stat points (Champions: at most 32 per stat, 66 in total). Each member gets them from:
  usage  Smogon chaos usage files (--usage, summed): the most common spread of the species with the sheet's
         nature, if it is legal (each stat <= 32, total <= 66), holds at least --min-share of that species'
         same-nature weight and at least --lead times the runner-up's, the same-nature weight is at least
         --min-weight, and it puts no points into Attack or Sp. Atk without a move that uses it.
  rule   otherwise, from the sheet. The attacking stat is the one the nature raises if a move uses it, else the
         one the damaging moves use (more moves, then higher base stat). Foul Play and fixed-damage moves use
         neither; Body Press counts as Defence. Branches, first match:
           trick_room     nature lowers Speed: Speed 0; HP 32 + attacking stat 32 (or a defence 32 without one)
           defensive      nature raises Def or SpD: HP 32 + that defence 32, Speed 0
           fast_attacker  attacker with a Speed-raising nature, a Choice Scarf, or (not Eviolite) a Focus Sash or
                          base Speed >= 100: attacking stat 32 + Speed 32
           bulky_attacker other attackers: HP 32 + attacking stat 32, Speed 0
           fast_support   no attacks, Speed-raising nature: HP 32 + Speed 32
           support        no attacks: HP 32 + a defence 32
         "A defence" is Def with Body Press, SpD with an Assault Vest, else the lower base defence. The last 2
         points go to HP when it is below 32, else to that defence, else to the other one. Every rule member
         spends all 66 points and puts none into Attack or Sp. Atk without a move that uses it.

Writes the accepted teams in the shipped pool's layout (one team per line) and a provenance file with the
replays each team came from, how many sides showed it, and each member's stat source. Keep the provenance file
out of git: it names replays. --append-to adds the accepted teams after a pool's existing teams (skipping
teams already in it) and changes nothing else in that file.

usage: python tools/pools/showdown_sheets.py RAW_DIR [RAW_DIR ...] --out teams.json --provenance prov.json
       [--usage chaos.json ...] [--ruleset regmd-doubles] [--append-to python/champions_gym/data/teams_doubles.json]
Standard library only.
"""

import argparse
import json
import re
import sys
from collections import Counter, defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools" / "data"))
from check_team import Ruleset  # noqa: E402

STATS = ("hp", "atk", "def", "spa", "spd", "spe")
# moves whose damage does not read the user's Attack or Sp. Atk
NO_OWN_STAT = {"foulplay", "seismictoss", "nightshade", "superfang", "ruination", "endeavor", "finalgambit",
               "counter", "mirrorcoat", "metalburst", "comeuppance", "naturesmadness", "psywave", "bide",
               "guardianofalola", "dragonrage", "sonicboom"}


def to_id(s) -> str:
    return re.sub(r"[^a-z0-9]+", "", str(s or "").lower())


def load_json(p):
    return json.loads(Path(p).read_text(encoding="utf-8"))


class Names:
    """Display names and the move/species facts the stat rule reads, from data/ and the engine tables."""

    def __init__(self, data_dir: Path, generated: Path):
        text = generated.read_text(encoding="utf-8")
        self.species = load_json(data_dir / "species.json")
        self.natures = load_json(data_dir / "natures.json")
        self.moves, self.items, self.abilities, self.gender = {}, {}, {}, {}
        for m in re.finditer(r'MoveData \{ id: "([a-z0-9]+)", name: "([^"]+)".*?category: Category::(\w+), '
                             r'base_power: (\d+).*?override_offensive_stat: ([^,]+),', text):
            self.moves[m.group(1)] = {"name": m.group(2), "cat": m.group(3), "bp": int(m.group(4)),
                                      "def": m.group(5) == "Some(Stat::Def)"}
        for m in re.finditer(r'ItemData \{ id: "([a-z0-9]+)", name: "([^"]+)"', text):
            self.items[m.group(1)] = m.group(2)
        for m in re.finditer(r'AbilityData \{ id: "([a-z0-9]+)", name: "([^"]+)"', text):
            self.abilities[m.group(1)] = m.group(2)
        for m in re.finditer(r'SpeciesData \{ id: "([a-z0-9]+)",.*?gender: "([MFN]?)"', text):
            self.gender[m.group(1)] = m.group(2)


def parse_packed(packed: str):
    """Showdown's packed team to a list of dicts with the sheet's raw fields."""
    out = []
    for mon in packed.split("]"):
        f = mon.split("|")
        if len(f) < 11:
            continue
        species = f[1] or f[0]
        out.append({"species": species, "item": f[2], "ability": f[3],
                    "moves": [m for m in f[4].split(",") if m], "nature": f[5], "gender": f[7],
                    "level": f[10]})
    return out


def read_replays(dirs):
    """One record per side that showed a sheet."""
    sides = []
    for d in dirs:
        for p in sorted(Path(d).glob("*.json")):
            if p.name.endswith("_index.json"):
                continue
            r = load_json(p)
            log = r.get("log") or ""
            rating, poke, sheets = {}, defaultdict(dict), {}
            for line in log.split("\n"):
                f = line.split("|")
                if len(f) < 3:
                    continue
                if f[1] == "player" and len(f) >= 4:
                    rating[f[2]] = int(f[5]) if len(f) > 5 and f[5].isdigit() else None
                elif f[1] == "poke" and len(f) >= 4:
                    parts = [x.strip() for x in f[3].split(",")]
                    g = next((x for x in parts[1:] if x in ("M", "F")), "")
                    poke[f[2]][to_id(parts[0])] = g
                elif f[1] == "showteam" and len(f) >= 4 and f[2] not in sheets:
                    sheets[f[2]] = parse_packed("|".join(f[3:]))
            for side, mons in sheets.items():
                sides.append({"replay": r.get("id") or p.stem, "format": r.get("formatid") or p.parent.name,
                              "upload": r.get("uploadtime") or 0, "rating": rating.get(side), "side": side,
                              "mons": mons, "poke": poke.get(side, {})})
    return sides


def sheet_key(mons):
    # gender left out: a set without one gets a random gender each battle, and the sheet shows that
    return tuple(sorted((to_id(m["species"]), to_id(m["item"]), to_id(m["ability"]),
                        tuple(sorted(to_id(x) for x in m["moves"])), to_id(m["nature"]))
                       for m in mons))


def load_usage(paths):
    """species id -> {spread string: summed weight} over the chaos files."""
    spreads = defaultdict(Counter)
    for p in paths:
        for name, row in load_json(p)["data"].items():
            for k, w in (row.get("Spreads") or {}).items():
                spreads[to_id(name)][k] += w
    return spreads


def stat_uses(names, set_) -> Counter:
    """Damaging moves per stat they attack with: atk, spa, or def (Body Press)."""
    count = Counter()
    for m in set_["moves"]:
        md = names.moves.get(to_id(m))
        if not md or md["cat"] == "Status" or to_id(m) in NO_OWN_STAT:
            continue
        count["def" if md["def"] else ("atk" if md["cat"] == "Physical" else "spa")] += 1
    return count


def usage_spread(spreads, sid, nature, uses, a):
    """(evs, info) from usage, or (None, why not)."""
    same = [(k, w) for k, w in spreads.get(sid, {}).items() if to_id(k.split(":")[0]) == nature]
    if not same:
        return None, "no same-nature spread"
    same.sort(key=lambda t: (-t[1], t[0]))
    total = sum(w for _, w in same)
    top, w = same[0]
    second = same[1][1] if len(same) > 1 else 0.0
    vals = [int(x) for x in top.split(":")[1].split("/")]
    # no weight at all: no share, so no clear share
    share = w / total if total > 0 else 0.0
    info = {"spread": top, "share": round(share, 3), "same_nature_weight": round(total, 1)}
    if any(v > 32 for v in vals) or sum(vals) > 66:
        return None, "top spread not legal " + top
    if total <= 0 or total < a.min_weight or share < a.min_share or (second and w < a.lead * second):
        return None, "no clear share (%s %.2f)" % (top, share)
    if any(v and not uses[s] for s, v in zip(STATS, vals) if s in ("atk", "spa")):
        return None, "top spread invests an attacking stat no move uses " + top
    return dict(zip(STATS, vals)), info


def rule_spread(names, set_):
    """(evs, branch) from the sheet alone."""
    sp = names.species[to_id(set_["species"])]
    base = sp["baseStats"]
    nat = names.natures.get(to_id(set_["nature"]), {})
    plus, minus = nat.get("plus") or "", nat.get("minus") or ""
    item = to_id(set_["item"])
    count = stat_uses(names, set_)
    if plus in ("atk", "spa") and count[plus]:
        att = plus
    elif count["atk"] or count["spa"]:
        att = max(("atk", "spa"), key=lambda s: (count[s], base[s], s == "atk"))
    else:
        att = None
    if count["def"]:
        guard = "def"
    elif item == "assaultvest":
        guard = "spd"
    else:
        guard = "def" if base["def"] <= base["spd"] else "spd"
    ev = dict.fromkeys(STATS, 0)

    if minus == "spe":
        branch = "trick_room"
        ev["hp"] = 32
        ev[att or (plus if plus in ("def", "spd") else guard)] = 32
    elif plus in ("def", "spd"):
        branch = "defensive"
        ev["hp"], ev[plus] = 32, 32
    elif att:
        fast = plus == "spe" or item == "choicescarf" or (
            item != "eviolite" and (item == "focussash" or base["spe"] >= 100))
        if fast:
            branch = "fast_attacker"
            ev[att], ev["spe"] = 32, 32
        else:
            branch = "bulky_attacker"
            ev["hp"], ev[att] = 32, 32
    elif plus == "spe":
        branch = "fast_support"
        ev["hp"], ev["spe"] = 32, 32
    else:
        branch = "support"
        ev["hp"], ev[guard] = 32, 32
    other = "spd" if guard == "def" else "def"
    for s in ("hp", guard, other):
        if ev[s] < 32:
            ev[s] += 66 - sum(ev.values())
            break
    return ev, branch


def to_cg(names, side, mons):
    """CG sets, or raises ValueError naming what does not resolve."""
    bad, out = [], []
    for m in mons:
        sid = to_id(m["species"])
        sp = names.species.get(sid)
        item = names.items.get(to_id(m["item"])) if m["item"] else ""
        ab = names.abilities.get(to_id(m["ability"]))
        nat = names.natures.get(to_id(m["nature"]))
        moves = [names.moves.get(to_id(x), {}).get("name") for x in m["moves"]]
        for kind, val, raw in (("species", sp, m["species"]), ("item", item, m["item"]),
                               ("ability", ab, m["ability"]), ("nature", nat, m["nature"])):
            if val is None:
                bad.append("%s %s" % (kind, raw))
        bad += ["move %s" % x for x, n in zip(m["moves"], moves) if n is None]
        if bad:
            continue
        fixed = names.gender.get(sid, "")
        gender = fixed or (m["gender"] if m["gender"] in ("M", "F") else "") or side["poke"].get(sid, "")
        if not gender:
            base = to_id(sp.get("baseSpecies"))
            gender = next((g for k, g in side["poke"].items() if k.startswith(base) and g), "")
        out.append({"species": sp["name"], "item": item, "ability": ab, "moves": moves, "nature": nat["name"],
                    "evs": None, "level": 50, "gender": gender or "M"})
    if bad:
        raise ValueError("; ".join(bad))
    return out


def dumps_team(team) -> str:
    return json.dumps(team, ensure_ascii=False, separators=(",", ":"))


def append_to_pool(path: Path, teams):
    """Adds teams after the existing ones, one per line, leaving every existing byte as it is."""
    text = path.read_text(encoding="utf-8")
    old = json.loads(text)
    # an existing team may be a dated object holding its sets under "team"
    have = {dumps_team(t["team"] if isinstance(t, dict) else t) for t in old}
    new = [t for t in teams if dumps_team(t) not in have]
    if not new:
        return 0, len(teams)
    tail = "\n]\n"
    if not text.endswith(tail):
        raise SystemExit("%s does not end with a closing bracket on its own line" % path)
    text = text[: -len(tail)] + ",\n" + ",\n".join(dumps_team(t) for t in new) + tail
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        f.write(text)
    after = json.loads(text)
    assert after[: len(old)] == old and len(after) == len(old) + len(new)
    return len(new), len(teams) - len(new)


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("raw", nargs="+", help="folders of replay JSON files")
    ap.add_argument("--out", required=True, help="accepted teams, pool layout")
    ap.add_argument("--provenance", required=True, help="local file: replays, sides, stat sources (keep out of git)")
    ap.add_argument("--usage", nargs="*", default=[], help="Smogon chaos JSON files, summed")
    ap.add_argument("--min-share", type=float, default=0.2)
    ap.add_argument("--lead", type=float, default=1.25)
    ap.add_argument("--min-weight", type=float, default=100.0)
    ap.add_argument("--ruleset", default="regmd-doubles")
    ap.add_argument("--data", default=str(ROOT / "data"))
    ap.add_argument("--generated", default=str(ROOT / "engine" / "src" / "sim" / "data" / "generated.rs"))
    ap.add_argument("--append-to", help="pool file to add the accepted teams to")
    a = ap.parse_args()

    names = Names(Path(a.data), Path(a.generated))
    rs = Ruleset(a.ruleset, Path(a.data) / "ids.json")
    spreads = load_usage(a.usage)
    sides = read_replays(a.raw)

    lineups = defaultdict(lambda: defaultdict(list))
    for s in sides:
        lineup = tuple(sorted(to_id(m["species"]) for m in s["mons"]))
        lineups[lineup][sheet_key(s["mons"])].append(s)
    by_format = defaultdict(set)
    for lineup, sheets in lineups.items():
        for group in sheets.values():
            for s in group:
                by_format[s["format"]].add(lineup)

    teams, prov, left_out = [], [], []
    for lineup, sheets in lineups.items():
        def rank(item):
            group = item[1]
            return (len(group), max((s["rating"] or -1) for s in group), max(s["upload"] for s in group))
        key, group = max(sheets.items(), key=rank)
        rep = max(group, key=lambda s: ((s["rating"] or -1), s["upload"], s["replay"]))
        entry = {"lineup": list(lineup), "sides": len(group), "sides_lineup": sum(len(g) for g in sheets.values()),
                 "distinct_sheets": len(sheets), "replays": sorted({s["replay"] for s in group}),
                 "representative": {"replay": rep["replay"], "side": rep["side"], "rating": rep["rating"]},
                 "sheet": rep["mons"]}
        try:
            team = to_cg(names, rep, rep["mons"])
        except ValueError as e:
            left_out.append({**entry, "reason": "name does not resolve: %s" % e})
            continue
        if len(team) != 6:
            left_out.append({**entry, "reason": "sheet has %d members" % len(team)})
            continue
        sources = []
        for set_, raw in zip(team, rep["mons"]):
            sid = to_id(raw["species"])
            ev, info = usage_spread(spreads, sid, to_id(raw["nature"]), stat_uses(names, raw), a) if spreads else (None, "no usage files")
            if ev is not None:
                sources.append({"species": set_["species"], "source": "usage", **info})
            else:
                ev, branch = rule_spread(names, raw)
                sources.append({"species": set_["species"], "source": "rule", "branch": branch, "usage_miss": info})
            set_["evs"] = ev
        problems = [p for p in rs.check_team(team) if not p[0].startswith("warning")]
        if problems:
            left_out.append({**entry, "reason": "ruleset %s: %s" % (rs.r["name"], "; ".join(
                "%s %s" % p for p in problems))})
            continue
        teams.append(team)
        prov.append({**entry, "members": sources})

    order = sorted(range(len(teams)), key=lambda i: (-prov[i]["sides"], -(prov[i]["representative"]["rating"] or -1),
                                                    prov[i]["lineup"]))
    teams = [teams[i] for i in order]
    prov = [prov[i] for i in order]
    for i, p in enumerate(prov):
        p["out_index"] = i

    Path(a.out).write_text("[\n" + ",\n".join(dumps_team(t) for t in teams) + "\n]\n", encoding="utf-8",
                           newline="\n")
    stats = {"sides_with_sheet": len(sides), "lineups": len(lineups),
             "lineups_by_format": {k: len(v) for k, v in sorted(by_format.items())},
             "lineups_with_several_sheets": sum(1 for s in lineups.values() if len(s) > 1),
             "accepted": len(teams), "left_out": len(left_out)}
    if a.append_to:
        added, skipped = append_to_pool(Path(a.append_to), teams)
        stats.update(appended=added, already_in_pool=skipped, append_to=Path(a.append_to).name)
    Path(a.provenance).write_text(json.dumps({"stats": stats, "teams": prov, "left_out": left_out}, indent=1,
                                             ensure_ascii=False) + "\n", encoding="utf-8")
    print(json.dumps(stats))
    for x in left_out:
        print("left out %s: %s" % (",".join(x["lineup"]), x["reason"]))
    return 0


if __name__ == "__main__":
    sys.exit(main())
