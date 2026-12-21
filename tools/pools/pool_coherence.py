"""Audits a team pool's set coherence (env/src/coherence.rs, the warnings of cg.team_problems): counts per
warning kind, teams and sets affected, the most common (species, kind) pairs with an example set each, and the
sets of the species named. Reads only; repairs nothing (tools/pools/repair_spreads.py repairs natures and stat
points).

usage: python tools/pools/pool_coherence.py [POOL] --md OUT.md --json OUT.json [--ruleset regmd-singles]
                                            [--top 30] [--species Bellibolt] [--notes NOTES.md] [--name NAME]
POOL defaults to the shipped pool (cg.TEAMS). The JSON lists every set warned: team index, set index,
species and kinds (with the messages)."""

import argparse
import json
import sys
from collections import Counter, defaultdict
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from check_export import COHERENCE_KINDS, cg, read_teams, set_index, to_id  # noqa: E402


def show_set(s) -> str:
    ev = s.get("evs") or {}
    pts = "/".join(str(ev.get(k, 0)) for k in ("hp", "atk", "def", "spa", "spd", "spe"))
    return f"{s.get('species')} @ {s.get('item') or '-'}, {s.get('ability')}, {s.get('nature')} {pts}: " \
           + ", ".join(s.get("moves") or [])


def audit(pool: str, ruleset: str) -> dict:
    entries = read_teams(pool)
    problems = cg.team_problems(pool, ruleset)
    rows = defaultdict(lambda: {"kinds": [], "what": []})
    other = Counter()
    for i, ((sets, _), probs) in enumerate(zip(entries, problems)):
        for kind, msg in probs:
            if kind not in COHERENCE_KINDS:
                other[kind] += 1
                continue
            j = set_index(sets or [], msg)
            r = rows[(i, j)]
            r["kinds"].append(kind)
            r["what"].append(msg)
    out = []
    for (i, j), r in sorted(rows.items(), key=lambda x: (x[0][0], -1 if x[0][1] is None else x[0][1])):
        s = entries[i][0][j] if j is not None else {}
        out.append({"team": i, "set": j, "species": s.get("species"), "kinds": r["kinds"], "what": r["what"]})
    return {"pool": pool, "ruleset": ruleset, "teams": len(entries),
            "sets": sum(len(t) for t, _ in entries if t), "entries": entries, "rows": out, "other": other}


def write_md(a: dict, top: int, species: list, notes: str) -> str:
    rows, entries = a["rows"], a["entries"]
    kinds = Counter(k for r in rows for k in r["kinds"])
    teams = {r["team"] for r in rows}
    pairs = Counter((to_id(r["species"]), k) for r in rows for k in r["kinds"])
    example = {}
    for r in rows:
        for k, w in zip(r["kinds"], r["what"]):
            example.setdefault((to_id(r["species"]), k), (r, w))
    L = [f"# Set coherence of {a['pool_name']}", "",
         f"{a['teams']} teams, {a['sets']} sets, ruleset {a['ruleset']}; the check is env/src/coherence.rs "
         "(warnings of `cg.team_problems`: a warned team is still accepted). Produced by "
         "`tools/pools/pool_coherence.py`; nothing was repaired. Machine-readable list: "
         f"`{a['json_name']}` (team index, set index, species, kinds, messages).", ""]
    L += ["## Counts", "",
          f"{sum(kinds.values())} warnings on {len(rows)} sets in {len(teams)} teams "
          f"({100 * len(teams) / a['teams']:.1f}% of the teams, {100 * len(rows) / a['sets']:.1f}% of the sets).", "",
          "| kind | warnings | teams |", "|---|---:|---:|"]
    for k in COHERENCE_KINDS:
        L.append(f"| {k} | {kinds[k]} | {len({r['team'] for r in rows if k in r['kinds']})} |")
    if a["other"]:
        L += ["", "Other warnings and errors of the team check, not counted above: "
              + "; ".join(f"{k} {n}" for k, n in a["other"].most_common()) + "."]
    if notes:
        L += ["", notes]
    shown = "all " + str(len(pairs)) if len(pairs) <= top else f"the {top} most common of {len(pairs)}"
    L += ["", f"## (species, kind) pairs: {shown}", "",
          "| # | species | kind | sets | example (team, set: the set; the warning) |", "|---:|---|---|---:|---|"]
    for n, ((sp, k), c) in enumerate(pairs.most_common(top), 1):
        r, w = example[(sp, k)]
        s = entries[r["team"]][0][r["set"]]
        L.append(f"| {n} | {sp} | {k.removeprefix('warning: ')} | {c} | team {r['team']}, set {r['set']}: "
                 f"{show_set(s)}; *{w}* |")
    for sp in species:
        L += ["", f"## {sp}: every set in the pool", "", "| team | set | warned |", "|---:|---|---|"]
        warned = {(r["team"], r["set"]): r for r in rows}
        for i, (t, _) in enumerate(entries):
            for j, s in enumerate(t or []):
                if to_id(s.get("species")) == to_id(sp):
                    r = warned.get((i, j))
                    L.append(f"| {i} | {show_set(s)} | {'; '.join(r['kinds']).replace('warning: ', '') if r else '-'} |")
    return "\n".join(L) + "\n"


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("pool", nargs="?", default=cg.TEAMS)
    ap.add_argument("--ruleset", default="regmd-singles")
    ap.add_argument("--md", required=True)
    ap.add_argument("--json", required=True)
    ap.add_argument("--top", type=int, default=30)
    ap.add_argument("--species", action="append", default=[], help="list every set of this species (repeatable)")
    ap.add_argument("--notes", help="a markdown file put after the counts (the reading of the audit)")
    ap.add_argument("--name", help="the pool's name in the heading (default: its path)")
    a = ap.parse_args(argv)
    r = audit(str(a.pool), a.ruleset)
    r["pool_name"] = a.name or str(a.pool)
    r["json_name"] = Path(a.json).name
    notes = Path(a.notes).read_text(encoding="utf-8").strip() if a.notes else ""
    Path(a.md).write_text(write_md(r, a.top, a.species, notes), encoding="utf-8", newline="\n")
    kinds = Counter(k for x in r["rows"] for k in x["kinds"])
    Path(a.json).write_text(json.dumps({"pool": r["pool_name"], "ruleset": r["ruleset"], "teams": r["teams"],
                                        "sets": r["sets"], "kinds": {k: kinds[k] for k in COHERENCE_KINDS},
                                        "warned": r["rows"]}, indent=1, ensure_ascii=False) + "\n",
                            encoding="utf-8", newline="\n")
    print(json.dumps({k: kinds[k] for k in COHERENCE_KINDS}), len(r["rows"]), "sets,",
          len({x["team"] for x in r["rows"]}), "teams")
    return 0


if __name__ == "__main__":
    sys.exit(main())
