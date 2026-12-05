#!/usr/bin/env python3
"""Records seeded random doubles battles on the Showdown oracle alone (CONTRACT.md section 11).

Each battle: two teams from tools/rig/data/teams.json (six each, legal in Reg M-D; --teams for another file such
as tools/rig/data/doubles/teams.json), four of six brought at random (the first two lead), then uniformly random
legal choices per position until the battle ends. --weighted still draws legal choices at random but favours the
moves that matter in doubles (tools/rig/gen/doubles_pool.js) and sensible targets: support moves, spread attacks,
helping moves on the ally, attacks on foes, Follow Me / Helping Hand when the partner attacks. One gzipped JSON-lines
tape per battle; the format is in tools/rig/data/doubles/README.md. Same arguments, same tapes.

    RIG_NODE=<node.exe> SHOWDOWN_DIR=<pokemon-showdown checkout> \\
        python tools/rig/doubles_record.py --battles 200 --seed 1 --out-dir tools/rig/data/doubles/tapes
        python tools/rig/doubles_record.py --battles 400 --seed 2 --weighted \\
            --teams tools/rig/data/doubles/teams.json --out-dir tools/rig/data/doubles/tapes-doubles-pool
"""
import argparse
import gzip
import itertools
import json
import os
import random
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import driver  # noqa: E402

REPO = driver.REPO
FORMAT = "gen9championsvgc2026regmd"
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


# status moves that help the ally they target
ALLY_GOOD = {"healpulse", "instruct", "afteryou", "decorate", "pollenpuff", "floralhealing", "acupressure", "coaching",
             "aromaticmist", "dragoncheer", "helpinghand", "skillswap", "lifedew", "howl"}
# moves worth more when the partner attacks this turn
PARTNER_ATTACKS = {"followme", "ragepowder", "spotlight", "helpinghand"}


class Weigher:
    """Weights of one position's candidate choices (--weighted)."""

    def __init__(self):
        pool = os.path.join(REPO, "tools", "rig", "gen", "doubles_pool.js")
        r = subprocess.run([driver.NODE, pool, "data"], capture_output=True, text=True, encoding="utf-8", check=True)
        self.moves = json.loads(r.stdout)["moves"]

    def move_id(self, state, side, pos, m):
        if isinstance(m, str):
            return m
        slot = state["sides"][side]["active"][pos]
        return state["sides"][side]["pokemon"][slot]["moves"][m]["id"]

    def is_attack(self, state, side, pos, choice):
        if not choice.startswith("move "):
            return False
        m = choice.split()[1]
        mid = self.move_id(state, side, pos, int(m) if m.isdigit() else m)
        return self.moves.get(mid, {}).get("category", "Status") != "Status"

    def __call__(self, state, side, pos, cand, before):
        if not cand.startswith("move "):
            return 1.0
        parts = cand.split()
        m = parts[1]
        mid = self.move_id(state, side, pos, int(m) if m.isdigit() else m)
        info = self.moves.get(mid, {"why": [], "category": "Status", "target": "self"})
        t = int(parts[2]) if len(parts) > 2 and parts[2] != "mega" else 0
        status = info["category"] == "Status"
        w = 8.0 if info["why"] and status else 3.0 if info["why"] else 2.0 if not status else 1.0
        if t < 0:
            if not status and mid != "pollenpuff":
                w *= 0.1
            elif info["target"] in ("normal", "any"):
                w *= 3.0 if mid in ALLY_GOOD else 0.3
        elif t > 0 and mid in ALLY_GOOD:
            w *= 0.3
        if mid in PARTNER_ATTACKS and pos == 1 and before and self.is_attack(state, side, 0, before[0]):
            w *= 3.0
        return w


def choose_side(rng, o, weigh=None):
    """Random per position, left first; the right position's draw excludes what the left ruled out. Uniform, or
    by `weigh(pos, candidate, choices so far)`."""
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
        pick = rng.choices(firsts, [weigh(i, c, out) for c in firsts])[0] if weigh else rng.choice(firsts)
        out.append(pick)
        combos = [c for c in combos if c[i] == pick]
    return out


def choose(rng, opts, state=None, weigher=None):
    out = {}
    for s in driver.SIDES:
        o = opts.get(s, {})
        if o.get("kind") in ("turn", "replace"):
            weigh = None
            if weigher and o["kind"] == "turn":
                weigh = (lambda side: lambda i, c, before: weigher(state, side, i, c, before))(s)
            out[s] = choose_side(rng, o, weigh)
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


def record(oracle, teams_pool, run_seed, bi, out_dir, weigher=None):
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
            choices = choose(rng, opts, state, weigher)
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
    ap.add_argument("--teams", default=driver.TEAMS, help="team file (a list of six-set teams)")
    ap.add_argument("--weighted", action="store_true", help="favour doubles moves and sensible targets")
    ap.add_argument("--format", default=FORMAT, help="Showdown format of the battles")
    args = ap.parse_args()
    globals()["FORMAT"] = args.format
    os.makedirs(args.out_dir, exist_ok=True)
    with open(args.teams, encoding="utf-8") as f:
        # a team is a list of sets or a dated object holding them under "team"
        teams_pool = [t["team"] if isinstance(t, dict) else t for t in json.load(f)]
    weigher = Weigher() if args.weighted else None
    oracle = driver.Proc("oracle", [driver.NODE, driver.ORACLE], args.timeout)
    t0 = time.time()
    tot = {"battles": 0, "ended": 0, "errors": 0, "steps": 0}
    for bi in range(args.start, args.start + args.battles):
        st = record(oracle, teams_pool, args.seed, bi, args.out_dir, weigher)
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
