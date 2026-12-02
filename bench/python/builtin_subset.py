"""Cost of built-in players on a subset of games: full `builtin_actions(name)` vs `games=` (1/15 of the
games), and `builtin_actions_multi` over 15 names vs 15 subset calls vs 15 full calls.

    python bench/python/builtin_subset.py [--games 1792] [--threads 8] [--turns 12] [--reps 5] [--seed 1]
"""

import argparse
import random
import statistics
import time

import champions_gym as cg

MULTI = ("pilot_stall", "pilot_pivot", "pilot_sweeper", "pilot_substitute", "pilot_status", "pilot_screens", "pilot_trickroom",
         "tower", "max_damage", "random", "best_matchup_max_damage", "disciplined", "endgame", "pilot_encore", "lookahead")


def ms(f, reps):
    t = []
    for _ in range(reps):
        t0 = time.perf_counter()
        f()
        t.append((time.perf_counter() - t0) * 1e3)
    return statistics.median(t)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--games", type=int, default=1792)
    ap.add_argument("--threads", type=int, default=8)
    ap.add_argument("--turns", type=int, default=12)
    ap.add_argument("--reps", type=int, default=5)
    ap.add_argument("--seed", type=int, default=1)
    a = ap.parse_args()
    n = a.games
    env = cg.BatchEnv(cg.TEAMS, n, seed=a.seed, threads=a.threads)
    for _ in range(2 * a.turns):  # both seats' decisions (preview is answered by the picker)
        env.act(env.builtin_actions("tower"))
    _, kind = env.pending()
    rng = random.Random(a.seed)
    sub = sorted(rng.sample(range(n), n // 15))
    print("champions_gym %s, %d games after %d tower turns per seat, %d threads, median of %d; kinds now: preview %d, turn %d, replace %d"
          % (cg.__version__, n, a.turns, a.threads, a.reps, sum(k == 0 for k in kind), sum(k == 1 for k in kind), sum(k == 2 for k in kind)))
    print("subset: %d games (1/15)" % len(sub))
    print()
    print("%-28s %12s %14s %8s" % ("player", "full ms", "1/15 subset ms", "ratio"))
    for name in ("pilot_stall", "tower"):
        f = ms(lambda: env.builtin_actions(name, seed=3), a.reps)
        s = ms(lambda: env.builtin_actions(name, seed=3, games=sub), a.reps)
        print("%-28s %12.2f %14.2f %8.3f" % (name, f, s, s / f))
    player = [rng.randrange(len(MULTI)) for _ in range(n)]
    rows = [[g for g in range(n) if player[g] == k] for k in range(len(MULTI))]
    out = env.builtin_actions_multi(list(MULTI), player, seed=3)
    for k, name in enumerate(MULTI):
        b = env.builtin_actions(name, seed=3, games=rows[k])
        assert all(out[g] == b[g] for g in rows[k]), name
    reps = max(1, a.reps // 2)
    m = ms(lambda: env.builtin_actions_multi(list(MULTI), player, seed=3), reps)
    r1 = ms(lambda: [env.builtin_actions(name, seed=3, games=rows[k]) for k, name in enumerate(MULTI)], reps)
    full = ms(lambda: [env.builtin_actions(name, seed=3) for name in MULTI], reps)
    print()
    print("15 names, each game one of them (%s), median of %d:" % (", ".join(MULTI), reps))
    print("%-40s %10s" % ("call", "ms"))
    print("%-40s %10.2f" % ("builtin_actions_multi (one pass)", m))
    print("%-40s %10.2f" % ("15 x builtin_actions(games=)", r1))
    print("%-40s %10.2f" % ("15 x builtin_actions (full)", full))


if __name__ == "__main__":
    main()
