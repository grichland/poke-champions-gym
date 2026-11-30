#!/usr/bin/env python3
"""Records seeded random doubles battles on the Showdown oracle alone (CONTRACT.md section 11).

Each battle: two teams from tools/rig/data/teams.json (six each, legal in Reg M-C), four of six brought at random
(the first two lead), then uniformly random legal choices per position until the battle ends. One gzipped
JSON-lines tape per battle; the format is in tools/rig/data/doubles/README.md. Same --seed, same tapes.

    RIG_NODE=<node.exe> SHOWDOWN_DIR=<pokemon-showdown checkout> \\
        python tools/rig/doubles_record.py --battles 200 --seed 1 --out-dir tools/rig/data/doubles/tapes
"""
import argparse
import gzip
import itertools
import json
import os
import random
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import driver  # noqa: E402

REPO = driver.REPO
FORMAT = "gen9championsvgc2026regmc"
MAX_STEPS = 400  # a battle that runs longer is cut off (type "end", "capped": true)


def fmt_target(t):
    return f"+{t}" if t > 0 else str(t)


def position_candidates(po, replace):
    """Every choice one position may make, ignoring the other position."""
    k = po.get("kind")
    if k == "pass":
        return ["pass"]
    if replace:
        out = [f"switch {s}" for s in po.get("switches", [])]
        if po.get("pass"):
            out.append("pass")
        return out
    out = []
    for m, ts in zip(po.get("moves", []), po.get("targets", [])):
        for t in ts:
            out.append(f"move {m} {fmt_target(t)}")
            if po.get("mega") and isinstance(m, int):
                out.append(f"move {m} {fmt_target(t)} mega")
    out += [f"switch {s}" for s in po.get("switches", [])]
    return out


def legal_combo(combo, need):
    sw = [c for c in combo if c.startswith("switch ")]
    if len(set(sw)) != len(sw):
        return False
    if sum(c.endswith(" mega") for c in combo) > 1:
        return False
    return need is None or len(sw) == need


def choose_side(rng, o):
    """Uniformly random per position, left first; the right position's draw excludes what the left ruled out."""
    replace = o["kind"] == "replace"
    need = o.get("need") if replace else None
    cands = [position_candidates(po, replace) for po in o["active"]]
    combos = [c for c in itertools.product(*cands) if legal_combo(c, need)]
    if not combos:
        raise RuntimeError(f"no legal choice for options {o}")
    out = []
    for i in range(len(cands)):
        firsts = []
        for c in combos:
            if c[i] not in firsts:
                firsts.append(c[i])
        pick = rng.choice(firsts)
        out.append(pick)
        combos = [c for c in combos if c[i] == pick]
    return out


def choose(rng, opts):
    out = {}
    for s in driver.SIDES:
        o = opts.get(s, {})
        if o.get("kind") in ("turn", "replace"):
            out[s] = choose_side(rng, o)
    return out


class Tape:
    """A gzipped JSON-lines file with a fixed header (no name, no time), so equal content gives equal bytes."""

    def __init__(self, path):
        self.raw = open(path, "wb")
        self.gz = gzip.GzipFile(filename="", mode="wb", fileobj=self.raw, mtime=0)

    def write(self, rec):
        self.gz.write((json.dumps(rec, separators=(",", ":"), ensure_ascii=False) + "\n").encode("utf-8"))

    def close(self):
        self.gz.close()
        self.raw.close()


def record(oracle, teams_pool, run_seed, bi, out_dir):
    rng = random.Random(f"doubles:{run_seed}:{bi}")
    ti = rng.sample(range(len(teams_pool)), 2)
    teams = {"p1": teams_pool[ti[0]], "p2": teams_pool[ti[1]]}
    picks = {s: rng.sample(range(6), 4) for s in driver.SIDES}
    seed = [rng.randrange(1, 65536) for _ in range(4)]
    bid = f"d{bi}"
    tape = Tape(os.path.join(out_dir, f"battle-{bi:04d}.jsonl.gz"))
    stats = {"steps": 0, "ended": False, "error": None}
    try:
        req = {"op": "new", "id": bid, "format": FORMAT, "seed": seed, "teams": teams, "picks": picks}
        r = oracle.ask(req)
        if not r.get("ok"):
            tape.write({"type": "error", "battle": bi, "step": -1, "request": req, "reply": r})
            stats["error"] = r
            return stats
        tape.write({"type": "new", "battle": bi, "run_seed": run_seed, "team_index": ti, "request": req,
                    "events": r["events"], "log": r["log"], "state": r["state"]})
        state, opts = r["state"], r["options"]
        for step in range(MAX_STEPS):
            if state.get("ended") or all(opts.get(s, {}).get("kind") == "done" for s in driver.SIDES):
                break
            sd_req = oracle.ask({"op": "requests", "id": bid}).get("requests")
            choices = choose(rng, opts)
            req = {"op": "step", "id": bid, "choices": choices}
            r = oracle.ask(req)
            if not r.get("ok"):
                tape.write({"type": "error", "battle": bi, "step": step, "options": opts, "showdown": sd_req,
                            "request": req, "reply": r})
                stats["error"] = r
                return stats
            tape.write({"type": "step", "step": step, "options": opts, "showdown": sd_req, "request": req,
                        "choices": choices, "events": r["events"], "log": r["log"], "state": r["state"]})
            stats["steps"] += 1
            state, opts = r["state"], r["options"]
        capped = not state.get("ended")
        stats["ended"] = bool(state.get("ended"))
        tape.write({"type": "end", "battle": bi, "steps": stats["steps"], "turn": state.get("turn"),
                    "winner": state.get("winner"), "capped": capped, "options": opts})
        return stats
    finally:
        tape.close()
        oracle.ask({"op": "release", "id": bid})


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--battles", type=int, default=200)
    ap.add_argument("--start", type=int, default=0, help="first battle index (battle i uses seed:i)")
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--out-dir", default=os.path.join(REPO, "tools", "rig", "data", "doubles", "tapes"))
    ap.add_argument("--timeout", type=float, default=driver.TIMEOUT)
    ap.add_argument("--progress", type=int, default=0, help="print progress every N battles")
    args = ap.parse_args()
    os.makedirs(args.out_dir, exist_ok=True)
    with open(driver.TEAMS, encoding="utf-8") as f:
        teams_pool = json.load(f)
    oracle = driver.Proc("oracle", [driver.NODE, driver.ORACLE], args.timeout)
    t0 = time.time()
    tot = {"battles": 0, "ended": 0, "errors": 0, "steps": 0}
    for bi in range(args.start, args.start + args.battles):
        st = record(oracle, teams_pool, args.seed, bi, args.out_dir)
        tot["battles"] += 1
        tot["ended"] += st["ended"]
        tot["steps"] += st["steps"]
        if st["error"]:
            tot["errors"] += 1
            print(f"battle {bi}: {json.dumps(st['error'])[:300]}", file=sys.stderr, flush=True)
        if args.progress and tot["battles"] % args.progress == 0:
            print(f"{tot['battles']} battles, {tot['steps']} steps, {time.time() - t0:.0f}s", file=sys.stderr, flush=True)
    oracle.close()
    tot["seconds"] = round(time.time() - t0, 1)
    tot["restarts"] = oracle.restarts
    print(json.dumps(tot))


if __name__ == "__main__":
    main()
