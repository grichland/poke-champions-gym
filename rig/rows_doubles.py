"""Battle-log rows of the doubles tapes against Showdown's lines, step by step.

    ./target/release/rig_doubles.exe target/doubles-<set> --quiet --rows target/rows-<set>.jsonl
    python rig/rows_doubles.py target/doubles-<set> target/rows-<set>.jsonl [--examples N]

`rig_doubles --rows` writes the engine's rows of every step that replayed identically; this script maps both
sides to the common form of tools/rig/rows.py (its normalisation, unchanged) and adds what doubles needs on top:
a move item carries its target ("move" what = "<move>@<side:slot>"), a swap item its new position. It prints the
steps whose items all match and the most frequent disagreements. A move line marked [still] shows no target in
the game; its target is not compared (the engine's row still names one).
"""

import json
import pathlib
import sys

ROOT = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools" / "rig"))
import rows as rowcmp  # noqa: E402

# an ability that clears an ally's boosts (Curious Medicine) is shown for its holder, named by [of]
rowcmp.OF_HOLDS = set(rowcmp.OF_HOLDS) | {"-clearboost"}


def sd_targets(lines, names):
    """Per Showdown move line, in order: the target it names; per swap line: the new position."""
    moves, swaps = [], []
    for line in lines:
        parts = line.split("|")
        if len(parts) < 3:
            continue
        k, a = parts[1], parts[2:]
        if k == "move":
            _, _, flags = rowcmp.attrs(a)
            if "[silent]" in flags:
                continue
            t = a[2] if len(a) > 2 else ""
            # [still]: the game shows no target (attrLastMove blanks it); not compared
            moves.append("~" if "[still]" in flags else (names.who(t) if t.startswith("p") else ""))
        elif k == "swap":
            swaps.append(a[1] if len(a) > 1 else "")
    return moves, swaps


def en_targets(rows):
    moves, swaps = [], []
    for r in rows:
        if r["k"] == "move":
            moves.append(rowcmp.w_of(r.get("target")))
        elif r["k"] == "swap":
            swaps.append(str(r.get("pos", "")))
    return moves, swaps


def decorate(items, moves, swaps):
    out, mi, si = [], 0, 0
    for k, w, v in items:
        if k == "move":
            t = moves[mi] if mi < len(moves) else "?"
            mi += 1
            out.append((k, w, f"{v}@{t}"))
        elif k == "other:swap":
            p = swaps[si] if si < len(swaps) else "?"
            si += 1
            out.append(("swap", w, p))
        else:
            out.append((k, w, v))
    return out


class Stats(rowcmp.RowStats):
    def compare(self, lines, rows, state, step_id, max_examples=12, teams=None, picks=None):
        names = rowcmp.Names(state, teams, picks)
        sm, ss = sd_targets(lines, names)
        em, es = en_targets(rows)
        # Illusion: on a side that brought it only the side is compared (as RowStats does for `who`)
        ill = {str(si) for si, side in enumerate(rowcmp.SIDES) if teams and picks
               and any(rowcmp.toid(teams[side][k].get("ability", "")) == "illusion" for k in picks[side])}
        mask = lambda t: t.split(":")[0] + ":*" if ":" in t and t.split(":")[0] in ill else t
        sm, em = [mask(t) for t in sm], [mask(t) for t in em]
        em = ["~" if i < len(sm) and sm[i] == "~" else t for i, t in enumerate(em)]
        orig_sd, orig_en = rowcmp.sd_items, rowcmp.en_items
        rowcmp.sd_items = lambda ls, nm, sk: decorate(orig_sd(ls, nm, sk), sm, ss)
        rowcmp.en_items = lambda rs, ex: decorate(orig_en(rs, ex), em, es)
        try:
            super().compare(lines, rows, state, step_id, max_examples, teams, picks)
        finally:
            rowcmp.sd_items, rowcmp.en_items = orig_sd, orig_en


def main():
    args = sys.argv[1:]
    n_ex = 3
    if "--examples" in args:
        i = args.index("--examples")
        n_ex = int(args[i + 1])
        del args[i:i + 2]
    tape_dir, rows_file = pathlib.Path(args[0]), pathlib.Path(args[1])
    by_tape = {}
    for line in rows_file.read_text(encoding="utf-8").splitlines():
        if line.strip():
            r = json.loads(line)
            by_tape.setdefault(r["tape"], {})[str(r["step"])] = r["rows"]
    st = Stats()
    for tape, steps in sorted(by_tape.items()):
        recs = [json.loads(x) for x in (tape_dir / (tape + ".jsonl")).read_text(encoding="utf-8").splitlines() if x.strip()]
        new = recs[0]
        teams, picks = new["request"]["teams"], new["request"]["picks"]
        for r in recs:
            sid = "new" if r["type"] == "new" else str(r.get("step"))
            if r["type"] not in ("new", "step") or sid not in steps:
                continue
            st.compare(r["log"], steps[sid], r["state"], f"{tape}:{sid}", max_examples=n_ex, teams=teams, picks=picks)
    s = st.summary()
    print(f"ROWS steps {s['steps']} equal {s['steps_equal']}")
    for k, v in sorted(s["kinds"].items(), key=lambda kv: -(kv[1]["showdown_only"] + kv[1]["engine_only"])):
        if v["showdown_only"] or v["engine_only"]:
            print(f"KIND {k:22} both {v['both']:6} showdown_only {v['showdown_only']:5} engine_only {v['engine_only']:5}")
    for k, n in list(s["disagreements"].items())[:40]:
        print(f"DIS {n:5} {k}")
    if n_ex:
        for k, ex in list(sorted(st.examples.items(), key=lambda kv: -kv[1]["count"]))[:12]:
            e = ex["steps"][0]
            print(f"EX {k} @ {e['step']}")
            print("   sd", e["sd_items"])
            print("   en", e["en_items"])


if __name__ == "__main__":
    main()
