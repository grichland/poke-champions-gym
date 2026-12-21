"""Tuning harness for `lookahead` with a scorer: head-to-head games in simulation between lookahead option
strings that share one scorer (by default the live-play client's network), so `depth`, `blend`, `rootkeep`,
`keeptheirs`, `mass`, `keepours`, `worlds`, `budget_ms` and the rest become measured choices.

Each comparison A vs B plays team pairs drawn from a pool (`--teams`: the shipped pool, `pcsa` for the
live-play client's pool, or a path), every
pair twice: game 0 A in seat 0 with team X against B in seat 1 with team Y, game 1 the seats and teams swapped
(B seat 0 with X, A seat 1 with Y), both with the same battle seed, so team and seat luck cancel. Pairs and seeds
come from `--seed` alone: every config of a sweep plays the same pairs. One JSON line per game is appended to
`--out`; a rerun skips the games already there (resumable). The summary gives A's score (wins + ties/2) with a 95%
interval over the mirrored pairs, the mean decision time per side, decisions past the budget and past the scaled
live timeout (budget x 12/9, as the live-play client's 12 s for 9000 ms), the scorer's fallbacks, the depth
reached and the
budget's cuts (notes.search).

Configs ("specs"):
  pcsa                 the live-play client's player (config/agent.yaml), its budget_ms and preview settings replaced by the
                       harness's (below)
  pcsa+K=V,K=V         the same with options changed or added (pcsa+depth=2,blend=0.8)
  lookahead@...        any lookahead option string; with the scorer
  tower, plain         built-in tower; built-in lookahead without a scorer (plain "lookahead")
  builtin:NAME         any built-in player by name (no scorer)
Scorer specs without them get budget_ms=<budget>, previewplayouts=0 and previewms=<--previewms>: preview
playouts would dominate the time; a spec that names them keeps its own. Every scorer spec plays with threads=1
(a spec's own threads is replaced) and the workers run with CG_LOOKAHEAD_THREADS=1: players run side by side
must not build their positions on several threads each (contracts/SCORER.md 0.7, section 2.1 step 8).
Results at a small budget may not transfer to the live 9000 ms: `--budgets 300,800` plays the same comparison
at both to check on a few games.

Usage (the live-play client's interpreter, read-only, for torch; the champions_gym under test is this repo's
python/ build):
  PY=/c/path/to/client/.venv/Scripts/python.exe
  PYTHONPATH="python;C:/path/to/client/src" $PY bench/python/tune_lookahead.py compare \\
      --a pcsa+depth=2 --b pcsa --b tower --pairs 20 --budgets 500 --out bench/results/x.jsonl
  ... sweep --grid "blend=0.2,0.5,0.8;depth=2,3" --baseline pcsa --anchors --pairs 50 --budgets 500 --out ...
  ... summary --out bench/results/x.jsonl
Defaults are gentle (2 workers x 1 torch thread, below-normal priority): the live-play client may be playing on
the same machine.
"""

from __future__ import annotations

import argparse
import itertools
import json
import math
import os
import random
import sys
import time
import traceback
from collections import Counter, defaultdict
from typing import Any, Dict, Iterable, List, Optional, Tuple

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(os.path.dirname(HERE))
PYDIR = os.path.join(REPO, "python")
if PYDIR not in sys.path:
    sys.path.insert(0, PYDIR)

DEFAULT_PCSA = os.environ.get("PCSA_ROOT", "")
PCSA_CHECKPOINT = "assets/models/league-trained-00400.pt"
PCSA_BUILDS = "assets/sets/lookahead_builds.json"
PCSA_BRINGS = "assets/sets/lookahead_brings.json"
PCSA_TEAMS = "network/trainer/data/teams.json"
#: the live-play client's player, its config/agent.yaml cg.player
PCSA_LIVE = "lookahead@depth=3,worlds=24,blend=0.5,rules=1,onemega=1,unseen=1,budget_ms=9000,previewdraws=3,previewplayouts=1,previewms=25000"
#: the live-play client's cg.timeout_s (12 s) over its budget_ms (9000): a decision past budget x this would
#: have timed out live
LIVE_TIMEOUT_RATIO = 12.0 / 9.0
#: the options the harness sets on scorer specs that do not name them
HARNESS_KEYS = ("budget_ms", "previewplayouts", "previewms")
#: options the harness sets on every scorer spec, named or not: the worlds' positions built on the calling
#: thread alone (SCORER.md 0.7 `threads`; several workers each building on several threads would oversubscribe
#: the CPU and make the budget's prediction measure contention)
FORCED = {"threads": "1"}
WARNING = ("WARNING: these games use the CPU. If pcsa is playing live on this machine, running this slows pcsa's "
           "decisions (its 12 s timeout); keep --workers and --torch-threads low (default 2 x 1) or wait until it is done.")
SMALL_BUDGET_NOTE = ("Budgets here are far below the live 9000 ms: the depth reached and so the ranking of settings "
                     "may not transfer; check the leaders at a second, larger budget (--budgets 300,800).")


# Specs --------------------------------------------------------------------------------------------------------
def parse_opts(name: str) -> Tuple[str, Dict[str, str]]:
    """'lookahead@a=1,b=2' -> ('lookahead', {'a': '1', 'b': '2'}), order kept."""
    base, _, rest = name.partition("@")
    opts: Dict[str, str] = {}
    for part in filter(None, rest.split(",")):
        k, eq, v = part.partition("=")
        if not eq:
            raise ValueError("option %r in %r: need key=value" % (part, name))
        opts[k.strip()] = v.strip()
    return base, opts


def fmt_opts(base: str, opts: Dict[str, str]) -> str:
    return base + ("@" + ",".join("%s=%s" % kv for kv in opts.items()) if opts else "")


def resolve(spec: str, budget: int, previewms: int, files: Optional[Dict[str, str]] = None) -> Dict[str, str]:
    """A spec as {'kind': 'scorer'|'builtin', 'name': the option string played, 'spec': as given}."""
    s = spec.strip()
    if s in ("tower", "plain") or s.startswith("builtin:"):
        name = {"tower": "tower", "plain": "lookahead"}.get(s, s[len("builtin:"):])
        return {"kind": "builtin", "name": name, "spec": s}
    if s == "pcsa" or s.startswith("pcsa+"):
        base, opts = parse_opts(PCSA_LIVE)
        for k in HARNESS_KEYS:
            opts.pop(k)
        _, extra = parse_opts("x@" + s[5:]) if s.startswith("pcsa+") else ("", {})
        opts.update(extra)
    elif s.startswith("lookahead"):
        base, opts = parse_opts(s)
        if base != "lookahead":
            raise ValueError("spec %r: a scorer spec is lookahead@..." % s)
    else:
        raise ValueError("spec %r: pcsa, pcsa+K=V,..., lookahead@..., tower, plain or builtin:NAME" % s)
    opts.setdefault("budget_ms", str(int(budget)))
    opts.setdefault("previewplayouts", "0")
    opts.setdefault("previewms", str(int(previewms)))
    for k, path in (files or {}).items():
        opts.setdefault(k, path)
    opts.update(FORCED)
    return {"kind": "scorer", "name": fmt_opts(base, opts), "spec": s}


def parse_grid(grid: str) -> List[Dict[str, str]]:
    """'blend=0.2,0.5;depth=2,3' -> the product as option dicts (first key varies slowest)."""
    keys, values = [], []
    for part in filter(None, (p.strip() for p in grid.split(";"))):
        k, eq, vs = part.partition("=")
        if not eq or not vs:
            raise ValueError("grid part %r: need key=v1,v2" % part)
        keys.append(k.strip())
        values.append([v.strip() for v in vs.split(",") if v.strip()])
    return [dict(zip(keys, combo)) for combo in itertools.product(*values)]


def grid_specs(grid: str, baseline: str) -> List[str]:
    """Each grid point as 'pcsa+...' over the baseline's options; points equal to the baseline are dropped."""
    _, base_opts = parse_opts(resolve(baseline, 0, 0)["name"]) if baseline != "pcsa" else (None, {})
    out = []
    for point in parse_grid(grid):
        if baseline == "pcsa":
            live = dict(parse_opts(PCSA_LIVE)[1])
            if all(live.get(k) == v for k, v in point.items()):
                continue
            out.append("pcsa+" + ",".join("%s=%s" % kv for kv in point.items()))
        else:
            if all(base_opts.get(k) == v for k, v in point.items()):
                continue
            o = dict(base_opts)
            o.update(point)
            for k in HARNESS_KEYS:
                o.pop(k, None)
            out.append(fmt_opts("lookahead", o))
    return out


# Jobs ---------------------------------------------------------------------------------------------------------
def draw_pairs(accepted: List[int], n: int, seed: int) -> List[Tuple[int, int]]:
    """n team pairs (file indices, two different teams), from the seed alone."""
    out = []
    for i in range(n):
        rng = random.Random(seed * 1_000_003 + i)
        x, y = rng.sample(accepted, 2)
        out.append((x, y))
    return out


def game_seed(seed: int, pair: int) -> int:
    from champions_gym import mix_seed

    return int(mix_seed(int(seed), 7_000 + int(pair)))


def make_jobs(matchups: List[Tuple[Dict[str, str], Dict[str, str], int]], pairs: List[Tuple[int, int]], seed: int, run_id: str) -> List[Dict[str, Any]]:
    """One job per (pair, matchup, mirror), pair-major so a run stopped early leaves every matchup with about as
    many games. Mirror 0: A seat 0 team X, B seat 1 team Y; mirror 1: B seat 0 team X, A seat 1 team Y."""
    jobs, seen = [], set()
    for i, (x, y) in enumerate(pairs):
        gs = game_seed(seed, i)
        for a, b, budget in matchups:
            for m in (0, 1):
                key = "%s|%s|%s|%d|%d" % (run_id, a["name"], b["name"], i, m)
                if key in seen:
                    continue
                seen.add(key)
                jobs.append({"key": key, "a": a, "b": b, "budget": budget, "pair": i, "mirror": m,
                             "team_x": x, "team_y": y, "seed": gs, "a_seat": m})
    return jobs


def load_records(path: str) -> List[Dict[str, Any]]:
    out = []
    if not os.path.exists(path):
        return out
    with open(path, encoding="utf-8") as f:
        for line in f:
            line = line.strip()
            if not line:
                continue
            try:
                out.append(json.loads(line))
            except ValueError:
                pass  # a line cut by a killed run: that game is played again
    return out


def done_keys(records: Iterable[Dict[str, Any]]) -> set:
    """Keys of games finished without an error (a game that failed is played again)."""
    return {r["key"] for r in records if r.get("kind") == "game" and not r.get("error")}


# Summary ------------------------------------------------------------------------------------------------------
def a_score(winner: int, a_seat: int) -> float:
    """A's score from the winning seat: 1 a win, 0 a loss, 0.5 a tie or a truncated game (winner -1)."""
    if winner < 0:
        return 0.5
    return 1.0 if winner == a_seat else 0.0


def wilson(k: float, n: int, z: float = 1.96) -> Tuple[float, float]:
    if n <= 0:
        return (float("nan"), float("nan"))
    p = k / n
    d = 1 + z * z / n
    c = (p + z * z / (2 * n)) / d
    h = z * math.sqrt(p * (1 - p) / n + z * z / (4 * n * n)) / d
    return (c - h, c + h)


def score_stats(records: List[Dict[str, Any]], z: float = 1.96) -> Dict[str, Any]:
    """A's score over `records` (one matchup): games, mean, a 95% interval over the mirrored pairs (each pair's
    mean score a unit, normal approximation; an unfinished pair counts as a unit of its one game), and Wilson's
    on the games as if independent."""
    units: Dict[int, List[float]] = defaultdict(list)
    for r in records:
        units[r["pair"]].append(r["score_a"])
    games = sum(len(v) for v in units.values())
    if not games:
        return {"games": 0, "pairs": 0, "score": float("nan"), "ci": [float("nan")] * 2, "wilson": [float("nan")] * 2, "pair_sd": float("nan")}
    total = sum(sum(v) for v in units.values())
    means = [sum(v) / len(v) for v in units.values()]
    n = len(means)
    mean = total / games
    if n >= 2:
        mu = sum(means) / n
        sd = math.sqrt(sum((m - mu) ** 2 for m in means) / (n - 1))
        half = z * sd / math.sqrt(n)
        ci = [max(0.0, mean - half), min(1.0, mean + half)]
    else:
        sd, ci = float("nan"), [float("nan"), float("nan")]
    return {"games": games, "pairs": n, "score": mean, "ci": ci, "wilson": list(wilson(total, games, z)), "pair_sd": sd,
            "wins": sum(1 for r in records if r["score_a"] == 1.0), "losses": sum(1 for r in records if r["score_a"] == 0.0),
            "ties": sum(1 for r in records if r["score_a"] == 0.5)}


def side_stats(records: List[Dict[str, Any]], side: str) -> Dict[str, Any]:
    """A side's ('a' or 'b') decision costs and search notes over `records`."""
    dec = sum(r[side]["decisions"] for r in records)
    ms = sum(r[side]["ms"] for r in records)
    depth, cuts, answered = Counter(), Counter(), Counter()
    for r in records:
        depth.update(r[side].get("depth", {}))
        cuts.update(r[side].get("cut", {}))
        answered.update(r[side].get("answered_by", {}))
    searched = sum(depth.values())
    return {
        "decisions": dec,
        "ms_per_decision": ms / dec if dec else float("nan"),
        "ms_max": max((r[side]["ms_max"] for r in records), default=float("nan")),
        "over_budget": sum(r[side]["over_budget"] for r in records),
        "late": sum(r[side]["late"] for r in records),
        "fallback": sum(r[side]["fallback"] for r in records),
        "preview_ms": sum(r[side]["preview_ms"] for r in records) / max(len(records), 1),
        "depth_mean": sum(int(k) * v for k, v in depth.items()) / searched if searched else None,
        "depth": dict(sorted(depth.items())),
        "cut_share": sum(v for k, v in cuts.items() if k != "none") / searched if searched else None,
        "cut": dict(cuts),
        "answered_by": dict(answered),
    }


def summarize(records: List[Dict[str, Any]]) -> List[Dict[str, Any]]:
    """One row per matchup (A name, B name), finished games only, in first-seen order."""
    groups: Dict[Tuple[str, str], List[Dict[str, Any]]] = {}
    for r in records:
        if r.get("kind") != "game" or r.get("error"):
            continue
        groups.setdefault((r["a"]["name"], r["b"]["name"]), []).append(r)
    rows = []
    for (a, b), rs in groups.items():
        rows.append({"a": a, "b": b, "a_spec": rs[0]["a"]["spec"], "b_spec": rs[0]["b"]["spec"], "budget": rs[0]["budget"],
                     **score_stats(rs), "turns": sum(r["turns"] for r in rs) / len(rs),
                     "wall_s": sum(r["wall_s"] for r in rs) / len(rs), "truncated": sum(r["truncated"] for r in rs),
                     "side_a": side_stats(rs, "a"), "side_b": side_stats(rs, "b")})
    return rows


def _pct(x: Optional[float]) -> str:
    return "-" if x is None or x != x else "%.1f" % (100 * x)


def _num(x: Optional[float], f: str = "%.0f") -> str:
    return "-" if x is None or x != x else f % x


def summary_table(rows: List[Dict[str, Any]]) -> str:
    head = ("| A | B | budget | games (pairs) | A score % | 95% CI (pairs) | Wilson | A ms/dec | B ms/dec | A max ms | "
            "A late | A fallback | A depth | A cut % | turns | s/game |")
    lines = [head, "|" + "---|" * (head.count("|") - 1)]
    for r in rows:
        sa, sb = r["side_a"], r["side_b"]
        lines.append("| %s | %s | %s | %d (%d) | %s | %s-%s | %s-%s | %s | %s | %s | %d | %d | %s | %s | %.1f | %.1f |" % (
            r["a_spec"], r["b_spec"], r["budget"], r["games"], r["pairs"], _pct(r["score"]), _pct(r["ci"][0]), _pct(r["ci"][1]),
            _pct(r["wilson"][0]), _pct(r["wilson"][1]), _num(sa["ms_per_decision"]), _num(sb["ms_per_decision"]),
            _num(sa["ms_max"]), sa["late"], sa["fallback"], _num(sa["depth_mean"], "%.2f"), _pct(sa["cut_share"]),
            r["turns"], r["wall_s"]))
    lines.append("")
    lines.append("Option strings played:")
    for r in rows:
        lines.append("- %s: `%s` vs %s: `%s`" % (r["a_spec"], r["a"], r["b_spec"], r["b"]))
    lines.append("")
    lines.append("late: decisions past budget x 12/9 (a live timeout at that scale). depth: mean depth reached over searched "
                 "decisions; cut %: searched decisions the budget pruned or dropped a level of. " + SMALL_BUDGET_NOTE)
    return "\n".join(lines)


# Workers ------------------------------------------------------------------------------------------------------
_CTX: Dict[str, Any] = {}
_SCORED: Dict[Tuple[str, str], Any] = {}


def _below_normal() -> None:
    if os.name == "nt":
        try:
            import ctypes

            k = ctypes.windll.kernel32
            k.SetPriorityClass(k.GetCurrentProcess(), 0x4000)  # BELOW_NORMAL_PRIORITY_CLASS
        except Exception:
            pass
    else:
        try:
            os.nice(5)
        except OSError:
            pass


def init_worker(ctx: Dict[str, Any]) -> None:
    _CTX.clear()
    _CTX.update(ctx)
    for p in reversed(ctx.get("sys_path", [])):
        if p not in sys.path:
            sys.path.insert(0, p)
    if ctx.get("below_normal"):
        _below_normal()


class Side:
    """One seat's player in one game and what its decisions cost."""

    def __init__(self, label: str, res: Dict[str, str], seat: int, seed: int, budget: int):
        from champions_gym.player import BuiltinPlayer

        self.label, self.res, self.seat = label, res, seat
        self.scored = res["kind"] == "scorer"
        if self.scored:
            k = (res["name"], label)  # A and B never share a player, even when they are the same config
            if k not in _SCORED:
                from champions_gym.scorer import ScorerPlayer

                _SCORED[k] = ScorerPlayer(res["name"], scorer=_CTX["scorer"], scorer_args=_CTX["scorer_args"], seed=_CTX["player_seed"])
            self.player = _SCORED[k]
            self.player.new_battle()
            st = self.player.status()
            self.base = (st["fallback"], st["scorer_errors"])
            _, opts = parse_opts(res["name"])
            self.budget = int(opts.get("budget_ms", budget))
        else:
            self.player = BuiltinPlayer(res["name"], seed)
            self.budget = 0
        self.ms: List[float] = []
        self.depth, self.cut, self.answered = Counter(), Counter(), Counter()
        self.preview_ms = 0.0
        self.previews = 0

    def picker(self) -> Any:
        if not self.scored:
            return self.res["name"]  # answered in Rust

        def pick(battle: Any) -> List[int]:
            self.previews += 1
            if self.previews > 1:  # the environment's next game after ours ended: not played
                return [0, 1, 2]
            t = time.perf_counter()
            out = self.player.teampreview(battle)
            self.preview_ms += 1000 * (time.perf_counter() - t)
            return out

        return pick

    def decide(self, battle: Any) -> int:
        t = time.perf_counter()
        a = self.player.action_for(battle)
        self.ms.append(1000 * (time.perf_counter() - t))
        if self.scored:
            n = self.player.search_notes() or {}
            how = n.get("answered_by") or "?"
            self.answered[how] += 1
            if how == "scorer":
                d = n.get("depth_reached", n.get("depth"))
                self.depth[str(d)] += 1
                cut = (n.get("budget") or {}).get("cut")
                self.cut[cut or "none"] += 1
        return a

    def record(self) -> Dict[str, Any]:
        late_ms = self.budget * LIVE_TIMEOUT_RATIO if self.budget else float("inf")
        out = {"decisions": len(self.ms), "ms": round(sum(self.ms), 1), "ms_max": round(max(self.ms, default=0.0), 1),
               "over_budget": sum(m > self.budget for m in self.ms) if self.budget else 0,
               "late": sum(m > late_ms for m in self.ms), "preview_ms": round(self.preview_ms, 1),
               "depth": dict(self.depth), "cut": dict(self.cut), "answered_by": dict(self.answered), "fallback": 0, "errors": []}
        if self.scored:
            st = self.player.status()
            out["fallback"] = st["fallback"] - self.base[0]
            out["scorer_errors"] = st["scorer_errors"] - self.base[1]
            if out["fallback"]:
                out["errors"] = [e[:200] for e in self.player.errors[-3:]]
            self.player.battle_end()
        out["outside_mask"] = getattr(self.player, "outside_mask", 0)
        return out


def play_one(job: Dict[str, Any]) -> Dict[str, Any]:
    """One game of `job`; never raises (an error is recorded and the game is played again on a rerun)."""
    import champions_gym as cg

    t0 = time.perf_counter()
    rec: Dict[str, Any] = {"kind": "game", **{k: job[k] for k in ("key", "a", "b", "budget", "pair", "mirror", "team_x", "team_y", "seed", "a_seat")}}
    try:
        a_seat = job["a_seat"]
        res = {a_seat: ("a", job["a"]), 1 - a_seat: ("b", job["b"])}
        sides = {s: Side(res[s][0], res[s][1], s, int(cg.mix_seed(job["seed"], 100 + s)), job["budget"]) for s in (0, 1)}
        n = _CTX["file_count"]
        wx, wy = [0.0] * n, [0.0] * n
        wx[job["team_x"]], wy[job["team_y"]] = 1.0, 1.0
        env = cg.BatchEnv(_CTX["teams"], 1, job["seed"], max_steps=_CTX["max_steps"], team_weights=(wx, wy), agent_seat=0,
                          picker=(sides[0].picker(), sides[1].picker()))
        ids = [int(i) for i in env.team_ids()[0]]
        fidx = env.team_file_index
        rec["teams_check"] = [fidx[ids[0]] == job["team_x"], fidx[ids[1]] == job["team_y"]]
        while True:
            seat, _, _ = env.observe()
            s = int(seat[0])
            a = sides[s].decide(env.battle(0))
            env.act([a])
            r = env.results()
            if r.done[0]:
                winner, turns, trunc = int(r.winner[0]), int(r.turns[0]), bool(r.truncated[0])
                break
        rec.update({"winner": winner, "turns": turns, "truncated": trunc, "score_a": a_score(winner, a_seat),
                    "a_stats": sides[a_seat].record(), "b_stats": sides[1 - a_seat].record()})
    except Exception as e:  # recorded, not raised: one bad game must not stop a long run
        rec["error"] = "%s: %s" % (type(e).__name__, e)
        rec["traceback"] = traceback.format_exc()[-2000:]
    rec["wall_s"] = round(time.perf_counter() - t0, 2)
    rec["pid"] = os.getpid()
    return rec


def _flat(rec: Dict[str, Any]) -> Dict[str, Any]:
    """A stored record as the summary reads it: the sides' stats under 'a' and 'b' beside the spec."""
    if "a_stats" in rec:
        rec = dict(rec)
        rec["a"] = {**rec["a"], **rec["a_stats"]}
        rec["b"] = {**rec["b"], **rec["b_stats"]}
    return rec


# Main ---------------------------------------------------------------------------------------------------------
def scorer_config(args: argparse.Namespace) -> Tuple[str, Dict[str, Any], str]:
    """(scorer path, its args, an id for the run key that ignores threads and device)."""
    if args.scorer == "material":
        return "champions_gym.scorer:Material", {"history": args.history}, "material"
    if args.scorer == "pcsa":
        ck = args.checkpoint or os.path.join(args.pcsa, PCSA_CHECKPOINT)
        ck = os.path.abspath(ck).replace("\\", "/")
        sargs = {"checkpoint": ck, "device": "cpu", "threads": args.torch_threads, "history": args.history}
        return "pcsa.network.scorer:Scorer", sargs, "pcsa:" + os.path.basename(ck)
    sargs = json.loads(args.scorer_args or "{}")
    return args.scorer, sargs, args.scorer + ":" + json.dumps(sargs, sort_keys=True)


def teams_path(args: argparse.Namespace) -> Optional[str]:
    if args.teams in (None, "", "shipped"):
        return None
    if args.teams == "pcsa":
        return os.path.join(args.pcsa, PCSA_TEAMS).replace("\\", "/")
    return os.path.abspath(args.teams)


def build_matchups(args: argparse.Namespace, budgets: List[int], files: Optional[Dict[str, str]]) -> List[Tuple[Dict[str, str], Dict[str, str], int]]:
    if args.mode == "compare":
        pairs = [(args.a, b) for b in args.b]
        if args.anchors:
            pairs += [(args.a, "tower"), (args.a, "plain")]
    else:
        pairs = [(s, args.baseline) for s in grid_specs(args.grid, args.baseline)]
        pairs += [(s, args.baseline) for s in (args.config or [])]
        if args.anchors:
            pairs += [(args.baseline, "tower"), (args.baseline, "plain")]
    out, seen = [], set()
    for budget in budgets:
        for a, b in pairs:
            ra, rb = resolve(a, budget, args.previewms, files), resolve(b, budget, args.previewms, files)
            if (ra["name"], rb["name"]) not in seen:
                seen.add((ra["name"], rb["name"]))
                out.append((ra, rb, budget))
    return out


def write_summary(records: List[Dict[str, Any]], out: str, header: str = "") -> str:
    rows = summarize([_flat(r) for r in records])
    text = summary_table(rows)
    with open(out + ".summary.md", "w", encoding="utf-8") as f:
        f.write(header + text + "\n")
    with open(out + ".summary.json", "w", encoding="utf-8") as f:
        json.dump(rows, f, indent=1)
    return text


def main(argv: Optional[List[str]] = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("mode", choices=("compare", "sweep", "summary"))
    ap.add_argument("--a", default="pcsa", help="compare: config A (a spec)")
    ap.add_argument("--b", action="append", help="compare: config B, repeatable (default pcsa)")
    ap.add_argument("--grid", default="", help="sweep: 'key=v1,v2;key=v1,v2', each point over the baseline")
    ap.add_argument("--config", action="append", help="sweep: an extra spec against the baseline, repeatable")
    ap.add_argument("--baseline", default="pcsa", help="sweep: the config every point plays (default pcsa at the harness budget)")
    ap.add_argument("--anchors", action="store_true", help="also A (sweep: the baseline) vs tower and vs plain lookahead")
    ap.add_argument("--pairs", type=int, default=10, help="team pairs per matchup; each is played twice (mirrored)")
    ap.add_argument("--budgets", default="500", help="budget_ms for scorer specs; a list (300,800) plays each matchup at each")
    ap.add_argument("--previewms", type=int, default=1500, help="previewms for scorer specs that do not name one")
    ap.add_argument("--teams", default="shipped", help="shipped (CG's pool), pcsa (pcsa's network/trainer/data/teams.json) or a teams.json path")
    ap.add_argument("--pcsa-files", action="store_true", help="give scorer specs pcsa's builds= and brings= files (live's world model)")
    ap.add_argument("--scorer", default="pcsa", help="pcsa (its network), material (CG's toy, no torch) or module:attr")
    ap.add_argument("--scorer-args", default="", help="JSON args for a module:attr scorer")
    ap.add_argument("--checkpoint", default="", help="pcsa checkpoint (default pcsa's live one)")
    ap.add_argument("--history", type=int, default=15)
    ap.add_argument("--pcsa", default=DEFAULT_PCSA, help="pcsa's repo root (read only; default $PCSA_ROOT)")
    ap.add_argument("--workers", type=int, default=2, help="processes, each with its own scorer (0: in this process)")
    ap.add_argument("--torch-threads", type=int, default=1, help="torch threads per worker")
    ap.add_argument("--normal-priority", action="store_true", help="run workers at normal priority (default below normal)")
    ap.add_argument("--seed", type=int, default=20261205)
    ap.add_argument("--max-steps", type=int, default=1000)
    ap.add_argument("--limit", type=int, default=0, help="play at most this many new games, then stop (0: all)")
    ap.add_argument("--out", required=True, help="JSONL of games (appended; finished games are skipped on a rerun)")
    args = ap.parse_args(argv)

    if args.mode == "summary":
        recs = load_records(args.out)
        print(write_summary(recs, args.out))
        return 0
    if args.mode == "sweep" and not (args.grid or args.config):
        ap.error("sweep needs --grid or --config")
    if not args.pcsa and (args.scorer == "pcsa" or args.pcsa_files or args.teams == "pcsa"):
        ap.error("pcsa's root is needed: pass --pcsa or set PCSA_ROOT")
    args.b = args.b or ["pcsa"]
    print(WARNING, flush=True)

    os.environ.setdefault("OMP_NUM_THREADS", str(args.torch_threads))
    os.environ.setdefault("MKL_NUM_THREADS", str(args.torch_threads))
    # every lookahead in this process and its workers (spawned: they inherit it) builds on one thread, the
    # built-in anchors too; scorer specs also name threads=1 (FORCED)
    os.environ["CG_LOOKAHEAD_THREADS"] = "1"
    pcsa_src = os.path.join(args.pcsa, "src")
    sys_path = [PYDIR] + ([pcsa_src] if args.scorer == "pcsa" else [])
    for p in reversed(sys_path):
        if p not in sys.path:
            sys.path.insert(0, p)
    import champions_gym as cg

    where = os.path.dirname(os.path.abspath(cg.__file__))
    if os.path.normcase(where) != os.path.normcase(os.path.join(PYDIR, "champions_gym")):
        print("WARNING: champions_gym comes from %s, not this repo's python/" % where, flush=True)
    budgets = [int(b) for b in str(args.budgets).split(",") if b.strip()]
    files = None
    if args.pcsa_files:
        files = {"builds": os.path.join(args.pcsa, PCSA_BUILDS).replace("\\", "/"), "brings": os.path.join(args.pcsa, PCSA_BRINGS).replace("\\", "/")}
    matchups = build_matchups(args, budgets, files)
    teams = teams_path(args)
    probe = cg.BatchEnv(teams, 1, 0)
    accepted, file_count = list(probe.team_file_index), probe.team_file_count
    del probe
    scorer, sargs, scorer_id = scorer_config(args)
    run_id = "s%d-%s-%s%s" % (args.seed, os.path.basename(teams or "shipped"), scorer_id, "" if args.max_steps == 1000 else "-m%d" % args.max_steps)
    pairs = draw_pairs(accepted, args.pairs, args.seed)
    jobs = make_jobs(matchups, pairs, args.seed, run_id)
    records = load_records(args.out)
    done = done_keys(records)
    todo = [j for j in jobs if j["key"] not in done]
    if args.limit:
        todo = todo[: args.limit]
    print("champions_gym %s from %s; teams %s (%d accepted); scorer %s %s" % (cg.__version__, where, teams or "shipped pool", len(accepted), scorer, json.dumps(sargs)), flush=True)
    print("%d matchups x %d pairs x 2 mirrors = %d games; %d already in %s; playing %d with %d workers x %d torch threads" % (
        len(matchups), len(pairs), len(jobs), len(jobs) - len([j for j in jobs if j["key"] not in done]), args.out, len(todo), args.workers, args.torch_threads), flush=True)
    for a, b, budget in matchups:
        print("  [%d ms] %s  vs  %s" % (budget, a["name"], b["name"]), flush=True)
    print(SMALL_BUDGET_NOTE, flush=True)

    ctx = {"teams": teams, "file_count": file_count, "max_steps": args.max_steps, "scorer": scorer, "scorer_args": sargs,
           "player_seed": args.seed, "sys_path": sys_path, "below_normal": not args.normal_priority}
    os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
    if os.path.exists(args.out) and os.path.getsize(args.out):
        with open(args.out, "rb+") as f:  # a line cut by a killed run is ended, so the next record starts clean
            f.seek(-1, os.SEEK_END)
            if f.read(1) != b"\n":
                f.write(b"\n")
    t0 = time.perf_counter()
    played = 0

    def take(rec: Dict[str, Any]) -> None:
        nonlocal played
        played += 1
        with open(args.out, "a", encoding="utf-8") as f:
            f.write(json.dumps(rec) + "\n")
        if rec.get("error"):
            print("[%d/%d] %s ERROR %s" % (played, len(todo), rec["key"], rec["error"]), flush=True)
            return
        sa, sb = rec["a_stats"], rec["b_stats"]
        print("[%d/%d] pair %d mirror %d  %s vs %s  A %s  turns %d  %.1f s  A %d dec %.0f ms/dec (max %.0f)  B %d dec %.0f ms/dec  elapsed %.0f s" % (
            played, len(todo), rec["pair"], rec["mirror"], rec["a"]["spec"], rec["b"]["spec"], {1.0: "won", 0.0: "lost", 0.5: "tie"}[rec["score_a"]],
            rec["turns"], rec["wall_s"], sa["decisions"], sa["ms"] / max(sa["decisions"], 1), sa["ms_max"], sb["decisions"],
            sb["ms"] / max(sb["decisions"], 1), time.perf_counter() - t0), flush=True)

    if args.workers <= 0:
        init_worker(ctx)
        for j in todo:
            take(play_one(j))
    elif todo:
        import multiprocessing as mp

        with mp.get_context("spawn").Pool(args.workers, init_worker, (ctx,)) as pool:
            for rec in pool.imap_unordered(play_one, todo, chunksize=1):
                take(rec)
    wall = time.perf_counter() - t0
    print("played %d games in %.0f s" % (played, wall), flush=True)
    header = "Run %s, %d workers x %d torch threads. %s\n\n" % (run_id, args.workers, args.torch_threads, time.strftime("%Y-%m-%d %H:%M"))
    print(write_summary(load_records(args.out), args.out, header), flush=True)
    return 0


if __name__ == "__main__":
    sys.exit(main())
