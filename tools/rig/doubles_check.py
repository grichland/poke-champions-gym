#!/usr/bin/env python3
"""Replays doubles tapes through the oracle with every step's events forced (`force`), as the engine rig will,
and checks that events, log, snapshot and options come back identical. A tape that replays is one the engine
can be forced with. Also checks that a step whose shuffle is forced by `value` alone (no `draws`) replays the same,
and that a tape without its moot events (contract 11.7) replays the same (the oracle answers them itself).

--perturb moot: the moot experiment. Every moot event (`"moot": true`, `target` and `shuffle`) is answered with
another legal value (the other candidate; a shuffle with its first draw changed); log, snapshots, options and the
non-moot events must stay identical. Any step that changes proves an event was not moot.
--perturb real: the converse. Every real `target` draw gets the other candidate; counts the steps where that
changed the battle (each step is replayed from an identical state, so a change belongs to that step's draws).

    RIG_NODE=<node.exe> SHOWDOWN_DIR=<pokemon-showdown checkout> \\
        python tools/rig/doubles_check.py tools/rig/data/doubles/tapes [--perturb moot|real]
"""
import argparse
import collections
import glob
import gzip
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import driver  # noqa: E402


def canon(x):
    return json.dumps(x, sort_keys=True, separators=(",", ":"))


def strip_draws(events):
    return [{k: v for k, v in e.items() if k != "draws"} if e.get("key") == "shuffle" else e for e in events]


def real(events):
    return [e for e in events if not e.get("moot")]


def load(path):
    return [json.loads(line) for line in gzip.open(path, "rt", encoding="utf-8")]


def check(oracle, recs, variant):
    """variant: plain, by_value (shuffles by value), no_moot (moot events left out). None or an error string."""
    head = recs[0]
    if head.get("type") != "new":
        return f"no new record ({head.get('type')})"
    bid = "chk"
    oracle.ask({"op": "release", "id": bid})

    def forced(evs):
        if variant == "by_value":
            return strip_draws(evs)
        if variant == "no_moot":
            return real(evs)
        return evs

    r = oracle.ask(dict(head["request"], id=bid, force=forced(head["events"])))
    if not r.get("ok"):
        return f"new: {r}"
    for f in ("log", "state"):
        if canon(r[f]) != canon(head[f]):
            return f"new: {f} differs"
    if canon(real(r["events"]) if variant == "no_moot" else r["events"]) != canon(
            real(head["events"]) if variant == "no_moot" else head["events"]):
        return "new: events differ"
    steps = [x for x in recs if x.get("type") == "step"]
    for st in steps:
        if canon(r["options"]) != canon(st["options"]):
            return f"step {st['step']}: options differ"
        r = oracle.ask({"op": "step", "id": bid, "choices": st["choices"], "force": forced(st["events"])})
        if not r.get("ok"):
            return f"step {st['step']}: {r.get('error')} {r.get('detail', '')}"
        for f in ("log", "state"):
            if canon(r[f]) != canon(st[f]):
                return f"step {st['step']}: {f} differs"
        a, b = (real(r["events"]), real(st["events"])) if variant == "no_moot" else (r["events"], st["events"])
        if canon(a) != canon(b):
            return f"step {st['step']}: events differ"
    end = recs[-1]
    if end.get("type") == "end" and canon(r["options"]) != canon(end["options"]):
        return "end: options differ"
    oracle.ask({"op": "release", "id": bid})
    return None


def perturbed(oracle, recs, mode, tot, name):
    """Each step replayed from the tape's own state: the battle is rebuilt by forcing the earlier steps as recorded,
    then this step is forced with `perturb`."""
    head = recs[0]
    steps = [x for x in recs if x.get("type") == "step"]
    stages = [(None, head)] + [(i, st) for i, st in enumerate(steps)]
    for idx, (si, st) in enumerate(stages):
        evs = st["events"]
        if mode == "moot":
            n_t = sum(1 for e in evs if e.get("moot") and e["key"] == "target")
            n_s = sum(1 for e in evs if e.get("moot") and e["key"] == "shuffle")
            if not n_t and not n_s:
                continue
        else:
            n_t = sum(1 for e in evs if not e.get("moot") and e["key"] == "target")
            n_s = 0
            if not n_t:
                continue
        bid = "ptb"
        oracle.ask({"op": "release", "id": bid})
        if si is None:
            r = oracle.ask(dict(head["request"], id=bid, force=evs, perturb=mode))
        else:
            r = oracle.ask(dict(head["request"], id=bid, force=head["events"]))
            for prev in steps[:si]:
                r = oracle.ask({"op": "step", "id": bid, "choices": prev["choices"], "force": prev["events"]})
            r = oracle.ask({"op": "step", "id": bid, "choices": st["choices"], "force": evs, "perturb": mode})
        oracle.ask({"op": "release", "id": bid})
        tot["steps"] += 1
        tot["target_events"] += n_t
        tot["shuffle_events"] += n_s
        changed = None
        if not r.get("ok"):
            changed = f"{r.get('error')} {r.get('detail', '')}"[:200]
        else:
            for f in ("log", "state"):
                if canon(r[f]) != canon(st[f]):
                    changed = f"{f} differs"
                    break
            if not changed and canon(real(r["events"])) != canon(real(evs)):
                changed = "real events differ"
            nxt = stages[idx + 1][1]["options"] if idx + 1 < len(stages) else recs[-1].get("options")
            if not changed and nxt is not None and canon(r["options"]) != canon(nxt):
                changed = "options differ"
        if changed:
            tot["changed_steps"] += 1
            for e in evs:
                if e["key"] == "target" and bool(e.get("moot")) == (mode == "moot"):
                    tot["changed_by_move"][e.get("move") or e.get("effect")] += 1
            if len(tot["examples"]) < 8:
                tot["examples"].append(f"{name} step {si}: {changed}")
        else:
            for e in evs:
                if e["key"] == "target" and bool(e.get("moot")) == (mode == "moot"):
                    tot["unchanged_by_move"][e.get("move") or e.get("effect")] += 1


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("tapes", help="directory of battle-*.jsonl.gz tapes, or one tape")
    ap.add_argument("--offset", type=int, default=0, help="skip the first N tapes")
    ap.add_argument("--limit", type=int, default=0, help="check only N tapes")
    ap.add_argument("--perturb", choices=["moot", "real"], default=None)
    args = ap.parse_args()
    paths = sorted(glob.glob(os.path.join(args.tapes, "*.jsonl.gz"))) if os.path.isdir(args.tapes) else [args.tapes]
    paths = paths[args.offset:]
    if args.limit:
        paths = paths[:args.limit]
    oracle = driver.Proc("oracle", [driver.NODE, driver.ORACLE], 60.0)
    if args.perturb:
        tot = {"tapes": len(paths), "perturb": args.perturb, "steps": 0, "target_events": 0, "shuffle_events": 0,
               "changed_steps": 0, "examples": [], "changed_by_move": collections.Counter(),
               "unchanged_by_move": collections.Counter()}
        for p in paths:
            perturbed(oracle, load(p), args.perturb, tot, os.path.basename(p))
        tot["changed_by_move"] = dict(tot["changed_by_move"].most_common())
        tot["unchanged_by_move"] = dict(tot["unchanged_by_move"].most_common())
        oracle.close()
        print(json.dumps(tot, indent=1))
        sys.exit(1 if args.perturb == "moot" and tot["changed_steps"] else 0)
    variants = ("plain", "by_value", "no_moot")
    tot = {"tapes": len(paths), **{f"identical_{v}": 0 for v in variants}, "failures": []}
    for p in paths:
        recs = load(p)
        for v in variants:
            err = check(oracle, recs, v)
            if err:
                tot["failures"].append(f"{os.path.basename(p)} ({v}): {err}")
            else:
                tot[f"identical_{v}"] += 1
    oracle.close()
    print(json.dumps(tot, indent=1))
    sys.exit(1 if tot["failures"] else 0)


if __name__ == "__main__":
    main()
