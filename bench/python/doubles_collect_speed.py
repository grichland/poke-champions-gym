"""Collection speed of the per-seat doubles mode through Python with no network, as a training collector would
step it: `new_doubles_open_obs(N)` once, then each step `observe_open(out=...)` of every game's pending seat, a
uniformly random legal pair per game drawn in numpy from `pair_mask` (the draw of the Rust tool
`doubles_collect_speed`: seeded by seed, game and step, so both tools play the same games), `act`, `results()`.
Counters are read once before and once after the counted part. numpy only.

Variants (`--variant`):
  observe  the loop above
  copy     also copies every array of the step into a second set of preallocated arrays, as a store would
  gather   as copy, and also a fancy-index copy of the asked games' rows of every array into new contiguous
           arrays, as the network's input would be

Usage: PYTHONPATH=python python bench/python/doubles_collect_speed.py [--games-in-flight 512] [--threads 8]
       [--seed 1] [--seconds 20] [--warmup 3] [--steps K [--warmup-steps K]] [--variant observe|copy|gather]
       [--teams PATH] [--ruleset NAME|PATH|none] [--max-steps 1000] [--table] [--out FILE]
       [--sweep [--max-minutes 9]]
One cell prints one `key=value` line (`--out` appends it); `--table` adds a markdown row. `--steps` stops after K
counted steps in place of `--seconds`, its warmup is `--warmup-steps` (default 0). `--sweep`: N 512 at threads 8
and 16 for the three variants, each row printed as it finishes; it stops before a cell that would pass
`--max-minutes` and ends with the finished rows as a table. Exit code 1 if a game had an engine problem, a draw
was illegal or a call failed.

Timing: each section boundary reads the clock once and the next section starts at that reading, so the sections
tile the loop by construction and their shares add up to one; this is no check that the split is right.
`seconds` is a separate clock reading taken after the loop ends, so `share_outside` holds only what falls after
the last section (the loop exit, a failed call). The draw runs serially in numpy at every thread count: `us_draw`
is the tool's own cost, not the environment's.
A `CGError` while building the games, in the warmup or in the counted part is recorded as `error=` in the row.
"""

import argparse
import ctypes
import os
import sys
import time

import numpy as np

import champions_gym as cg

# Size of a game's pair mask: 45 actions for each of the two active slots.
PAIRS = 45 * 45
SECTIONS = ("observe", "draw", "act", "results", "copy", "gather")
VARIANTS = ("observe", "copy", "gather")
M64 = (1 << 64) - 1


class _FT(ctypes.Structure):
    """A Windows FILETIME: a 64-bit count of 100 ns units in two 32-bit halves."""

    _fields_ = [("lo", ctypes.c_uint32), ("hi", ctypes.c_uint32)]

    def v(self):
        """The value as one integer."""
        return (self.hi << 32) | self.lo


def cpu():
    """Returns (machine busy time, machine total time, this process's CPU time) in 100 ns units.

    All three are cumulative counters summed over the cores; callers use differences. Windows only:
    other systems return zeros.
    """
    if os.name != "nt":
        return 0, 0, 0
    k32 = ctypes.windll.kernel32
    k32.GetCurrentProcess.restype = ctypes.c_void_p
    k32.GetProcessTimes.argtypes = [ctypes.c_void_p] + [ctypes.c_void_p] * 4
    i, k, u = _FT(), _FT(), _FT()
    k32.GetSystemTimes(ctypes.byref(i), ctypes.byref(k), ctypes.byref(u))
    c, e, pk, pu = _FT(), _FT(), _FT(), _FT()
    k32.GetProcessTimes(k32.GetCurrentProcess(), ctypes.byref(c), ctypes.byref(e), ctypes.byref(pk), ctypes.byref(pu))
    total = k.v() + u.v()
    return total - i.v(), total, pk.v() + pu.v()


def memory():
    """Returns this process's working set now and at its peak, in bytes (zeros when unavailable)."""
    if os.name == "nt":
        from ctypes import wintypes

        class PMC(ctypes.Structure):
            _fields_ = [("cb", wintypes.DWORD), ("faults", wintypes.DWORD), ("peak_ws", ctypes.c_size_t), ("ws", ctypes.c_size_t)] + [
                (k, ctypes.c_size_t) for k in ("peak_paged", "paged", "peak_nonpaged", "nonpaged", "pagefile", "peak_pagefile")
            ]

        m = PMC()
        m.cb = ctypes.sizeof(PMC)
        k = ctypes.WinDLL("kernel32")
        k.GetCurrentProcess.restype = wintypes.HANDLE
        k.K32GetProcessMemoryInfo.argtypes = [wintypes.HANDLE, ctypes.c_void_p, wintypes.DWORD]
        k.K32GetProcessMemoryInfo(k.GetCurrentProcess(), ctypes.byref(m), m.cb)
        return m.ws, m.peak_ws
    got = {}
    try:
        for line in open("/proc/self/status"):
            key, _, v = line.partition(":")
            if key in ("VmRSS", "VmHWM"):
                got[key] = int(v.split()[0]) * 1024
    except OSError:
        pass
    return got.get("VmRSS", 0), got.get("VmHWM", 0)


def load_now():
    """Returns the machine's busy share (0 to 1) over half a second, during which this process sleeps."""
    b0, a0, _ = cpu()
    time.sleep(0.5)
    b1, a1, _ = cpu()
    return (b1 - b0) / (a1 - a0) if a1 > a0 else 0.0


def splitmix_int(x):
    """splitmix64 of one integer, reduced to 64 bits."""
    z = (x + 0x9E3779B97F4A7C15) & M64
    z = ((z ^ (z >> 30)) * 0xBF58476D1CE4E5B9) & M64
    z = ((z ^ (z >> 27)) * 0x94D049BB133111EB) & M64
    return z ^ (z >> 31)


def splitmix(x):
    """splitmix64 of a uint64 array (wrapping arithmetic)."""
    z = x + np.uint64(0x9E3779B97F4A7C15)
    z = (z ^ (z >> np.uint64(30))) * np.uint64(0xBF58476D1CE4E5B9)
    z = (z ^ (z >> np.uint64(27))) * np.uint64(0x94D049BB133111EB)
    return z ^ (z >> np.uint64(31))


class Draw:
    """Draws one uniformly random legal pair per game from its pair mask.

    Game g at step s uses the hash splitmix(splitmix(splitmix(seed) ^ g) ^ s), the same as the Rust tool
    `doubles_collect_speed`, so both tools play the same games for one seed.
    """

    def __init__(self, n, seed):
        with np.errstate(over="ignore"):
            self.base = splitmix(np.uint64(splitmix_int(seed & M64)) ^ np.arange(n, dtype=np.uint64))
        self.acts = np.zeros(n, dtype=np.int64)
        self.rows = np.arange(n, dtype=np.int64) * PAIRS

    def __call__(self, pair_mask, step):
        """Returns the drawn pairs (int64[N], reused between calls) and the number of games with no
        legal pair, which get pair 0."""
        n = len(self.acts)
        nz = np.flatnonzero(pair_mask.reshape(n, PAIRS))  # flat indices of the legal pairs, game by game
        k = np.bincount(nz // PAIRS, minlength=n)
        with np.errstate(over="ignore"):
            h = splitmix(self.base ^ np.uint64(step))
        pick = ((h >> np.uint64(32)) * k.astype(np.uint64)) >> np.uint64(32)
        at = np.cumsum(k) - k + pick.astype(np.int64)
        empty = k == 0
        if len(nz):
            np.subtract(nz[np.minimum(at, len(nz) - 1)], self.rows, out=self.acts)
        self.acts[empty] = 0
        return self.acts, int(np.count_nonzero(empty))


def problems(c):
    """The total number of engine problems in an environment's counters."""
    return sum(v[0] for v in c["problems"].values())


def run_cell(a, n, threads, variant, stop=None):
    """Runs one cell (N games, a thread count, a variant) and returns its row as a dict.

    Returns None when `stop` (a `time.perf_counter` reading) is reached first. A `CGError` ends the cell
    and is recorded in the row's `error`.
    """
    row = {"n": n, "threads": threads, "variant": variant, "cpus": os.cpu_count(), "load_start": load_now(), "error": None}
    row.update(
        wall=0.0, steps=0, finished=0, games_counter=0, games_all=0, asked=0, seen=0, turns=0, truncated=0, unasked=0,
        problems=0, refusals=0, illegal=0, t=dict.fromkeys(SECTIONS, 0.0), bytes=0, ws=0, peak_ws=0, busy=0.0, mine=0.0,
    )  # fmt: skip
    kw = {} if a.ruleset is None else {"ruleset": None if a.ruleset == "none" else a.ruleset}
    step = 0
    illegal = 0
    try:
        env = cg.DoublesEnv(a.teams, games=n, seed=a.seed, threads=threads, max_steps=a.max_steps, per_seat=True, **kw)
        obs = cg.new_doubles_open_obs(n)
        store = cg.new_doubles_open_obs(n) if variant in ("copy", "gather") else None
        draw = Draw(n, a.seed)
        per_obs = sum(x[0].nbytes for x in obs)
        w0 = time.perf_counter()
        while (step < a.warmup_steps) if a.steps is not None else (time.perf_counter() - w0 < a.warmup):
            if stop is not None and time.perf_counter() >= stop:
                return None
            env.observe_open(out=obs, threads=threads)
            acts, bad = draw(obs.pair_mask, step)
            illegal += bad
            env.act(acts)
            step += 1
    except cg.CGError as e:
        row["error"] = str(e)
        row["illegal"] = illegal
        row["ws"], row["peak_ws"] = memory()
        return row
    c0 = env.counters()
    done0 = env.games_done
    b0, a0, p0 = cpu()
    t = dict.fromkeys(SECTIONS, 0.0)
    steps = seen = finished = turns = truncated = 0
    start = clock = time.perf_counter()
    try:
        while True:
            if a.steps is not None:
                if steps >= a.steps:
                    break
            elif clock - start >= a.seconds:
                break
            if stop is not None and clock >= stop:
                return None
            env.observe_open(out=obs, threads=threads)
            now = time.perf_counter()
            t["observe"] += now - clock
            clock = now
            seen += int(np.count_nonzero(obs.has_decision))
            acts, bad = draw(obs.pair_mask, step)
            illegal += bad
            now = time.perf_counter()
            t["draw"] += now - clock
            clock = now
            if store is not None:
                for src, dst in zip(obs, store):
                    np.copyto(dst, src)
                now = time.perf_counter()
                t["copy"] += now - clock
                clock = now
                if variant == "gather":
                    rows = np.flatnonzero(obs.has_decision)
                    gathered = [x[rows] for x in obs]
                    del gathered
                    now = time.perf_counter()
                    t["gather"] += now - clock
                    clock = now
            env.act(acts)
            now = time.perf_counter()
            t["act"] += now - clock
            clock = now
            r = env.results()
            done = r.done.view(np.bool_)
            k = int(np.count_nonzero(done))
            if k:
                finished += k
                turns += int(r.turns[done].sum())
                truncated += int(np.count_nonzero(r.truncated[done]))
            now = time.perf_counter()
            t["results"] += now - clock
            clock = now
            step += 1
            steps += 1
    except cg.CGError as e:
        row["error"] = str(e)
    wall = time.perf_counter() - start
    b1, a1, p1 = cpu()
    c1 = env.counters()
    ws, peak = memory()
    busy = (b1 - b0) / (a1 - a0) if a1 > a0 else 0.0
    mine = (p1 - p0) / (a1 - a0) if a1 > a0 else 0.0
    row.update(
        wall=wall, steps=steps, finished=finished, games_counter=env.games_done - done0, games_all=c1["games"] - c0["games"],
        asked=c1["asked"] - c0["asked"], seen=seen, turns=turns, truncated=truncated, unasked=c1["unasked"] - c0["unasked"],
        problems=problems(c1) - problems(c0), refusals=c1["refusals"] - c0["refusals"], illegal=illegal, t=t,
        bytes=per_obs * n * steps, ws=ws, peak_ws=peak, busy=busy, mine=mine,
    )  # fmt: skip
    return row


def ratio(x, y):
    """x / y, or 0.0 when y is not positive."""
    return x / y if y > 0 else 0.0


def line(r, seed):
    """A cell's row as one line of `key=value` fields. `us_*` are microseconds per asked decision and
    `share_*` are fractions of the counted wall time."""
    d = r["asked"]
    gps = ratio(r["finished"], r["wall"])
    f = [
        "tool=doubles_collect_speed_py", "variant=%s" % r["variant"], "n=%d" % r["n"], "threads=%d" % r["threads"], "seed=%d" % seed,
        "seconds=%.3f" % r["wall"], "steps=%d" % r["steps"], "games=%d" % r["finished"], "games_counter=%d" % r["games_counter"],
        "games_all=%d" % r["games_all"], "asked=%d" % d, "seen=%d" % r["seen"], "asked_per_game=%.2f" % ratio(d, r["finished"]),
        "decisions_per_s=%.0f" % ratio(d, r["wall"]), "games_per_s=%.1f" % gps, "s_per_9000_games=%.2f" % ratio(9000.0, gps),
        "turns_mean=%.2f" % ratio(r["turns"], r["finished"]), "truncated=%d" % r["truncated"], "unasked=%d" % r["unasked"],
        "problems=%d" % r["problems"], "refusals=%d" % r["refusals"], "illegal=%d" % r["illegal"],
    ]  # fmt: skip
    f += ["us_%s=%.3f" % (s, ratio(r["t"][s] * 1e6, d)) for s in SECTIONS]
    f += ["share_%s=%.4f" % (s, ratio(r["t"][s], r["wall"])) for s in SECTIONS]
    f += [
        "share_outside=%.4f" % max(0.0, ratio(r["wall"] - sum(r["t"].values()), r["wall"])),
        "bytes_per_step=%d" % (r["bytes"] // r["steps"] if r["steps"] else 0), "bytes_per_decision=%.0f" % ratio(r["bytes"], d),
        "ws_mb=%.1f" % (r["ws"] / 1048576), "peak_ws_mb=%.1f" % (r["peak_ws"] / 1048576), "cpus=%d" % r["cpus"],
        "load_start=%.3f" % r["load_start"], "cpu_busy=%.3f" % r["busy"], "cpu_this_process=%.3f" % r["mine"],
        "cpu_other_load=%.3f" % max(0.0, r["busy"] - r["mine"]),
    ]  # fmt: skip
    if r["error"]:
        f.append("error=%r" % r["error"])
    return " ".join(f)


HEADER = (
    "| variant | N | T | steps | games | asked | asked/game | decisions/s | games/s | s per 9,000 games | turns | truncated | unasked | problems "
    "| us observe | us draw | us act | us results | us copy | us gather | % observe | % draw | % act | % results | % copy | % gather "
    "| % outside | MB/step | bytes/decision | peak WS MB | cpus | load start |\n" + "|---" * 32 + "|"
)


def table_row(r):
    """A cell's row as one markdown table row under `HEADER`."""
    d = r["asked"]
    gps = ratio(r["finished"], r["wall"])
    cells = [r["variant"], r["n"], r["threads"], r["steps"], r["finished"], d, "%.2f" % ratio(d, r["finished"]), "%.0f" % ratio(d, r["wall"]),
             "%.1f" % gps, "%.2f" % ratio(9000.0, gps), "%.2f" % ratio(r["turns"], r["finished"]), r["truncated"], r["unasked"], r["problems"]]  # fmt: skip
    cells += ["%.2f" % ratio(r["t"][s] * 1e6, d) for s in SECTIONS]
    cells += ["%.1f" % (100 * ratio(r["t"][s], r["wall"])) for s in SECTIONS]
    cells += ["%.2f" % max(0.0, 100 * ratio(r["wall"] - sum(r["t"].values()), r["wall"])), "%.1f" % (ratio(r["bytes"], r["steps"]) / 1048576),
              "%.0f" % ratio(r["bytes"], d), "%.0f" % (r["peak_ws"] / 1048576), r["cpus"], "%.2f" % r["load_start"]]  # fmt: skip
    return "| " + " | ".join(str(c) for c in cells) + " |"


def bad(r):
    """True when the cell had an engine problem, an illegal draw or a failed call."""
    return r["problems"] > 0 or r["illegal"] > 0 or r["error"] is not None


def main(argv=None):
    """Runs one cell or the sweep and returns the exit code (1 when any cell is bad)."""
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0], formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--games-in-flight", type=int, default=512)
    ap.add_argument("--threads", type=int, default=8)
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--seconds", type=float, default=20.0)
    ap.add_argument("--warmup", type=float, default=3.0)
    ap.add_argument("--steps", type=int, default=None)
    ap.add_argument("--warmup-steps", type=int, default=0)
    ap.add_argument("--variant", choices=VARIANTS, default="observe")
    ap.add_argument("--teams", default=cg.DOUBLES_TEAMS)
    ap.add_argument("--ruleset", default=None, help="a ruleset name or file, or none (default: the environment's)")
    ap.add_argument("--max-steps", type=int, default=1000)
    ap.add_argument("--table", action="store_true")
    ap.add_argument("--out")
    ap.add_argument("--sweep", action="store_true")
    ap.add_argument("--max-minutes", type=float, default=9.0)
    a = ap.parse_args(argv)
    if a.games_in_flight < 1:
        ap.error("--games-in-flight: at least 1")

    def emit(r):
        """Prints a cell's line and appends it to `--out`."""
        s = line(r, a.seed)
        print(s, flush=True)
        if a.out:
            with open(a.out, "a", encoding="utf-8") as fh:
                fh.write(s + "\n")

    if not a.sweep:
        r = run_cell(a, a.games_in_flight, a.threads, a.variant)
        emit(r)
        if a.table:
            print(HEADER)
            print(table_row(r))
        return 1 if bad(r) else 0
    cells = [(512, t, v) for t in (8, 16) for v in VARIANTS]
    t0 = time.perf_counter()
    limit = a.max_minutes * 60
    stop = t0 + limit
    rows, failed, header = [], False, False
    for i, (n, t, v) in enumerate(cells):
        # Time a cell needs: half a second of load reading, the warmup and the counted part, plus a
        # margin of five seconds for building the games.
        need = 0.5 + a.warmup + a.seconds + 5.0
        if a.steps is None and time.perf_counter() - t0 + need > limit:
            print("stopped before cell %d of %d (--max-minutes %g)" % (i + 1, len(cells), a.max_minutes), flush=True)
            break
        r = run_cell(a, n, t, v, stop)
        if r is None:
            print("stopped inside cell %d of %d (--max-minutes %g); not counted" % (i + 1, len(cells), a.max_minutes), flush=True)
            break
        failed |= bad(r)
        emit(r)
        if a.table:
            if not header:
                print(HEADER)
                header = True
            print(table_row(r), flush=True)
        rows.append(r)
    print("finished %d of %d cells in %.0f s" % (len(rows), len(cells), time.perf_counter() - t0))
    print(HEADER)
    for r in rows:
        print(table_row(r))
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
