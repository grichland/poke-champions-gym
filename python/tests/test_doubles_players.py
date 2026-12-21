"""Tests of the built-in doubles players, `tower` in particular. Run with pytest, or as a plain script:
PYTHONPATH=python python python/tests/test_doubles_players.py
They need no numpy."""

import os
import re
import subprocess
import sys

import champions_gym as cg

A = cg.DOUBLES_N_ACTIONS


def legal_rows(env):
    m = env._e.masks()
    return [m[g * A : (g + 1) * A] for g in range(env.games)]


def test_tower_is_listed():
    assert cg.DOUBLES_BUILTIN_PLAYERS == ["random", "max_damage", "tower"]


def test_tower_actions_are_legal_and_thread_free():
    traces = []
    for threads in (1, 4):
        env = cg.DoublesEnv(games=48, seed=12, threads=threads, max_steps=300)
        trace = []
        for _ in range(300):
            acts = list(env.builtin_actions("tower", seed=4))
            rows = legal_rows(env)
            for g, a in enumerate(acts):
                assert rows[g][a], (g, a)
            trace.extend(acts)
            env.act(acts)
        traces.append(trace)
    assert traces[0] == traces[1]


def play(a, b, games, seed):
    """A's win rate over `games` games; A sits in seat 0 in even slots, seat 1 in odd ones."""
    env = cg.DoublesEnv(games=64, seed=seed, threads=4, max_steps=300)
    done = won = 0
    while done < games:
        seat, _, _ = env._e.pending()
        xa = list(env.builtin_actions(a, seed=seed))
        xb = list(env.builtin_actions(b, seed=seed + 1))
        env.act([xa[g] if seat[g] == g % 2 else xb[g] for g in range(env.games)])
        d, w, _, _, _, _ = env._e.results()
        for g in range(env.games):
            if d[g] and done < games:
                done += 1
                won += (w[g] if w[g] < 128 else w[g] - 256) == g % 2
    return won / games


def test_tower_beats_random_and_max_damage():
    r = play("tower", "random", 400, 21)
    m = play("tower", "max_damage", 1200, 22)
    print("tower vs random %.3f, vs max_damage %.3f" % (r, m))
    assert r > 0.93, r
    assert m > 0.52, m


def test_quickstart_example_runs():
    """docs/examples/doubles_quickstart.py (the doubles example of docs/guide.md and the README) runs and
    prints a sane win rate."""
    here = os.path.dirname(os.path.abspath(__file__))
    path = os.path.join(here, "..", "..", "docs", "examples", "doubles_quickstart.py")
    if not os.path.isfile(path):
        print("skip: no docs/examples next to these tests")
        return
    out = subprocess.run([sys.executable, path], capture_output=True, text=True, timeout=600, env=dict(os.environ))
    assert out.returncode == 0, out.stderr
    m = re.search(r"tower vs max_damage: (\d+) games, tower won ([\d.]+)%", out.stdout)
    assert m and int(m.group(1)) >= 1000, out.stdout
    assert 45.0 < float(m.group(2)) < 75.0, out.stdout
    print(out.stdout.strip())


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
