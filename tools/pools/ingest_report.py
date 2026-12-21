"""Writes the report the live-play client gets back after an ingest of its ladder teams into CG's pool:
what was taken, what was warned about, and what `lookahead`'s build table now gives an opposing
Pokémon that has shown nothing. Reads the pool; changes nothing.

Sections of the report:
  - counts: teams by source (undated, pcsa-ladder, opgg); with --before, the ladder ids that are new,
    changed, unchanged and gone;
  - the ruleset check: teams accepted and rejected (cg.check_teams), and every warning of
    cg.team_problems by kind and block, each ladder warning with its team id;
  - Choice items and Assault Vest held with a status move, by block;
  - the origin ranges of the undated teams (data/pool-sources/undated-origins.json), checked against
    the file;
  - per species, the item shares of the build table: the whole table and the ladder block alone, and
    where the weight comes from (ladder members whose item a battle showed, ladder members whose item
    is a guess, op.gg teams, undated teams).

The shares are computed here with the table's weighting (env/src/sets.rs, `BuildTable::of_pool`): an
undated team counts PLAIN_WEIGHT, a team with a "weight" counts it, a ladder team counts 1, and each
recorded battle adds `seenweight` for every member it brought; a member's build alternatives count at
their shares. They are not measured by drawing worlds: the option `leads=FILE`, Item Clause between
teammates, the weight on Mega Stone holders and the evidence of a battle act per battle.

usage: python tools/pools/ingest_report.py [POOL] [--before OLD_POOL] [--out REPORT.md] [--species 40]
                                           [--seenweight 5] [--ruleset regmd-singles]
POOL defaults to the shipped pool. Run from the repository root with the extension built
(PYTHONPATH=python) or the wheel installed."""

import argparse
import json
import re
import sys
from collections import Counter, defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]

try:
    import champions_gym as cg
except ImportError:  # the repository's package, extension built by tools/build/python-ext.sh
    sys.path.insert(0, str(ROOT / "python"))
    import champions_gym as cg

#: `env::sets::PLAIN_WEIGHT`: an undated team's count beside teams that are not plain
PLAIN_WEIGHT = 0.1


def team_of(t):
    return t["team"] if isinstance(t, dict) else t


def block_of(t) -> str:
    if not isinstance(t, dict):
        return "undated"
    return t.get("source") or "dated"


def builds_of(member) -> list:
    """A member's build alternatives with their shares normalised to sum 1 (a plain set: itself at 1)."""
    b = member.get("builds")
    if not b:
        return [(member, 1.0)]
    total = sum(float(x.get("share", 1.0)) for x in b) or 1.0
    return [(x, float(x.get("share", 1.0)) / total) for x in b]


def table_rows(pool: list, seenweight: float):
    """Per build counted by the table: (species, item, weight, block, kind). `kind` is the source of
    the weight: undated, opgg, or for a ladder member "item shown" / "item guessed" by its
    `confirmed` parts."""
    mixed = any(isinstance(t, dict) for t in pool)
    for t in pool:
        block = block_of(t)
        ladder = block == "pcsa-ladder"
        if isinstance(t, dict) and t.get("weight") is not None:
            base = float(t["weight"])
        elif ladder:
            base = 1.0
        else:
            base = PLAIN_WEIGHT if mixed else 1.0
        brought = Counter()
        if ladder:
            for b in t.get("brings") or []:
                brought.update(b.get("brought") or [])
        for k, m in enumerate(team_of(t)):
            extra = seenweight * brought[k] if ladder else 0.0
            if ladder:
                kind = "item shown" if (m.get("confirmed") or {}).get("item") else "item guessed"
            else:
                kind = block
            for b, share in builds_of(m):
                yield m["species"], b.get("item") or "(none)", share * (base + extra), block, kind


def shares(c: Counter, n: int) -> str:
    total = sum(c.values()) or 1.0
    return ", ".join(f"{k} {100 * v / total:.0f}%" for k, v in c.most_common(n) if 100 * v / total >= 0.5)


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("pool", nargs="?", default=cg.TEAMS)
    ap.add_argument("--before", help="the pool before the ingest, for the new, changed and gone ladder ids")
    ap.add_argument("--out", help="write the report here (default: print it)")
    ap.add_argument("--species", type=int, default=40, help="species listed, by weight in the table")
    ap.add_argument("--seenweight", type=float, default=5.0)
    ap.add_argument("--ruleset", default="regmd-singles")
    a = ap.parse_args()

    text = Path(a.pool).read_text(encoding="utf-8")
    pool = json.loads(text)
    blocks = Counter(block_of(t) for t in pool)
    out = [f"# Ingest report: {Path(a.pool).name}", "", f"champions_gym {cg.__version__}, ruleset `{a.ruleset}`.", ""]

    out += ["## Counts", "", f"- {len(pool)} teams: " + ", ".join(f"{n} {b}" for b, n in blocks.items())]
    if a.before:
        old = {t["id"]: t for t in json.loads(Path(a.before).read_text(encoding="utf-8")) if isinstance(t, dict) and t.get("source") == "pcsa-ladder"}
        new = {t["id"]: t for t in pool if isinstance(t, dict) and t.get("source") == "pcsa-ladder"}
        same = sum(1 for i, t in new.items() if i in old and old[i]["team"] == t["team"])
        out.append(f"- ladder ids: {len(new.keys() - old.keys())} new, {len(new.keys() & old.keys()) - same} with changed builds, {same} unchanged, {len(old.keys() - new.keys())} gone")
    out.append("")

    n, errors = cg.check_teams(text, ruleset=a.ruleset)[:2]
    probs = cg.team_problems(text, a.ruleset)
    out += ["## Ruleset check", "", f"- accepted {n}, rejected {len(errors)}"]
    for i, why in errors[:20]:
        out.append(f"  - team {i}: {why}")
    warned = [(i, kind, what) for i, p in enumerate(probs) for kind, what in p if kind.startswith("warning")]
    by = Counter((block_of(pool[i]), kind) for i, kind, _ in warned)
    out.append(f"- warnings: {len(warned)} on {len({i for i, _, _ in warned})} teams")
    for (block, kind), k in sorted(by.items(), key=lambda x: (-x[1], x[0])):
        out.append(f"  - {block}: {kind[9:]}: {k}")
    ladder_warned = [(pool[i].get("id", i), kind[9:], what) for i, kind, what in warned if block_of(pool[i]) == "pcsa-ladder"]
    if ladder_warned:
        out += ["", "Ladder warnings:", ""] + [f"- `{i}`: {kind}: {what}" for i, kind, what in ladder_warned]
    locked = Counter()
    for i, kind, what in warned:
        m = re.match(r"warning: (Choice item|Assault Vest) with status moves", kind)
        if m:
            locked[(block_of(pool[i]), m.group(1), what.split(" ")[0])] += 1
    out += ["", "## Choice items and Assault Vest with a status move", ""]
    out += [f"- {block}: {species} with {item}: {k}" for (block, item, species), k in sorted(locked.items(), key=lambda x: (-x[1], x[0]))] or ["- none"]
    out.append("")

    origins = ROOT / "data" / "pool-sources" / "undated-origins.json"
    if origins.exists() and Path(a.pool).resolve() == Path(cg.TEAMS).resolve():
        o = json.loads(origins.read_text(encoding="utf-8"))
        ok = o["undated_teams"] == blocks["undated"] and sum(r["count"] for r in o["origins"]) == blocks["undated"] and all(r["last"] - r["first"] + 1 == r["count"] for r in o["origins"])
        out += ["## Undated teams by origin", "", f"`data/pool-sources/undated-origins.json` {'agrees with' if ok else 'DOES NOT AGREE WITH'} the pool ({blocks['undated']} undated teams)."]
        out += [f"- teams {r['first']} to {r['last']} ({r['count']}): `{r['origin']}`: {r['what']}" for r in o["origins"]] + [""]

    item, ladder_item, source = defaultdict(Counter), defaultdict(Counter), defaultdict(Counter)
    for species, it, w, block, kind in table_rows(pool, a.seenweight):
        item[species][it] += w
        source[species][kind] += w
        if block == "pcsa-ladder":
            ladder_item[species][it] += w
    top = sorted(item, key=lambda s: -sum(item[s].values()))[: a.species]
    out += ["## Item shares in the build table", "", f"For a member that has shown nothing: undated team {PLAIN_WEIGHT}, ladder team 1, each sighting {a.seenweight:g}, op.gg team its weight. Computed from the file, not drawn.", ""]
    out += ["| Species | Whole table | Ladder block | Weight from |", "|---|---|---|---|"]
    for s in top:
        out.append(f"| {s} | {shares(item[s], 6)} | {shares(ladder_item[s], 6) or '-'} | {shares(source[s], 4)} |")
    report = "\n".join(out) + "\n"
    if a.out:
        Path(a.out).write_text(report, encoding="utf-8", newline="\n")
        print(f"ingest_report.py: wrote {a.out}")
    else:
        sys.stdout.write(report)
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
