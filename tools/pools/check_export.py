"""Checks teams files before they join CG's pool (for example the live-play client's daily exports,
exports/cg-pool/YYYY-MM-DD.json in its repository): reads each file, changes nothing, and prints (or writes)
what a merge would take.

A file is a list of teams, each a list of six sets or a dated object {"date", "source", "id", "team"}
(docs/guide.md, "Dated teams and builds"). Per file:
  - accepted / rejected: cg.check_teams(PATH, ruleset, dates=True), the reason of each rejected team (the set
    format, a bad date, or the ruleset's errors from cg.team_problems);
  - warnings by kind: cg.team_problems, kinds starting with "warning" (they do not reject a team): the set
    coherence warnings (env/src/coherence.rs: nature, stat points or item against the moves) and the Mega
    ability warning, with the team, set and message of each;
  - duplicates of the shipped pool (cg.TEAMS, or --pool): a team with the same six sets in any order, and per
    set the sets already in the pool; a team repeated within the files checked;
  - the dates read: dated / undated teams, first and last date, and the sources;
  - the weighted format (docs/guide.md, "Weighted teams, build alternatives and brings"): teams with a
    "weight", with build
    alternatives and with recorded "brings". A member with alternatives has every build checked (legality,
    completeness, coherence warnings: "SPECIES build K: ..."), its "confirmed" parts checked against every
    build (a mismatch rejects the team), and Item Clause over its combinations; it is compared for duplicates
    by its builds (in any order), and counts as in the pool when one of its builds is.
A set is compared by species, item, ability, nature, stat points (missing stats 0) and moves in any order, ids
as Showdown writes them; nickname, gender, level, IVs and the team object's fields are not compared.

usage: python tools/pools/check_export.py PATH... [--pool FILE] [--ruleset regmd-singles] [--json OUT.json]
                                          [--show 5]
Run from the repository root with the extension built (PYTHONPATH=python) or the wheel installed.
Exit status 1 when a team is rejected, 2 when a file cannot be read."""

import argparse
import importlib.util
import json
import sys
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
STATS = ("hp", "atk", "def", "spa", "spd", "spe")

try:
    import champions_gym as cg
except ImportError:  # the repository's package, extension built by tools/build/python-ext.sh
    sys.path.insert(0, str(ROOT / "python"))
    import champions_gym as cg


def _check_team_module():
    spec = importlib.util.spec_from_file_location("check_team", ROOT / "tools" / "data" / "check_team.py")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


CT = _check_team_module()
to_id = CT.to_id
#: the set coherence warning kinds (env/src/coherence.rs; tools/data/check_team.py has the same)
COHERENCE_KINDS = CT.COHERENCE_KINDS


def read_teams(path) -> list:
    """[(sets or None, meta)] per entry of a teams file; meta holds date, source and id of a dated object."""
    raw = json.loads(Path(path).read_text(encoding="utf-8"))
    if not isinstance(raw, list):
        raise ValueError(f"{path}: not a list of teams")
    out = []
    for t in raw:
        if isinstance(t, dict):
            out.append((t.get("team") if isinstance(t.get("team"), list) else None,
                        {k: t.get(k) for k in ("date", "source", "id")}))
        else:
            out.append((t if isinstance(t, list) else None, {}))
    return out


def set_key(s) -> tuple:
    """A set as compared for duplicates (a member with build alternatives: its builds' keys, sorted)."""
    if CT.is_alternatives(s):
        sp = s.get("species")
        builds = [dict(b, species=b.get("species", sp)) for b in (s.get("builds") or []) if isinstance(b, dict)]
        return ("builds", to_id(sp), tuple(sorted(set_key(b) for b in builds)))
    if not isinstance(s, dict):
        return ("?", json.dumps(s, sort_keys=True))
    evs = s.get("evs") if isinstance(s.get("evs"), dict) else {}
    return (to_id(s.get("species")), to_id(s.get("item")), to_id(s.get("ability")), to_id(s.get("nature")),
            tuple(evs.get(k, 0) for k in STATS), tuple(sorted(to_id(m) for m in (s.get("moves") or []) if to_id(m))))


def team_key(sets) -> tuple:
    return tuple(sorted(set_key(s) for s in sets))


def set_index(sets, msg: str):
    """The set a problem message is about: its first word is the species id (None when no set matches)."""
    sp = msg.split(" ", 1)[0].rstrip(":")
    return next((j for j, s in enumerate(sets) if isinstance(s, dict) and to_id(s.get("species")) == sp), None)


def check_file(path, ruleset: str, pool_teams: dict, pool_sets: set, seen: dict) -> dict:
    """The summary of one file (see the module doc). `pool_teams`: team key -> shipped index; `pool_sets`: set
    keys of the shipped pool; `seen`: team key -> (file, index) of the teams checked so far (updated)."""
    path = str(path)
    entries = read_teams(path)
    n, errs, dates, more = cg.check_teams(path, ruleset=ruleset, dates=True, details=True)
    problems = cg.team_problems(path, ruleset)
    rejected = {i: why for i, why in errs}
    warnings, by_kind = [], Counter()
    dup_teams, repeats, sets_in_pool, sets_total = [], [], 0, 0
    for i, ((sets, meta), probs) in enumerate(zip(entries, problems)):
        for kind, msg in probs:
            if kind.startswith("warning"):
                by_kind[kind] += 1
                warnings.append({"team": i, "set": set_index(sets or [], msg), "kind": kind, "what": msg,
                                 "id": meta.get("id")})
        if not sets:
            continue
        key = team_key(sets)
        if key in pool_teams:
            dup_teams.append({"team": i, "id": meta.get("id"), "pool_team": pool_teams[key]})
        if key in seen:
            repeats.append({"team": i, "id": meta.get("id"), "first": seen[key]})
        else:
            seen[key] = [path, i]
        sets_total += len(sets)
        sets_in_pool += sum(any(k in pool_sets for k in member_keys(s)) for s in sets)
    sources = Counter(str(m.get("source")) for _, m in entries if m.get("source") is not None)
    return {
        "file": path,
        "teams": len(entries),
        "accepted": n,
        "rejected": [{"team": i, "id": entries[i][1].get("id"), "reason": why} for i, why in sorted(rejected.items())],
        "warnings_by_kind": dict(by_kind.most_common()),
        "teams_warned": len({w["team"] for w in warnings}),
        "warnings": warnings,
        "duplicates_of_pool": dup_teams,
        "repeated_in_files": repeats,
        "sets": sets_total,
        "sets_in_pool": sets_in_pool,
        "new_accepted": sum(1 for i, (sets, _) in enumerate(entries) if sets and i not in rejected
                            and team_key(sets) not in pool_teams
                            and not any(r["team"] == i for r in repeats)),
        "dates": dates,
        "sources": dict(sources),
        "weighted": more["weighted"],
        "alternatives": more["alternatives"],
        "brings": more["brings"],
    }


def report(r: dict, show: int) -> str:
    d = r["dates"]
    lines = [f"{r['file']}: {r['teams']} teams: {r['accepted']} accepted, {len(r['rejected'])} rejected; "
             f"{r['new_accepted']} accepted and new (not in the pool, not repeated)",
             f"  dates: {d['dated']} dated, {d['undated']} undated, {d['first']} .. {d['last']}; sources "
             + (", ".join(f"{k} {v}" for k, v in r["sources"].items()) or "none"),
             f"  weights: {'given' if r['weighted'] else 'none'}; teams with build alternatives: {r['alternatives']}; "
             f"with recorded brings: {r['brings']}"]
    for x in r["rejected"][:show]:
        lines.append(f"  rejected team {x['team']} ({x['id']}): {x['reason']}")
    if len(r["rejected"]) > show:
        lines.append(f"  ... {len(r['rejected']) - show} more rejected")
    lines.append(f"  warnings: {sum(r['warnings_by_kind'].values())} in {r['teams_warned']} teams")
    for kind, k in r["warnings_by_kind"].items():
        lines.append(f"    {kind}: {k}")
        for w in [w for w in r["warnings"] if w["kind"] == kind][:show]:
            lines.append(f"      team {w['team']} set {w['set']}: {w['what']}")
    lines.append(f"  duplicates of the pool: {len(r['duplicates_of_pool'])} teams; "
                 f"sets already in the pool: {r['sets_in_pool']} of {r['sets']}")
    for x in r["duplicates_of_pool"][:show]:
        lines.append(f"    team {x['team']} ({x['id']}) = pool team {x['pool_team']}")
    if r["repeated_in_files"]:
        lines.append(f"  repeated within the files checked: {len(r['repeated_in_files'])} teams")
        for x in r["repeated_in_files"][:show]:
            lines.append(f"    team {x['team']} ({x['id']}) = {x['first'][0]} team {x['first'][1]}")
    return "\n".join(lines)


def member_keys(s) -> list:
    """The set keys a member may be played as: its builds' (alternatives), else its own."""
    if CT.is_alternatives(s):
        return list(set_key(s)[2])
    return [set_key(s)]


def pool_index(pool_path) -> tuple:
    teams, sets = {}, set()
    for i, (t, _) in enumerate(read_teams(pool_path)):
        if t:
            teams.setdefault(team_key(t), i)
            sets.update(set_key(s) for s in t)
    return teams, sets


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("paths", nargs="+")
    ap.add_argument("--pool", default=cg.TEAMS, help="the pool to find duplicates in (default: the shipped pool)")
    ap.add_argument("--ruleset", default="regmd-singles")
    ap.add_argument("--json", help="write the summaries (one per file, every warning listed) to this file")
    ap.add_argument("--show", type=int, default=5, help="examples printed per kind")
    a = ap.parse_args(argv)
    pool_teams, pool_sets = pool_index(a.pool)
    seen, out, bad = {}, [], 0
    for p in a.paths:
        try:
            r = check_file(p, a.ruleset, pool_teams, pool_sets, seen)
        except (OSError, ValueError) as e:
            print(f"{p}: cannot read: {e}")
            return 2
        out.append(r)
        bad += len(r["rejected"])
        print(report(r, a.show))
    if len(out) > 1:
        firsts = [r["dates"]["first"] for r in out if r["dates"]["first"]]
        lasts = [r["dates"]["last"] for r in out if r["dates"]["last"]]
        print(f"all: {sum(r['teams'] for r in out)} teams, {sum(r['accepted'] for r in out)} accepted, {bad} "
              f"rejected, {sum(r['new_accepted'] for r in out)} accepted and new; dates "
              f"{min(firsts) if firsts else None} .. {max(lasts) if lasts else None}")
    if a.json:
        Path(a.json).write_text(json.dumps({"pool": str(a.pool), "ruleset": a.ruleset, "files": out}, indent=1,
                                           ensure_ascii=False) + "\n", encoding="utf-8")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
