"""Tests of `DoublesEnv.snapshot` / `fork` / `restore`. Run with pytest, or as a plain script:
PYTHONPATH=python python python/tests/test_doubles_snapshot.py
They need no numpy."""

import hashlib
import os
import random
import sys

import champions_gym as cg

A = cg.DOUBLES_N_ACTIONS


def legal(env, g):
    return env.legal_actions(g)


def kind_of(env, g):
    """0 preview seat 0, 1 preview seat 1, 2 turn left, 3 turn right (the left already chose), 4 replace."""
    seat, kind, pos = env._e.pending()
    if kind[g] == 0:
        return seat[g]
    if kind[g] == 1:
        return 2 + pos[g]
    return 4


def look(env, g):
    """A hash of what game g shows: pending decision, mask, both views."""
    seat, kind, pos = env._e.pending()
    text = repr((seat[g], kind[g], pos[g], legal(env, g), env.view(g, 0), env.view(g, 1)))
    return hashlib.sha256(text.encode()).hexdigest()[:16]


def result(env, g):
    r = env.results()
    return (r.done[g], r.winner[g], r.turns[g], r.truncated[g], r.stop[g])


def saves_and_traces(games, seed):
    """One snapshot per game at the kind g % 5, then the source plays on with random legal actions; returns
    the snapshots, the actions each game took after its snapshot and what it showed."""
    env = cg.DoublesEnv(games=games, seed=seed, threads=2, max_steps=300)
    rng = random.Random(seed)
    snaps = [None] * games
    acts = [[] for _ in range(games)]
    shown = [[] for _ in range(games)]
    live = [False] * games
    for call in range(4000):
        for g in range(games):
            if snaps[g] is None and call >= g % 7 and kind_of(env, g) == g % 5:
                snaps[g] = env.snapshot(g)
                live[g] = True
        if all(s is not None for s in snaps) and not any(live):
            break
        before = [look(env, g) if live[g] else None for g in range(games)]
        out = [rng.choice(legal(env, g)) for g in range(games)]
        env.act(out)
        for g in range(games):
            if live[g]:
                acts[g].append(out[g])
                r = result(env, g)
                shown[g].append((before[g], r))
                if r[0]:
                    live[g] = False
    assert all(s is not None for s in snaps)
    return snaps, acts, shown


def test_restore_plays_on_identically_at_every_kind():
    snaps, acts, shown = saves_and_traces(30, 5)
    env = cg.DoublesEnv(games=30, seed=999, threads=3, max_steps=300)
    for g, s in enumerate(snaps):
        assert s.seed is None and s.pending[1] in (0, 1, 2)
        env.restore(g, s)
        assert env.legal_actions(g) == s.legal_actions()
        assert env.view(g, 0) == s.view(0) and env.view(g, 1) == s.view(1)
    got = [[] for _ in range(30)]
    live = [True] * 30
    i = [0] * 30
    rng = random.Random(1)
    while any(live):
        before = [look(env, g) if live[g] else None for g in range(30)]
        out = []
        for g in range(30):
            out.append(acts[g][i[g]] if live[g] else rng.choice(legal(env, g)))
        env.act(out)
        for g in range(30):
            if live[g]:
                r = result(env, g)
                got[g].append((before[g], r))
                i[g] += 1
                if r[0]:
                    live[g] = False
    kinds = [0] * 5
    for g in range(30):
        assert got[g] == shown[g], "snapshot %d (kind %d) played on differently" % (g, g % 5)
        kinds[g % 5] += 1
    print("identical continuations by kind:", kinds, "steps", sum(len(x) for x in got))


def trace_with(snap, slot, seed, games=8):
    """The game of `snap` restored into `slot` with `seed`, played by tower (seat 0) and max damage (seat 1),
    neither of which draws: returns what it showed until it ended."""
    env = cg.DoublesEnv(games=games, seed=slot + 50, threads=1, max_steps=300)
    env.restore(slot, snap, seed)
    tr = []
    while True:
        seat, _, _ = env._e.pending()
        t = list(env.builtin_actions("tower"))
        m = list(env.builtin_actions("max_damage"))
        out = [t[g] if seat[g] == 0 else m[g] for g in range(games)]
        for g in range(games):
            assert out[g] in env.legal_actions(g)
        before = look(env, slot)
        env.act(out)
        r = result(env, slot)
        tr.append((before, out[slot], r))
        if r[0]:
            return tr


def test_fork_and_new_seeds_give_different_legal_continuations():
    snaps, _, _ = saves_and_traces(15, 6)
    differ = 0
    for g, s in enumerate(snaps):
        a = trace_with(s, 1, 100 + g)
        b = trace_with(s, 6, 100 + g)
        f = trace_with(s.fork(100 + g), 3, None)
        c = trace_with(s, 1, 900 + g)
        assert a == b == f, "snapshot %d: the same seed gave another game" % g
        differ += a != c
    print("continuations that differ under another seed: %d of %d" % (differ, len(snaps)))
    assert differ * 2 > len(snaps)
    assert snaps[0].fork(3).seed == 3


def test_restore_refusals():
    env = cg.DoublesEnv(games=4, seed=1, max_steps=300)
    # a snapshot at a fresh preview leaves the slot as fresh: it may take another restore
    env.restore(0, env.snapshot(2))
    env.restore(0, env.snapshot(2))
    for _ in range(6):
        env.act(env.builtin_actions("random"))
    s = env.snapshot(2)
    assert s.pending[1] != 0
    env = cg.DoublesEnv(games=4, seed=1, max_steps=300)
    env.restore(0, s)
    for bad in [lambda: env.restore(0, s), lambda: env.restore(9, s)]:
        try:
            bad()
        except (cg.CGError, IndexError):
            continue
        raise AssertionError("restore accepted a bad call")
    other = cg.DoublesEnv(games=4, seed=1, max_steps=200)
    try:
        other.restore(0, s)
        raise AssertionError("restore accepted other settings")
    except cg.CGError as e:
        assert "other settings" in str(e)


def rss_mb():
    """Resident memory of this process in MB."""
    if os.name == "nt":
        import ctypes
        from ctypes import wintypes

        class Counters(ctypes.Structure):
            _fields_ = [
                ("cb", wintypes.DWORD),
                ("PageFaultCount", wintypes.DWORD),
                ("PeakWorkingSetSize", ctypes.c_size_t),
                ("WorkingSetSize", ctypes.c_size_t),
                ("QuotaPeakPagedPoolUsage", ctypes.c_size_t),
                ("QuotaPagedPoolUsage", ctypes.c_size_t),
                ("QuotaPeakNonPagedPoolUsage", ctypes.c_size_t),
                ("QuotaNonPagedPoolUsage", ctypes.c_size_t),
                ("PagefileUsage", ctypes.c_size_t),
                ("PeakPagefileUsage", ctypes.c_size_t),
                ("PrivateUsage", ctypes.c_size_t),
            ]

        c = Counters()
        c.cb = ctypes.sizeof(c)
        k = ctypes.WinDLL("kernel32")
        k.GetCurrentProcess.restype = wintypes.HANDLE
        info = ctypes.WinDLL("psapi").GetProcessMemoryInfo
        info.argtypes = [wintypes.HANDLE, ctypes.c_void_p, wintypes.DWORD]
        info(k.GetCurrentProcess(), ctypes.byref(c), c.cb)
        return c.PrivateUsage / 1e6
    with open("/proc/self/statm") as f:
        return int(f.read().split()[1]) * os.sysconf("SC_PAGE_SIZE") / 1e6


def test_ten_thousand_cycles_leak_nothing():
    src = cg.DoublesEnv(games=8, seed=3, threads=1, max_steps=300)
    dst = cg.DoublesEnv(games=16, seed=4, threads=2, max_steps=300)
    restored = 0
    marks = {}
    call = 0
    while restored < 10_000:
        call += 1
        src.act(src.builtin_actions("random", seed=call))
        d = dst.results().done if call > 1 else [1] * 16
        for g in range(16):
            if d[g]:
                # a snapshot and a fork made and dropped, one restored
                src.fork(g % 8, call)
                dst.restore(g, src.snapshot(g % 8), None if g % 2 else call)
                restored += 1
                if restored in (1000, 10_000):
                    marks[restored] = rss_mb()
        dst.act(dst.builtin_actions("random", seed=call))
    grow = marks[10_000] - marks[1000]
    print("10,000 snapshot/restore cycles: memory %.1f MB after 1,000, %.1f MB after 10,000 (%+.1f MB)" % (marks[1000], marks[10_000], grow))
    assert grow < 8.0, grow


if __name__ == "__main__":
    tests = [(n, f) for n, f in sorted(globals().items()) if n.startswith("test_") and callable(f)]
    failed = 0
    for name, f in tests:
        try:
            f()
            print("PASS", name)
        except Exception as e:  # report every test
            failed += 1
            print("FAIL", name, type(e).__name__, e)
    print("%d passed, %d failed" % (len(tests) - failed, failed))
    sys.exit(1 if failed else 0)
