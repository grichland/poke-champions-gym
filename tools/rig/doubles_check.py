#!/usr/bin/env python3
"""Replays doubles tapes through the oracle with every step's events forced (`force`), as the engine rig will,
and checks that events, log, snapshot and options come back identical. A tape that replays is one the engine
can be forced with. Also checks that a step whose shuffle is forced by `value` alone (no `draws`) replays the same.

    RIG_NODE=<node.exe> SHOWDOWN_DIR=<pokemon-showdown checkout> \\
        python tools/rig/doubles_check.py tools/rig/data/doubles/tapes
"""
import argparse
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


def check(oracle, path, by_value):
    recs = [json.loads(line) for line in gzip.open(path, "rt", encoding="utf-8")]
    head = recs[0]
    if head.get("type") != "new":
        return f"no new record ({head.get('type')})"
    bid = "chk"
    oracle.ask({"op": "release", "id": bid})
    req = dict(head["request"], id=bid, force=strip_draws(head["events"]) if by_value else head["events"])
    r = oracle.ask(req)
    if not r.get("ok"):
        return f"new: {r}"
    for f in ("events", "log", "state"):
        if canon(r[f]) != canon(head[f]):
            return f"new: {f} differs"
    steps = [x for x in recs if x.get("type") == "step"]
    for i, st in enumerate(steps):
        if canon(r["options"]) != canon(st["options"]):
            return f"step {st['step']}: options differ"
        ev = strip_draws(st["events"]) if by_value else st["events"]
        r = oracle.ask({"op": "step", "id": bid, "choices": st["choices"], "force": ev})
        if not r.get("ok"):
            return f"step {st['step']}: {r.get('error')} {r.get('detail', '')}"
        for f in ("events", "log", "state"):
            if canon(r[f]) != canon(st[f]):
                return f"step {st['step']}: {f} differs"
    end = recs[-1]
    if end.get("type") == "end" and canon(r["options"]) != canon(end["options"]):
        return "end: options differ"
    oracle.ask({"op": "release", "id": bid})
    return None


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("tapes", help="directory of battle-*.jsonl.gz tapes, or one tape")
    ap.add_argument("--limit", type=int, default=0, help="check only the first N tapes")
    args = ap.parse_args()
    paths = sorted(glob.glob(os.path.join(args.tapes, "*.jsonl.gz"))) if os.path.isdir(args.tapes) else [args.tapes]
    if args.limit:
        paths = paths[:args.limit]
    oracle = driver.Proc("oracle", [driver.NODE, driver.ORACLE])
    tot = {"tapes": len(paths), "identical": 0, "identical_by_value": 0, "failures": []}
    for p in paths:
        for by_value in (False, True):
            err = check(oracle, p, by_value)
            if err:
                tot["failures"].append(f"{os.path.basename(p)}{' (by value)' if by_value else ''}: {err}")
            else:
                tot["identical_by_value" if by_value else "identical"] += 1
    oracle.close()
    print(json.dumps(tot, indent=1))
    sys.exit(1 if tot["failures"] else 0)


if __name__ == "__main__":
    main()
