"""Replay check of the doubles live session: recorded games are fed to a session, one per game and seat.

A set is a folder holding `manifest.json` (the ruleset), `teams.json` (the team sheets) and `games.jsonl`
(one game per line with its protocol lines, teams, winner and end). Each unit, a game read as one seat,
is sent to a fresh session as the messages of contracts/LIVE-DOUBLES.md: `battle_start` (our sheets, the
opponent's six species from the `poke` lines, the picks as played), `preview_request`, the lines from the
first `switch` line on in seeded chunks, a `decision_request` at every request point of the seat (in a
seeded half of the replaces, after the blank line that follows the point), the last lines, and
`battle_end` with the game's result.

The answers do not change the recorded game; each is checked. The checks cover the reply's shape against
the contract, its seq, the pair the player gave against `notes.pair` and against the mask the player was
handed, masks with one legal pair (answered without the player), repeated seqs, stale seqs and retries,
and the session's status after `battle_end`. A tenth of the units are also replayed with a restart: the
replies after the restart must equal those of the uninterrupted run, and the player's `observe` hook must
see each replayed request exactly once.

The reference board is built from the true sheets (the session's stand-in for checks, `board="truth"`),
not from guessed versions of the opponent. The set's folder is printed as `<set>`, and no protocol line,
player name or game id is printed. The package under test is the one of this checkout (`python/` next to
`bench/`), which is put first on the import path.

Usage: python -I bench/python/doubles_live_replay.py --set DIR [--player random|random@order=first]
       [--strip-colour] [--first-game N] [--games M] [--seed N] [--workers N] [--max-seconds 540]
Exit 0: a pass. Exit 1: a must-be-0 count is not 0 or a whole run is below its minimum. Exit 2: a bad
argument or the run stopped at --max-seconds (not a pass).
"""

from __future__ import annotations

import argparse
import json
import os
import random
import sys
import time
from collections import Counter
from concurrent.futures import ProcessPoolExecutor
from typing import Any, Dict, List, Optional, Tuple

# Import the package of this checkout before any installed one (`-I` ignores PYTHONPATH).
sys.path.insert(0, os.path.join(os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))), "python"))

import champions_gym as cg  # noqa: E402
from champions_gym import doubles_live as dl  # noqa: E402

# Minimum request counts, by `when`, that a run over the whole set must reach to pass.
MIN = {"turn": 8000, "end_of_turn": 1500, "mid_turn": 150}
# Stat keys of a sheet's `points` and `stats`.
KEYS = ("hp", "atk", "def", "spa", "spd", "spe")

# Counts that are reported only.
COUNTED = [
    "units played", "units with our side mirrored", "units restarted", "games the reader refuses (Illusion, Ally Switch), counted apart",
    "turn requests", "end_of_turn requests", "mid_turn requests", "request points with no action screen (not sent)",
    "requests the player was asked", "requests answered with one legal pair", "repeated seqs sent", "stale seqs sent", "retries sent",
]
# Counts that fail the run when above zero.
MUST_BE_0 = [
    "games whose team or picks cannot be read", "replies not as the contract says", "requests with no reply", "replies with another seq",
    "replies with no orders", "replies whose notes.pair is not the player's pair", "replies whose pair is not 1 in the mask handed to the player",
    "players asked with one legal pair", "single answers where the player was called", "repeated seqs that called the player or answered differently",
    "stale seqs answered", "retries answered with another seq or other orders", "replies after a restart that differ from the uninterrupted run",
    "replayed requests the observe hook did not see exactly once", "preview replies not the picks given", "units whose status after battle_end is not ended, closed and clean",
    "units whose reader result differs from the game's winner", "anomalies at the end", "units cut", "unplaced lines", "unparsed lines", "units whose play raised",
]


def to_id(s: str) -> str:
    """The id form of a name: lower case, letters and digits only."""
    return "".join(c for c in str(s).lower() if c.isalnum())


def strip_colour(line: str) -> str:
    """Returns `line` with the colour letter removed from an HP of 20 or 50 percent (`20/100y` becomes
    `20/100`)."""
    out = []
    for f in line.split("|"):
        head, sep, rest = f.partition(" ")
        for p in ("20/100", "50/100"):
            if head.startswith(p) and head[len(p):] in ("g", "y", "r"):
                f = p + sep + rest
                break
        out.append(f)
    return "|".join(out)


def own_set(s: Dict[str, Any]) -> Dict[str, Any]:
    """Converts a sheet of the set to an entry of `battle_start.own_team`. The stats the game shows
    are not known and are sent as zeros."""
    evs = s.get("evs") or {}
    o: Dict[str, Any] = {"species": to_id(s["species"])}
    if s.get("item"):
        o["item"] = to_id(s["item"])
    o["ability"] = to_id(s.get("ability", ""))
    o["moves"] = [to_id(m) for m in s.get("moves", [])]
    o["nature"] = to_id(s.get("nature", ""))
    o["points"] = {k: int(evs.get(k, 0)) for k in KEYS}
    o["stats"] = {k: 0 for k in KEYS}
    if s.get("gender") in ("M", "F"):
        o["gender"] = s["gender"]
    return o


class Recorder:
    """A built-in doubles player, by name, that records the mask it was handed and the pair it gave for
    each seq, how often it was called, and what its `observe` hook saw."""

    def __init__(self, spec: str, seed: int) -> None:
        self.inner = dl.load_doubles_player(spec, None, seed)
        self.name = spec
        self.asked: Dict[int, Tuple[Any, int]] = {}
        self.calls: Counter = Counter()
        self.observed: Counter = Counter()

    def choose(self, request: Any) -> Dict[str, Any]:
        """Asks the wrapped player and records the request's mask and the chosen pair by seq."""
        out = self.inner.choose(request)
        self.calls[int(request.seq)] += 1
        self.asked[int(request.seq)] = (request.pair_mask.reshape(-1).copy(), int(out["pair"]))
        return out

    def observe(self, request: Any, pair: Any, how: Any) -> None:
        """Counts a request the session reports without asking, by seq and `how`."""
        if isinstance(request, dict) and request.get("seq") is not None:
            self.observed[(int(request["seq"]), str(how))] += 1


def msg(tag: str, typ: str, **kw: Any) -> Dict[str, Any]:
    """A contract message of type `typ` for battle `tag` with the fields `kw`."""
    m = {"v": "0.1", "battle": tag, "type": typ}
    m.update(kw)
    return m


def play(ctx: Dict[str, Any], gi: int, seat: int, unit: Dict[str, Any], restart: Optional[int], c: Counter) -> Dict[int, str]:
    """Plays one unit through a fresh session and returns the replies by seq, as JSON text.

    With `restart` set, a new session replaces the first before request point `restart` and is sent every
    earlier message again, the answered requests marked `replay` with what was played. Failed checks are
    counted in `c`.
    """
    tag = "g%d-s%d" % (gi, seat)
    texts, pts, picks = unit["texts"], unit["pts"], unit["picks"]
    rng = random.Random(unit["seed"])

    def fresh() -> Tuple[Any, Recorder]:
        """A new session on the true sheets with a new recording player."""
        rec = Recorder(ctx["player"], unit["seed"])
        s = dl._BoardSession(ruleset=ctx["ruleset"], player=rec, seed=ctx["seed"], board="truth", truth=unit["truth"])
        return s, rec

    sess, rec = fresh()
    sent: List[Dict[str, Any]] = []
    out: Dict[int, str] = {}
    start = msg(tag, "battle_start", seat=seat, own_team=unit["own_team"], opp_preview=unit["opp"], picks=picks[seat])
    sess.handle(start)
    sent.append(start)
    pv = msg(tag, "preview_request")
    r = sess.handle(pv)
    if not r or r.get("picks") != picks[seat] or not (r.get("notes") or {}).get("given"):
        c["preview replies not the picks given"] += 1
    sent.append(pv)
    fed = unit["first_switch"]
    last = unit["last"]

    def send_lines(s: Any, upto: int) -> None:
        """Sends the lines not yet sent, up to index `upto`, in chunks of one to eight lines."""
        nonlocal fed
        while fed < upto:
            n = min(1 + rng.randrange(8), upto - fed)
            m = msg(tag, "lines", lines=texts[fed:fed + n])
            s.handle(m)
            sent.append(m)
            fed += n

    for i, p in enumerate(pts):
        if restart == i:
            c["units restarted"] += 1
            sess2, rec2 = fresh()
            replayed = []
            for m in sent:
                m = dict(m)
                if m["type"] == "preview_request":
                    m["replay"] = True
                    m["played"] = {"picks": picks[seat]}
                elif m["type"] == "decision_request":
                    m["replay"] = True
                    prev = out.get(m["seq"])
                    if prev is not None and "orders" in json.loads(prev):
                        m["played"] = {"orders": json.loads(prev)["orders"]}
                        replayed.append(m["seq"])
                sess2.handle(m)
            for s in replayed:
                if rec2.observed[(s, "played")] + rec2.observed[(s, "replayed")] != 1 or rec2.calls[s] != 0:
                    c["replayed requests the observe hook did not see exactly once"] += 1
            sess, rec = sess2, rec2
        send_lines(sess, min(p["upto"], last))
        seq = p["msg"]["seq"]
        c["%s requests" % {"turn_start": "turn"}.get(p["msg"]["when"], p["msg"]["when"])] += 1
        before = sum(rec.calls.values())
        r = sess.handle(p["msg"])
        called = sum(rec.calls.values()) > before
        sent.append(p["msg"])
        if r is None:
            c["requests with no reply"] += 1
            continue
        text = json.dumps(r, sort_keys=True)
        out[seq] = text
        try:
            kind = dl.check_reply(r)
        except ValueError:
            kind = "bad"
            c["replies not as the contract says"] += 1
        if kind != "orders" and kind != "bad":
            c["replies with no orders"] += 1
        if r.get("seq") != seq:
            c["replies with another seq"] += 1
        notes = r.get("notes") or {}
        if called:
            c["requests the player was asked"] += 1
            mask, pair = rec.asked[seq]
            if int(mask.sum()) == 1:
                c["players asked with one legal pair"] += 1
            if notes.get("pair") != pair and not notes.get("replaced"):
                c["replies whose notes.pair is not the player's pair"] += 1
            if notes.get("pair") is not None and mask[int(notes["pair"])] != 1:
                c["replies whose pair is not 1 in the mask handed to the player"] += 1
        if notes.get("single"):
            c["requests answered with one legal pair"] += 1
            if called:
                c["single answers where the player was called"] += 1
        if rng.randrange(8) == 0:
            c["repeated seqs sent"] += 1
            n0 = sum(rec.calls.values())
            r2 = sess.handle(p["msg"])
            if r2 is None or r2.get("orders") != r.get("orders") or not (r2.get("notes") or {}).get("repeated") or sum(rec.calls.values()) != n0:
                c["repeated seqs that called the player or answered differently"] += 1
            c["stale seqs sent"] += 1
            old = dict(p["msg"], seq=seq - 1)
            if sess.handle(old) is not None:
                c["stale seqs answered"] += 1
            sent.append(old)
        if rng.randrange(8) == 0:
            c["retries sent"] += 1
            rt = msg(tag, "decision_request", seq=seq + 1, kind=p["msg"]["kind"], when=p["msg"]["when"], retry=True)
            r3 = sess.handle(rt)
            if r3 is None or r3.get("seq") != seq + 1 or r3.get("orders") != r.get("orders"):
                c["retries answered with another seq or other orders"] += 1
    send_lines(sess, last)
    sess.handle(msg(tag, "battle_end", result=unit["result"][seat][0]))
    st = sess.status()
    if not (st.get("ended") and st.get("open_request") is None):
        c["units whose status after battle_end is not ended, closed and clean"] += 1
    if (st.get("reader") or {}).get("result") != unit["result"][seat][1]:
        c["units whose reader result differs from the game's winner"] += 1
    c["anomalies at the end"] += len(st.get("anomalies") or [])
    if st.get("cut") is not None:
        c["units cut"] += 1
    c["unplaced lines"] += int((st.get("reader") or {}).get("unplaced", 0))
    c["unparsed lines"] += int((st.get("reader") or {}).get("unparsed", 0))
    sess.close()
    return out


def units_of(ctx: Dict[str, Any], gi: int, g: Dict[str, Any], c: Counter) -> List[Dict[str, Any]]:
    """Builds the two units (one per seat) of game `g`: its lines, request points, picks, sheets, result
    and seeded choices. Returns an empty list, and counts the reason in `c`, when the game cannot be read."""
    lines = g["lines"]
    try:
        picks = dl.played_picks(lines)
    except RuntimeError as e:
        if "refused" in str(e):
            c["games the reader refuses (Illusion, Ally Switch), counted apart"] += 1
        else:
            c["games whose team or picks cannot be read"] += 1
        return []
    teams = ctx["teams"]
    try:
        sheets = [teams[int(g["teams"][0])], teams[int(g["teams"][1])]]
    except (IndexError, KeyError, TypeError, ValueError):
        c["games whose team or picks cannot be read"] += 1
        return []
    texts = [strip_colour(x) for x in lines] if ctx["strip"] else list(lines)
    first_switch = next((i for i, x in enumerate(lines) if x.startswith("|switch|")), len(lines))
    last = 1 + max((i for i, x in enumerate(lines) if not (x.startswith("|win|") or x == "|tie" or x.startswith("|tie|"))), default=-1)
    w = g.get("winner")
    forfeit = g.get("end") == 1
    tie = any(x == "|tie" or x.startswith("|tie|") for x in lines)
    out = []
    for seat in (0, 1):
        res = ("unknown", "none")
        if w == seat:
            res = ("forfeit" if forfeit else "win", "p1" if seat == 0 else "p2")
        elif w == 1 - seat:
            res = ("loss", "p2" if seat == 0 else "p1")
        elif tie:
            res = ("tie", "tie")
        opp = [to_id(x.split("|")[3].split(",")[0]) for x in lines if x.startswith("|poke|p%d|" % (2 - seat))]
        seed = dl._cg.mix_seed(dl._cg.mix_seed(ctx["seed"], gi), 100 + seat)
        rng = random.Random(seed)
        pts = []
        seq = 0
        for p in dl.request_points(lines, seat):
            if not p["asked"]:
                c["request points with no action screen (not sent)"] += 1
                continue
            seq += 2
            blank_first = p["kind"] != "turn" and p["at_line"] < len(lines) and lines[p["at_line"]] == "|" and rng.randrange(2) == 0
            pts.append({"upto": p["at_line"] + int(blank_first), "msg": msg("g%d-s%d" % (gi, seat), "decision_request", seq=seq, kind=p["kind"], when=p["when"])})
        out.append({
            "seat": seat, "seed": seed, "texts": texts, "pts": pts, "picks": picks, "first_switch": first_switch, "last": last,
            "own_team": [own_set(s) for s in sheets[seat]], "opp": opp, "truth": {"teams": sheets, "four": picks},
            "result": {seat: res}, "restart": (rng.randrange(len(pts)) if pts and rng.randrange(10) == 0 else None),
        })
    return out


def run_chunk(args: Tuple[Dict[str, Any], int, int, float]) -> Tuple[Counter, List[int]]:
    """Worker entry: plays the games with index a to b - 1 until the deadline and returns the counts and
    the indices of the games finished. A game whose play raises counts as one failure and nothing else."""
    ctx, a, b, deadline = args
    games = load_games(ctx["set"], a, b)
    c: Counter = Counter()
    done = []
    for gi, g in zip(range(a, b), games):
        if time.time() >= deadline:
            break
        one: Counter = Counter()
        try:
            for u in units_of(ctx, gi, g, one):
                seat = u["seat"]
                c1: Counter = Counter()
                whole = play(ctx, gi, seat, u, None, c1)
                one.update(c1)
                one["units played"] += 1
                if u["picks"][seat][0] > u["picks"][seat][1]:
                    one["units with our side mirrored"] += 1
                if u["restart"] is not None:
                    c2: Counter = Counter()
                    again = play(ctx, gi, seat, u, u["restart"], c2)
                    one["units restarted"] += c2["units restarted"]
                    for p in u["pts"][u["restart"]:]:
                        s = p["msg"]["seq"]
                        if whole.get(s) != again.get(s):
                            one["replies after a restart that differ from the uninterrupted run"] += 1
                    one["replayed requests the observe hook did not see exactly once"] += c2["replayed requests the observe hook did not see exactly once"]
        except Exception:
            one = Counter({"units whose play raised": 1})
        c.update(one)
        done.append(gi)
    return c, done


def load_games(folder: str, a: int, b: int) -> List[Dict[str, Any]]:
    """The games with index a to b - 1 of the set's `games.jsonl`."""
    out = []
    with open(os.path.join(folder, "games.jsonl"), encoding="utf-8") as f:
        for i, line in enumerate(f):
            if i >= b:
                break
            if i >= a:
                out.append(json.loads(line))
    return out


def main(argv: Optional[List[str]] = None) -> int:
    """Runs the replay over the chosen games in worker processes, prints the counts and returns the exit
    code described in the module docstring."""
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--set", required=True)
    ap.add_argument("--player", default="random")
    ap.add_argument("--strip-colour", action="store_true")
    ap.add_argument("--first-game", type=int, default=0)
    ap.add_argument("--games", type=int, default=None)
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--workers", type=int, default=8)
    ap.add_argument("--max-seconds", type=float, default=540.0)
    a = ap.parse_args(argv)
    if not (0 < a.max_seconds <= 600):
        print("doubles_live_replay: --max-seconds must be above 0 and at most 600", file=sys.stderr)
        return 2
    t0 = time.time()
    try:
        dl.load_doubles_player(a.player)
        with open(os.path.join(a.set, "manifest.json"), encoding="utf-8") as f:
            ruleset = json.load(f)["ruleset"]
        with open(os.path.join(a.set, "teams.json"), encoding="utf-8") as f:
            teams = json.load(f)
        with open(os.path.join(a.set, "games.jsonl"), encoding="utf-8") as f:
            n = sum(1 for _ in f)
    except (OSError, ValueError, KeyError, TypeError) as e:
        print("doubles_live_replay: %s" % type(e).__name__, file=sys.stderr)
        return 2
    first = min(a.first_game, n)
    end = n if a.games is None else min(n, first + a.games)
    if first >= end:
        print("doubles_live_replay: no game from %d (the set holds %d)" % (first, n), file=sys.stderr)
        return 2
    ctx = {"set": a.set, "ruleset": ruleset, "teams": teams, "player": a.player, "seed": a.seed, "strip": a.strip_colour}
    step = max(1, (end - first + 4 * a.workers - 1) // (4 * a.workers))
    chunks = [(ctx, x, min(end, x + step), t0 + a.max_seconds) for x in range(first, end, step)]
    total: Counter = Counter()
    done: List[int] = []
    with ProcessPoolExecutor(max_workers=max(1, a.workers)) as ex:
        for c, d in ex.map(run_chunk, chunks):
            total.update(c)
            done.extend(d)
    done.sort()
    in_row = 0
    while in_row < len(done) and done[in_row] == first + in_row:
        in_row += 1
    print("REPLAY (wheel) source set <set>: games %d to %d of %d; player %s; %s" % (first, end - 1, n, a.player, "colour letters taken off" if a.strip_colour else "colour letters kept"))
    for k in COUNTED:
        print("REPLAY %s %d" % (k, total[k]))
    bad = 0
    for k in MUST_BE_0:
        print("REPLAY %s %d (must be 0)" % (k, total[k]))
        bad += total[k]
    whole = first == 0 and end == n
    got = {k: total["%s requests" % k] for k in MIN}
    met = all(got[k] >= MIN[k] for k in MIN)
    print("REPLAY minimum of a whole run: turn %d end-of-turn %d mid-turn %d: %d %d %d: %s" % (
        MIN["turn"], MIN["end_of_turn"], MIN["mid_turn"], got["turn"], got["end_of_turn"], got["mid_turn"],
        "met" if met else ("below" if whole else "below (a part: the parts add up)")))
    if whole and not met:
        bad += 1
    print("REPLAY failures %d (must be 0)" % bad)
    print("time %.2f s" % (time.time() - t0))
    if in_row < end - first:
        print("STOPPED after %d games, next game index %d: not a pass" % (in_row, first + in_row))
        return 2
    print("PASS" if bad == 0 else "FAIL")
    return 0 if bad == 0 else 1


if __name__ == "__main__":
    sys.exit(main())
