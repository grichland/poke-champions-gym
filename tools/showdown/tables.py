"""Doubles build table and bring counts from a clean set, and their held-out measurement.

usage: python tools/showdown/tables.py build --set SET_DIR --out DIR [--split train|all]
       python tools/showdown/tables.py measure --set SET_DIR --out DIR [--also-pool TEAMS_FILE]

`build` writes doubles_builds.json (per species its distinct builds with the number of teams that carry each, in
the builds-file form the engine reads), doubles_brings.json (per species and per pair: the sides whose six held
it and the sides that brought or led it) and tables.meta.json. `train` uses the games not held out, `all` every
game. `measure` builds both tables from the train games in memory and scores them on the held-out games:
measure.json and measure.md.

Reads only the set (games.jsonl.gz, teams.json, manifest.json); writes only under --out, which must lie outside
every git work tree or be ignored there. The outputs hold species, item, ability, move and nature names and
counts, nothing else. Standard library only.
"""

import argparse
import gzip
import json
import math
import sys
from collections import Counter, defaultdict
from fractions import Fraction
from itertools import combinations
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from common import require_private_dir, run_guarded, sha256_file  # noqa: E402

TOOL_VERSION = 1
BUILDS_FILE, BRINGS_FILE, META_FILE = "doubles_builds.json", "doubles_brings.json", "tables.meta.json"
STATS = ("hp", "atk", "def", "spa", "spd", "spe")
INTRO_KINDS = ("switch", "drag", "replace")
MIN_PAIR_ROSTER = 5
PAIR_CLIP = (Fraction(1, 4), Fraction(4))
BUILD_RANKS = (1, 3, 10)
FOUR_RANKS = (1, 3, 5, 8)
LEAD_RANKS = (1, 2, 3)
SHOWN = (0, 1, 2)
SIDE_KEYS = ("read", "fully_seen", "three_seen", "two_or_fewer_seen", "more_than_four", "leads_not_clear")


class TableError(Exception):
    """A stop whose message holds no line of a game."""


# ---- reading the set


def read_set(folder):
    """(games, teams, manifest sha256, manifest counts) of a clean set."""
    folder = Path(folder)
    with gzip.open(folder / "games.jsonl.gz", "rt", encoding="utf-8") as f:
        games = [json.loads(x) for x in f if x.strip()]
    teams = json.loads((folder / "teams.json").read_text(encoding="utf-8"))
    manifest = folder / "manifest.json"
    counts = json.loads(manifest.read_text(encoding="utf-8")).get("counts", {})
    return games, teams, sha256_file(manifest), counts


def read_sides(game, index, teams):
    """The two sides of a game (side 1, side 2). A side: team, roster (six species), seen (distinct members of its
    switch, drag and replace lines, first seen first), kinds (the kind of line that first showed each) and
    leads (the roster indices of its two switch-ins before the first turn, or None when not two)."""
    rosters = [[s["species"] for s in teams[t]] for t in game["teams"]]
    seen = [{}, {}]
    leads = [[], []]
    turn = False
    for line in game["lines"]:
        f = line.split("|")
        kind = f[1] if len(f) > 1 else ""
        if kind == "turn":
            turn = True
            continue
        if kind not in INTRO_KINDS:
            continue
        ident = f[2] if len(f) > 2 else ""
        side = {"p1": 0, "p2": 1}.get(ident[:2])
        name = ident.split(": ", 1)[1] if ": " in ident else None
        if side is None or ident[2:3] not in ("a", "b", "c", "d") or name not in rosters[side]:
            raise TableError("game %d: a %s line whose ident names no roster member of its side" % (index, kind))
        seen[side].setdefault(name, kind)
        if kind == "switch" and not turn:
            leads[side].append(name)
    out = []
    for i in (0, 1):
        ld = leads[i]
        clear = len(ld) == 2 and ld[0] != ld[1]
        out.append({"team": game["teams"][i], "roster": rosters[i], "seen": list(seen[i]),
                    "kinds": list(seen[i].values()),
                    "leads": tuple(sorted(rosters[i].index(x) for x in ld)) if clear else None})
    return out


def sides_of(games, teams, indices):
    """Sides of the games at the given indices, in index order."""
    return [s for i in indices for s in read_sides(games[i], i, teams)]


def split_games(games, split: str) -> list:
    if split == "all":
        return list(range(len(games)))
    if split == "train":
        return [i for i, g in enumerate(games) if not g["held_out"]]
    return [i for i, g in enumerate(games) if g["held_out"]]


# ---- table 1: builds


def build_key(s) -> tuple:
    """What makes a build of a species: item, ability, nature, the moves as a set, stat points."""
    evs = s.get("evs") or {}
    return (s.get("item", ""), s.get("ability", ""), s.get("nature", ""), tuple(sorted(s.get("moves") or [])),
            tuple(evs.get(k, 0) for k in STATS))


def entry_text(entry) -> str:
    return json.dumps(entry, ensure_ascii=False, separators=(",", ":"))


def builds_table(teams, team_ids) -> dict:
    """species -> builds, each a set as in teams.json (moves sorted, gender of the first team in team order) with
    `count`, the number of distinct teams carrying it; most common first, ties by the entry's text."""
    found = defaultdict(dict)
    for t in sorted(set(team_ids)):
        for s in teams[t]:
            e = found[s["species"]].setdefault(build_key(s), {"set": s, "teams": set()})
            e["teams"].add(t)
    out = {}
    for sp in sorted(found):
        rows = []
        for e in found[sp].values():
            row = dict(e["set"])
            row["moves"] = sorted(row.get("moves") or [])
            row["count"] = len(e["teams"])
            rows.append(row)
        rows.sort(key=lambda r: (-r["count"], entry_text(r)))
        out[sp] = rows
    return out


def builds_text(table) -> str:
    """One build per line."""
    parts = [json.dumps(sp, ensure_ascii=False) + ": [\n" + ",\n".join("  " + entry_text(r) for r in rows) + "\n]"
             for sp, rows in table.items()]
    return "{\n" + ",\n".join(parts) + "\n}\n"


# ---- table 2: bring counts


def pair_key(a: str, b: str) -> str:
    return "|".join(sorted((a, b)))


def brings_table(sides) -> dict:
    """Counts per species and pair over the sides (see the spec of the file in tools/showdown/README.md)."""
    per = {}
    pairs = defaultdict(lambda: {"roster": 0, "brought_both": 0})
    counts = Counter({k: 0 for k in SIDE_KEYS})
    extra_kinds = Counter()
    for s in sides:
        roster, seen = s["roster"], set(s["seen"])
        n = len(seen)
        counts["read"] += 1
        counts["fully_seen" if n == 4 else "three_seen" if n == 3 else "two_or_fewer_seen" if n < 3
               else "more_than_four"] += 1
        if n > 4:
            extra_kinds.update(s["kinds"][4:])
        if s["leads"] is None:
            counts["leads_not_clear"] += 1
        for x in roster:
            per.setdefault(x, {"roster": 0, "brought": 0, "led_roster": 0, "led": 0})
        if n == 4:
            for x in roster:
                per[x]["roster"] += 1
                per[x]["brought"] += x in seen
            for a, b in combinations(roster, 2):
                e = pairs[pair_key(a, b)]
                e["roster"] += 1
                e["brought_both"] += a in seen and b in seen
        if s["leads"] is not None:
            led = {roster[i] for i in s["leads"]}
            for x in roster:
                per[x]["led_roster"] += 1
                per[x]["led"] += x in led
    sides_counts = {k: counts[k] for k in SIDE_KEYS}
    sides_counts["more_than_four_by_kind"] = dict(sorted(extra_kinds.items()))
    return {"format": 1,
            "per_species": {k: per[k] for k in sorted(per)},
            "per_pair": {k: dict(pairs[k]) for k in sorted(pairs) if pairs[k]["roster"] >= MIN_PAIR_ROSTER},
            "sides": sides_counts}


def brings_text(b) -> str:
    """One species or pair per line."""
    def block(d):
        return "{\n" + ",\n".join("  %s: %s" % (json.dumps(k, ensure_ascii=False), json.dumps(v))
                                  for k, v in d.items()) + "\n }"
    return '{\n "format": %d,\n "per_species": %s,\n "per_pair": %s,\n "sides": %s\n}\n' % (
        b["format"], block(b["per_species"]), block(b["per_pair"]), json.dumps(b["sides"], sort_keys=False))


# ---- weights (exact fractions, so ties are exact)


def species_rate(brings, species) -> Fraction:
    """(brought + 1) / (roster + 2); 0.5 for a species the table lacks."""
    e = brings["per_species"].get(species)
    return Fraction(e["brought"] + 1, e["roster"] + 2) if e else Fraction(1, 2)


def _normalised(rows):
    total = sum(w for _, w in rows)
    return [(k, w / total) for k, w in rows]


def product_rule(brings, roster) -> list:
    """(four, weight) for each four of the roster (indices, combinations order): the rates of the four times one
    minus the rates of those left out, normalised."""
    r = [species_rate(brings, x) for x in roster]
    rows = []
    for four in combinations(range(len(roster)), 4):
        w = Fraction(1)
        for i, x in enumerate(r):
            w *= x if i in four else 1 - x
        rows.append((four, w))
    return _normalised(rows)


def pair_rule(brings, roster) -> list:
    """The product rule times, for each pair inside the four that the table holds,
    ((brought_both + 1) / (roster + 2)) / (rate A x rate B) clipped to PAIR_CLIP; normalised."""
    lo, hi = PAIR_CLIP
    rows = []
    for four, w in product_rule(brings, roster):
        for i, j in combinations(four, 2):
            e = brings["per_pair"].get(pair_key(roster[i], roster[j]))
            if e:
                f = Fraction(e["brought_both"] + 1, e["roster"] + 2) / (
                    species_rate(brings, roster[i]) * species_rate(brings, roster[j]))
                w *= min(max(f, lo), hi)
        rows.append((four, w))
    return _normalised(rows)


def lead_rule(brings, four) -> list:
    """(pair, weight) for each pair of the four species (indices into four): the product of each one's share of
    leading when brought, min(1, (led + 1) / (led_roster x rate + 2)), normalised."""
    def share(x):
        e = brings["per_species"].get(x) or {"led": 0, "led_roster": 0}
        return min(Fraction(1), Fraction(e["led"] + 1) / (e["led_roster"] * species_rate(brings, x) + 2))
    s = [share(x) for x in four]
    return _normalised([((i, j), s[i] * s[j]) for i, j in combinations(range(len(four)), 2)])


def rank_of(rows, key) -> int:
    """Rank of key by weight; ties share the worse rank."""
    w = dict(rows)[key]
    return sum(1 for _, x in rows if x >= w)


# ---- measurement


def share(k: int, n: int) -> dict:
    p = k / n if n else None
    return {"count": k, "units": n, "share": None if p is None else round(p, 6),
            "margin": None if p is None else round(2 * math.sqrt(p * (1 - p) / n), 6)}


def mean_of(xs) -> dict:
    n = len(xs)
    if not n:
        return {"units": 0, "mean": None, "margin": None}
    m = sum(xs) / n
    sd = math.sqrt(sum((x - m) ** 2 for x in xs) / (n - 1)) if n > 1 else 0.0
    return {"units": n, "mean": round(m, 6), "margin": round(2 * sd / math.sqrt(n), 6) if n > 1 else None}


def shown_moves(s, team: int, r: int) -> set:
    """The first r of the set's sorted moves, the order rotated by the team index."""
    m = sorted(s.get("moves") or [])
    k = team % len(m) if m else 0
    return set((m[k:] + m[:k])[:r])


def count_rank(cands, hits) -> int:
    """Rank by count of the best of the matching candidates; ties share the worse rank."""
    c = max(cands[i]["count"] for i in hits)
    return sum(1 for x in cands if x["count"] >= c)


def same4(a, b) -> bool:
    return build_key(a)[:4] == build_key(b)[:4]


def exact_hits(cands, s) -> list:
    """Indices of the candidates with the set's item, ability, nature and moves; only the one with its stat points
    too when there is one, so the rank is that build's."""
    hits = [i for i, c in enumerate(cands) if same4(c, s)]
    strict = [i for i in hits if build_key(cands[i]) == build_key(s)]
    return strict or hits


def measure_builds(builds, teams, test_teams) -> dict:
    groups = {"all_members": defaultdict(int), "species_in_table": defaultdict(int)}
    cands_left = {g: {r: 0 for r in SHOWN} for g in groups}
    for t in sorted(test_teams):
        for s in teams[t]:
            cands = builds.get(s["species"], [])
            names = ["all_members"] + (["species_in_table"] if cands else [])
            got = Counter({"units": 1, "species_absent": not cands})
            hits = exact_hits(cands, s)
            if hits:
                got["exact"] = 1
                rank = count_rank(cands, hits)
                for k in BUILD_RANKS:
                    got["exact_within_%d" % k] = rank <= k
                # no candidate with the stat points too
                got["stat_points_differ"] = build_key(cands[hits[0]])[4] != build_key(s)[4]
            got["item_and_ability"] = any((c["item"], c["ability"]) == (s["item"], s["ability"]) for c in cands)
            got["four_moves"] = any(sorted(c["moves"]) == sorted(s["moves"]) for c in cands)
            for r in SHOWN:
                shown = shown_moves(s, t, r)
                left = [c for c in cands if shown <= set(c["moves"])]
                h = exact_hits(left, s)
                got["shown_%d_exact" % r] = bool(h)
                for k in BUILD_RANKS:
                    got["shown_%d_within_%d" % (r, k)] = bool(h) and count_rank(left, h) <= k
                for g in names:
                    cands_left[g][r] += len(left)
            for g in names:
                for k, v in got.items():
                    groups[g][k] += int(v)
    out = {}
    for g, c in groups.items():
        n = c["units"]
        e = {"units": n}
        if g == "all_members":
            e["species_absent"] = c["species_absent"]
        e["exact"] = share(c["exact"], n)
        for k in BUILD_RANKS:
            e["exact_within_%d" % k] = share(c["exact_within_%d" % k], n)
        e["stat_points_differ"] = c["stat_points_differ"]
        e["item_and_ability"] = share(c["item_and_ability"], n)
        e["four_moves"] = share(c["four_moves"], n)
        e["moves_shown"] = {}
        for r in SHOWN:
            x = {"exact": share(c["shown_%d_exact" % r], n)}
            for k in BUILD_RANKS:
                x["within_%d" % k] = share(c["shown_%d_within_%d" % (r, k)], n)
            x["mean_candidates"] = round(cands_left[g][r] / n, 6) if n else None
            e["moves_shown"][str(r)] = x
        out[g] = e
    return out


def rank_summary(ranks, weights, ks) -> dict:
    n = len(ranks)
    e = {"units": n}
    for k in ks:
        e["within_%d" % k] = share(sum(1 for r in ranks if r <= k), n)
    e["mean_rank"] = mean_of(ranks)
    e["mean_weight"] = mean_of(weights)
    e["mean_log_weight"] = mean_of([math.log(w) for w in weights])
    return e


def uniform(m: int, ks) -> dict:
    """What a uniform choice among m gives (expected share within k: k / m)."""
    e = {"choices": m}
    for k in ks:
        e["within_%d" % k] = round(min(k, m) / m, 6)
    e["mean_rank"] = round((m + 1) / 2, 6)
    e["mean_weight"] = round(1 / m, 6)
    e["mean_log_weight"] = round(math.log(1 / m), 6)
    return e


def measure_sides(brings, sides) -> dict:
    ranks = {"product_rule": [], "pair_rule": []}
    weights = {"product_rule": [], "pair_rule": []}
    lead_ranks, lead_weights = [], []
    for s in sides:
        if len(s["seen"]) != 4:
            continue
        roster = s["roster"]
        four = tuple(sorted(roster.index(x) for x in s["seen"]))
        for name, rule in (("product_rule", product_rule), ("pair_rule", pair_rule)):
            rows = rule(brings, roster)
            ranks[name].append(rank_of(rows, four))
            weights[name].append(float(dict(rows)[four]))
        if s["leads"] is not None:
            rows = lead_rule(brings, [roster[i] for i in four])
            pair = tuple(four.index(i) for i in s["leads"])
            lead_ranks.append(rank_of(rows, pair))
            lead_weights.append(float(dict(rows)[pair]))
    fours = {"units": len(ranks["product_rule"])}
    for name in ranks:
        fours[name] = rank_summary(ranks[name], weights[name], FOUR_RANKS)
    fours["uniform"] = uniform(15, FOUR_RANKS)
    leads = {"units": len(lead_ranks), "lead_rule": rank_summary(lead_ranks, lead_weights, LEAD_RANKS),
             "uniform": uniform(6, LEAD_RANKS)}
    return {"fours": fours, "leads": leads}


def team_key(team, points=True) -> tuple:
    """A team's six builds in any order (gender aside)."""
    return tuple(sorted((s.get("species", ""),) + (build_key(s) if points else build_key(s)[:4]) for s in team))


def sheet_key(team) -> tuple:
    """A team's six sets in any order, moves as a set, gender aside, as the cleaner joins teams for the split."""
    return tuple(sorted(json.dumps(dict({k: v for k, v in s.items() if k != "gender"},
                                        moves=sorted(s.get("moves") or [])),
                                   ensure_ascii=False, sort_keys=True) for s in team))


def pool_overlap(pool_path, teams, test_teams) -> dict:
    data = json.loads(Path(pool_path).read_text(encoding="utf-8"))
    pool = [t["team"] if isinstance(t, dict) else t for t in data]
    exact = {team_key(t) for t in pool}
    loose = {team_key(t, False) for t in pool}
    return {"pool_file": Path(pool_path).name, "pool_sha256": sha256_file(pool_path), "pool_teams": len(pool),
            "test_teams": len(test_teams),
            "test_teams_in_pool": sum(team_key(teams[t]) in exact for t in test_teams),
            "test_teams_in_pool_stat_points_aside": sum(team_key(teams[t], False) in loose for t in test_teams)}


def measure(games, teams, manifest_sha="", manifest_counts=None, also_pool=None) -> dict:
    train, test = split_games(games, "train"), split_games(games, "held_out")
    train_teams = {t for i in train for t in games[i]["teams"]}
    test_teams = {t for i in test for t in games[i]["teams"]}
    # the cleaner's rule: the same six builds (moves as a set, gender aside) are one side of the split
    both = {sheet_key(teams[t]) for t in train_teams} & {sheet_key(teams[t]) for t in test_teams}
    if both:
        raise TableError("%d team(s) on both sides of the split (the same six builds in any order)" % len(both))
    # the build table's key (level aside); 0 when the cleaner's rule holds on real sets
    train_builds = {team_key(teams[t]) for t in train_teams}
    shared = sum(team_key(teams[t]) in train_builds for t in test_teams)
    builds = builds_table(teams, train_teams)
    brings = brings_table(sides_of(games, teams, train))
    test_sides = sides_of(games, teams, test)
    test_counts = brings_table(test_sides)["sides"]
    mc = manifest_counts or {}
    out = {
        "tool": "tools/showdown/tables.py", "tool_version": TOOL_VERSION,
        "set": {"manifest_sha256": manifest_sha, "games": len(games), "held_out_games": len(test),
                "train_games": len(train), "teams": len(teams), "train_teams": len(train_teams),
                "test_teams": len(test_teams), "test_teams_with_train_builds": shared,
                "matches_manifest": (mc.get("kept"), mc.get("held_out_games"), mc.get("teams"))
                == (len(games), len(test), len(teams))},
        "tables": {"species": len(builds), "builds": sum(len(v) for v in builds.values()),
                   "pairs_kept": len(brings["per_pair"]), "train_sides": brings["sides"]},
        "builds": measure_builds(builds, teams, test_teams),
    }
    out.update(measure_sides(brings, test_sides))
    out["test_sides"] = test_counts
    out["not_scored"] = {"sides_not_fully_seen": test_counts["read"] - test_counts["fully_seen"],
                         "fully_seen_with_leads_not_clear": out["fours"]["units"] - out["leads"]["units"]}
    if also_pool:
        out["also_pool"] = pool_overlap(also_pool, teams, test_teams)
    return out


# ---- the report in words


def pct(e) -> str:
    if not e["units"]:
        return "no units"
    return "%d of %d, %.1f%% +- %.1f" % (e["count"], e["units"], 100 * e["share"], 100 * e["margin"])


def mean_text(e, digits=3) -> str:
    if not e["units"]:
        return "no units"
    m = ("%." + str(digits) + "f") % e["mean"]
    return m + (" +- " + ("%." + str(digits) + "f") % e["margin"] if e["margin"] is not None else "") + \
        " (%d units)" % e["units"]


def report_md(m) -> str:
    s, b = m["set"], m["builds"]
    a, t = b["all_members"], b["species_in_table"]
    L = ["# Doubles tables: held-out measurement", "",
         "Tables built from the %d games not held out (%d teams); scored on the %d held-out games (%d teams). "
         "The set holds %d games and %d teams; these counts %s the set's manifest. Margins are two standard "
         "errors." % (s["train_games"], s["train_teams"], s["held_out_games"], s["test_teams"], s["games"],
                      s["teams"], "agree with" if s["matches_manifest"] else "DO NOT agree with"), "",
         "No team is on both sides of the split (the same six builds in any order, moves as a set, gender aside); "
         "%d held-out team(s) carry the same six builds as a train team (the build table's key, level aside)."
         % s["test_teams_with_train_builds"], "",
         "Table sizes: %d species, %d builds, %d pairs with a roster count of %d or more." % (
             m["tables"]["species"], m["tables"]["builds"], m["tables"]["pairs_kept"], MIN_PAIR_ROSTER), "",
         "## 1. True build among the candidates", "",
         "Unit: one member of one held-out team. %d members; %d of them are of a species the table lacks." % (
             a["units"], a["species_absent"]), "",
         "| Level | All members | Species in the table |", "|---|---|---|"]
    rows = [("exact build is a candidate", "exact")] + \
           [("exact build within rank %d" % k, "exact_within_%d" % k) for k in BUILD_RANKS] + \
           [("same item and ability among the candidates", "item_and_ability"),
            ("same four moves among the candidates", "four_moves")]
    for label, k in rows:
        L.append("| %s | %s | %s |" % (label, pct(a[k]), pct(t[k])))
    L += ["", "Exact builds whose stat points differ from every matching candidate: %d." % a["stat_points_differ"],
          "", "With moves shown (the first r of the sorted moves, rotated by the team index; candidates must hold "
          "them):", "",
          "| Moves shown | Group | Exact among | Rank 1 | Within 3 | Within 10 | Mean candidates left |",
          "|---|---|---|---|---|---|---|"]
    for r in SHOWN:
        for gname, g in (("all", a), ("in table", t)):
            x = g["moves_shown"][str(r)]
            L.append("| %d | %s | %s | %s | %s | %s | %s |" % (
                r, gname, pct(x["exact"]), pct(x["within_1"]), pct(x["within_3"]), pct(x["within_10"]),
                "-" if x["mean_candidates"] is None else "%.2f" % x["mean_candidates"]))
    f = m["fours"]
    L += ["", "## 2. True four among the 15", "",
          "Unit: a fully seen side of a held-out game (%d). Ties share the worse rank. Uniform: the expected value "
          "of a uniform choice." % f["units"], "",
          "| Measure | Product rule | Pair rule | Uniform |", "|---|---|---|---|"]
    for k in FOUR_RANKS:
        key = "within_%d" % k
        L.append("| %s | %s | %s | %.1f%% |" % ("rank 1" if k == 1 else "within %d" % k, pct(f["product_rule"][key]),
                                                pct(f["pair_rule"][key]), 100 * f["uniform"][key]))
    for label, key in (("mean rank", "mean_rank"), ("mean weight of the true four", "mean_weight"),
                       ("mean log weight", "mean_log_weight")):
        L.append("| %s | %s | %s | %.3f |" % (label, mean_text(f["product_rule"][key]),
                                              mean_text(f["pair_rule"][key]), f["uniform"][key]))
    ld = m["leads"]
    L += ["", "## 3. True leads among the six pairs of the true four", "",
          "Unit: a fully seen side with two clear leads (%d)." % ld["units"], "",
          "| Measure | Lead rule | Uniform |", "|---|---|---|"]
    for k in LEAD_RANKS:
        key = "within_%d" % k
        L.append("| %s | %s | %.1f%% |" % ("rank 1" if k == 1 else "within %d" % k, pct(ld["lead_rule"][key]),
                                          100 * ld["uniform"][key]))
    for label, key in (("mean rank", "mean_rank"), ("mean weight of the true pair", "mean_weight"),
                       ("mean log weight", "mean_log_weight")):
        L.append("| %s | %s | %.3f |" % (label, mean_text(ld["lead_rule"][key]), ld["uniform"][key]))
    ts = m["test_sides"]
    L += ["", "## 4. Sides not scored", "",
          "Held-out sides read %d: fully seen %d, three seen %d, two or fewer %d, more than four %d; leads not "
          "clear %d. Not scored: %d sides not fully seen; %d fully seen sides left out of the lead measure for "
          "leads not clear." % (ts["read"], ts["fully_seen"], ts["three_seen"], ts["two_or_fewer_seen"],
                               ts["more_than_four"], ts["leads_not_clear"], m["not_scored"]["sides_not_fully_seen"],
                               m["not_scored"]["fully_seen_with_leads_not_clear"])]
    tr = m["tables"]["train_sides"]
    L += ["", "Train sides read %d: fully seen %d, three seen %d, two or fewer %d, more than four %d; leads not "
          "clear %d." % (tr["read"], tr["fully_seen"], tr["three_seen"], tr["two_or_fewer_seen"], tr["more_than_four"],
                         tr["leads_not_clear"])]
    if "also_pool" in m:
        p = m["also_pool"]
        L += ["", "## 5. Overlap with another pool", "",
              "%s (%d teams): %d of the %d held-out teams are in it with the same six builds in any order; %d with "
              "stat points set aside." % (p["pool_file"], p["pool_teams"], p["test_teams_in_pool"], p["test_teams"],
                                          p["test_teams_in_pool_stat_points_aside"])]
    return "\n".join(L) + "\n"


# ---- command line


def write(out: Path, name: str, text: str):
    (out / name).write_text(text, encoding="utf-8", newline="\n")


def main(argv=None) -> int:
    return run_guarded(_main, argv)


def _main(argv) -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    b = sub.add_parser("build", help="write the two tables")
    b.add_argument("--set", required=True, help="the clean set folder")
    b.add_argument("--out", required=True, help="folder for the tables (outside git, or ignored)")
    b.add_argument("--split", choices=("train", "all"), default="train")
    m = sub.add_parser("measure", help="build from train in memory and score on the held-out games")
    m.add_argument("--set", required=True, help="the clean set folder")
    m.add_argument("--out", required=True, help="folder for the report (outside git, or ignored)")
    m.add_argument("--also-pool", help="a teams file: how many held-out teams it holds")
    a = ap.parse_args(argv)
    out = Path(a.out).resolve()
    require_private_dir(out, "--out")
    games, teams, sha, mcounts = read_set(a.set)
    try:
        if a.cmd == "build":
            idx = split_games(games, a.split)
            team_ids = {t for i in idx for t in games[i]["teams"]}
            builds = builds_table(teams, team_ids)
            brings = brings_table(sides_of(games, teams, idx))
            meta = {"tool": "tools/showdown/tables.py", "tool_version": TOOL_VERSION, "set_manifest_sha256": sha,
                    "split": a.split,
                    "counts": {"games": len(idx), "teams": len(team_ids), "species": len(builds),
                               "builds": sum(len(v) for v in builds.values()), "pairs_kept": len(brings["per_pair"]),
                               "sides": brings["sides"]}}
            out.mkdir(parents=True, exist_ok=True)
            write(out, BUILDS_FILE, builds_text(builds))
            write(out, BRINGS_FILE, brings_text(brings))
            write(out, META_FILE, json.dumps(meta, indent=1) + "\n")
            print(json.dumps(meta["counts"], sort_keys=True))
        else:
            rep = measure(games, teams, sha, mcounts, a.also_pool)
            out.mkdir(parents=True, exist_ok=True)
            write(out, "measure.json", json.dumps(rep, indent=1, ensure_ascii=False) + "\n")
            write(out, "measure.md", report_md(rep))
            print(json.dumps({"set": rep["set"], "fours_units": rep["fours"]["units"],
                              "leads_units": rep["leads"]["units"]}, sort_keys=True))
    except TableError as e:
        raise SystemExit("stopped: %s" % e) from None
    return 0


if __name__ == "__main__":
    sys.exit(main())
