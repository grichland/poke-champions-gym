"""Writes every build's weighted share in lookahead's build table, for the species with the most
weight: a list to review the builds an opposing Pokémon that has shown nothing is guessed to have.
Reads the pool; changes nothing.

The weights are ingest_report.py's (`weighted_builds`, after env/src/sets.rs
`BuildTable::of_pool_weighed`): undated team PLAIN_WEIGHT, ladder team 1, op.gg team its weight, each
sighting `seenweight` for every member it brought, a member's alternatives at their shares, and with
`--decay D` (default 10, lookahead's default; 0: off) a dated team's own count and each sighting times
exp(-age / D) in days from `--day`, and with `--seencap C` (default 3; 0: no cap) at most C sightings
per ladder team member. Builds that differ only in move order are one build. A share is
of its species' weight; it is not drawn, and per-battle evidence, Item Clause and the Mega weight
are not applied.

usage: python tools/pools/build_shares.py [POOL] [--out data/pool-sources/build-shares.md] [--species 50]
                                          [--seenweight 5] [--decay 10] [--seencap 3] [--day YYYY-MM-DD]
POOL defaults to the shipped pool. Run from the repository root with the extension built
(PYTHONPATH=python) or the wheel installed."""

import argparse
import json
import sys
from collections import Counter, defaultdict
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from ingest_report import DECAY_DEFAULT, PLAIN_WEIGHT, SEENCAP_DEFAULT, cg, day_of, today, weighted_builds  # noqa: E402

STATS = ("hp", "atk", "def", "spa", "spd", "spe")


def build_key(b) -> tuple:
    evs = b.get("evs") or {}
    return (b.get("item") or "(none)", b.get("ability") or "", b.get("nature") or "",
            "/".join(str(evs.get(s, 0)) for s in STATS), tuple(sorted(b.get("moves") or [])), b.get("tera") or b.get("tera_type") or "")


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("pool", nargs="?", default=cg.TEAMS)
    ap.add_argument("--out", help="write the list here (default: print it)")
    ap.add_argument("--species", type=int, default=50, help="species listed, by weight in the table")
    ap.add_argument("--seenweight", type=float, default=5.0)
    ap.add_argument("--decay", type=float, default=DECAY_DEFAULT, help="recency D in days (0: off)")
    ap.add_argument("--seencap", type=int, default=SEENCAP_DEFAULT, help="sightings counted per ladder team member (0: no cap)")
    ap.add_argument("--day", default=today(), help="the day ages are measured from (default today, UTC)")
    a = ap.parse_args()

    pool = json.loads(Path(a.pool).read_text(encoding="utf-8"))
    weight = defaultdict(Counter)  # species -> build key -> weight
    source = defaultdict(lambda: defaultdict(Counter))  # species -> build key -> kind -> weight
    for species, b, w, _block, kind in weighted_builds(pool, a.seenweight, a.decay, day_of(a.day), a.seencap):
        k = build_key(b)
        weight[species][k] += w
        source[species][k][kind] += w
    total = {s: sum(c.values()) for s, c in weight.items()}
    grand = sum(total.values()) or 1.0
    top = sorted(total, key=lambda s: -total[s])[: a.species]
    tera = any(k[5] for c in weight.values() for k in c)

    rec = f"a dated team and each sighting times exp(-age / {a.decay:g}) in days, ages from {a.day}" if a.decay > 0 else "no recency weighting"
    rec += f"; at most {a.seencap} sightings per member" if a.seencap > 0 else "; no sighting cap"
    out = [f"# Build shares: {Path(a.pool).name}", "",
           f"champions_gym {cg.__version__}. Weights: undated team {PLAIN_WEIGHT}, ladder team 1, each sighting {a.seenweight:g}, "
           f"op.gg team its weight; {rec}. Top {len(top)} species by weight; every build of each, its share of the species' "
           "weight. \"From\" splits a build's weight by source (ladder members whose item a battle showed or guessed, op.gg, "
           "undated). Computed from the file, not drawn.", "", "## Species", "",
           "| # | Species | Usage | Builds |", "|---|---|---|---|"]
    out += [f"| {i} | {s} | {100 * total[s] / grand:.1f}% | {len(weight[s])} |" for i, s in enumerate(top, 1)]
    for i, s in enumerate(top, 1):
        out += ["", f"## {i}. {s} ({100 * total[s] / grand:.1f}% usage, {len(weight[s])} builds)", ""]
        head = "| Share | Item | Ability | Nature | Points | Moves |" + (" Tera |" if tera else "") + " From |"
        out += [head, "|" + "---|" * (head.count("|") - 1)]
        for k, w in weight[s].most_common():
            src = source[s][k]
            frm = ", ".join(f"{n} {100 * v / w:.0f}%" for n, v in src.most_common())
            out.append(f"| {100 * w / total[s]:.1f}% | {k[0]} | {k[1]} | {k[2]} | {k[3]} | {', '.join(k[4])} |" + (f" {k[5] or '-'} |" if tera else "") + f" {frm} |")
    text = "\n".join(out) + "\n"
    if a.out:
        Path(a.out).write_text(text, encoding="utf-8", newline="\n")
        print(f"build_shares.py: wrote {a.out}")
    else:
        sys.stdout.write(text)
    return 0


if __name__ == "__main__":
    sys.exit(main())
