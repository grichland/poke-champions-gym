#!/usr/bin/env python3
"""Checks that two oracle builds answer singles battles identically: same requests in, same reply lines out.

Plays random singles battles (driver.py's choices, hidden choices drawn a quarter of the time) on oracle A,
sends every request to both, then replays each battle on both with its events forced. Reply lines are compared
as text after masking the wall-clock `|t:|` stamps. Used to show a change to oracle.js leaves singles alone:

    git show HEAD:tools/showdown-oracle/oracle.js > <scratch>/oracle_head.js
    RIG_NODE=<node.exe> SHOWDOWN_DIR=<pokemon-showdown checkout> \\
        python tools/rig/oracle_same.py --a <scratch>/oracle_head.js --battles 100 --transcript <scratch>/same.jsonl
"""
import argparse
import json
import os
import random
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import driver  # noqa: E402

STAMP = re.compile(r"\|t:\|\d+")


class RawProc(driver.Proc):
    """driver.Proc that also keeps the raw reply line."""

    def ask(self, req):
        line = json.dumps(req, separators=(",", ":"))
        self.p.stdin.write(line + "\n")
        self.p.stdin.flush()
        out = self.lines.get(timeout=self.timeout)
        self.last = out.rstrip("\n")
        return json.loads(out)


def teams_for(kind, rng, pool, stage4, stage5):
    ti = rng.sample(range(len(pool)), 2)
    if kind == "real":
        return {"p1": pool[ti[0]], "p2": pool[ti[1]]}
    if kind == "focus5":
        return {s: driver.stage5_team(rng, stage5, pool, True) for s in driver.SIDES}
    return {s: driver.stage4_team(rng, stage4, pool, True) for s in driver.SIDES}


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--a", required=True, help="reference oracle.js (for example the committed one)")
    ap.add_argument("--b", default=driver.ORACLE, help="oracle.js under test (default: the working copy)")
    ap.add_argument("--battles", type=int, default=60, help="battles per kind (real, focus4, focus5)")
    ap.add_argument("--seed", type=int, default=7)
    ap.add_argument("--transcript", default="", help="write every request and A's reply here (JSON lines)")
    args = ap.parse_args()
    with open(driver.TEAMS, encoding="utf-8") as f:
        # a team is a list of sets or a dated object holding them under "team"
        pool = [t["team"] if isinstance(t, dict) else t for t in json.load(f)]
    with open(driver.STAGE4, encoding="utf-8") as f:
        stage4 = json.load(f)
    with open(driver.STAGE5, encoding="utf-8") as f:
        stage5 = json.load(f)
    a = RawProc("a", [driver.NODE, args.a])
    b = RawProc("b", [driver.NODE, args.b])
    out = open(args.transcript, "w", encoding="utf-8") if args.transcript else None
    tot = {"requests": 0, "identical": 0, "different": 0, "battles": 0, "steps": 0, "refusals": 0,
           "forced_steps": 0, "first_differences": []}

    def both(req):
        ra, rb = a.ask(req), b.ask(req)
        la, lb = STAMP.sub("|t:|0", a.last), STAMP.sub("|t:|0", b.last)
        tot["requests"] += 1
        if la == lb:
            tot["identical"] += 1
        else:
            tot["different"] += 1
            if len(tot["first_differences"]) < 5:
                tot["first_differences"].append({"request": req, "a": la[:400], "b": lb[:400]})
        if out:
            out.write(json.dumps({"request": req, "reply": json.loads(la)}, separators=(",", ":")) + "\n")
        return ra

    for kind in ("real", "focus4", "focus5"):
        for bi in range(args.battles):
            rng = random.Random(f"same:{args.seed}:{kind}:{bi}")
            teams = teams_for(kind, rng, pool, stage4, stage5)
            picks = {s: rng.sample(range(6), 3) for s in driver.SIDES}
            seed = [rng.randrange(1, 65536) for _ in range(4)]
            bid = f"{kind}{bi}"
            r = both({"op": "new", "id": bid, "seed": seed, "teams": teams, "picks": picks})
            if not r.get("ok"):
                continue
            tot["battles"] += 1
            tape = [(None, r.get("events", []))]
            for _ in range(driver.MAX_DECISIONS):
                if r["state"].get("ended"):
                    break
                choices = driver.choose(rng, r["options"], 0.0 if kind == "real" else 0.25)
                r = both({"op": "step", "id": bid, "choices": choices})
                if not r.get("ok"):
                    break
                tot["steps"] += 1
                tot["refusals"] += bool(r.get("refused"))
                tape.append((choices, r.get("events", [])))
            both({"op": "release", "id": bid})
            # the same battle again with its events forced
            fid = bid + "f"
            r = both({"op": "new", "id": fid, "seed": seed, "teams": teams, "picks": picks, "force": tape[0][1]})
            for choices, evs in tape[1:]:
                if not r.get("ok"):
                    break
                r = both({"op": "step", "id": fid, "choices": choices, "force": evs})
                tot["forced_steps"] += 1
            both({"op": "release", "id": fid})
    a.close()
    b.close()
    if out:
        out.close()
    print(json.dumps(tot, indent=1))
    sys.exit(1 if tot["different"] else 0)


if __name__ == "__main__":
    main()
