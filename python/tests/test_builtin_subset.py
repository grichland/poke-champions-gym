"""builtin_actions(games=) and builtin_actions_multi: the full call's answers at the listed games for every
built-in name and option name, any subset, order and thread count; `out` written only there (-1 elsewhere
without it); a run driven by subset calls equals one driven by full calls; bad input raises before
anything is computed; act(opponent=) gives the same games. Plain-script mode:
PYTHONPATH=python python python/tests/test_builtin_subset.py (no numpy needed). CG_SEED=<n> changes the seeds."""

import array
import os
import random
import sys

import champions_gym as cg

TEAMS = cg.TEAMS
SEED = int(os.environ.get("CG_SEED", "0"))
OPTION_NAMES = ("pilot_stall@endgame=0", "pilot_stall@oracle=1", "pilot_pivot@sets=fixed", "lookahead@depth=1,sets=pool", "tower@oracle=1")
# plain lookahead as one turn and one world (its default is tested in test_lookahead.py)
NAMES = tuple("lookahead@depth=1,worlds=1" if n == "lookahead" else n for n in cg.BUILTIN_PLAYERS) + OPTION_NAMES
SENTINEL = 12345


def _legal(mask, g):
    row = mask[g * cg.N_ACTIONS : (g + 1) * cg.N_ACTIONS]
    return [a for a in range(cg.N_ACTIONS) if row[a]]


def _raises(exc, f, *a, **k):
    try:
        f(*a, **k)
    except exc as e:
        return str(e)
    raise AssertionError("no %s from %s" % (exc.__name__, getattr(f, "__name__", f)))


def _random_actions(env, rng):
    _, _, m = env._e.observe()
    return [rng.choice(_legal(m, g)) for g in range(env.games)]


def _subsets(n, rng):
    """Random subsets (shuffled), the empty one, the full one in order and shuffled."""
    out = [[], list(range(n))]
    full = list(range(n))
    rng.shuffle(full)
    out.append(full)
    for size in (1, 3, n // 3, n - 1):
        out.append(rng.sample(range(n), size))
    return out


def _check_subsets(env, name, seed, full, rng):
    n = env.games
    for games in _subsets(n, rng):
        got = env.builtin_actions(name, seed=seed, games=games)
        want = [full[g] if g in set(games) else -1 for g in range(n)]
        assert list(got) == want, (name, seed, games[:5])
        for code in ("i", "q"):
            out = array.array(code, [SENTINEL] * n)
            r = env.builtin_actions(name, seed=seed, out=out, games=array.array(code, games))
            assert r is out
            sel = set(games)
            assert list(out) == [full[g] if g in sel else SENTINEL for g in range(n)], (name, code)


def test_same_answers_every_name():
    """Over real play (turn and replace decisions; preview is never asked), every name's subset actions equal its full
    call's, for 1 and 8 threads."""
    n = 40
    envs = [cg.BatchEnv(TEAMS, n, seed=SEED + 21, threads=t) for t in (1, 8)]
    rng = random.Random(SEED + 3)
    kinds = set()
    checks = 0
    for step in range(64):
        if step % 4 == 0:
            _, kind = envs[0]._e.pending()
            kinds.update(kind)
            for name in NAMES:
                full = list(envs[0].builtin_actions(name, seed=step))
                for e in envs:
                    assert list(e.builtin_actions(name, seed=step)) == full, (name, step)
                    _check_subsets(e, name, step, full, rng)
                    checks += 1
        acts = _random_actions(envs[0], rng)
        for e in envs:
            e.act(acts)
        assert envs[0]._e.observe() == envs[1]._e.observe()
    assert kinds == {cg.KIND_TURN, cg.KIND_REPLACE}, kinds
    assert checks == 16 * len(NAMES) * 2


def _drive(mode, names, steps, n, seed, threads):
    """The trainer's pattern: each game's opponent seat is one of `names`; the learner plays at random.
    mode: "full" (full calls indexed per game), "subset" (one games= call per name), "multi"."""
    agent = [g % 2 for g in range(n)]
    owner = [g % len(names) for g in range(n)]
    env = cg.BatchEnv(TEAMS, n, seed=seed, agent_seat=agent, threads=threads)
    rng = random.Random(seed)
    trace = []
    for step in range(steps):
        seat, _ = env._e.pending()
        acts = _random_actions(env, rng)
        waiting = [g for g in range(n) if seat[g] != agent[g]]
        if mode == "full":
            for k, name in enumerate(names):
                rows = [g for g in waiting if owner[g] == k]
                if rows:
                    a = env.builtin_actions(name, seed=step)
                    for g in rows:
                        acts[g] = a[g]
        elif mode == "subset":
            out = array.array("q", acts)
            for k, name in enumerate(names):
                rows = [g for g in waiting if owner[g] == k]
                if rows:
                    env.builtin_actions(name, seed=step, out=out, games=rows)
            acts = list(out)
        else:
            w = set(waiting)
            player = [owner[g] if g in w else -1 for g in range(n)]
            out = array.array("i", acts)
            env.builtin_actions_multi(list(names), player, seed=step, out=out)
            acts = list(out)
        env.act(acts)
        trace.append((env._e.observe(), env._e.results(), tuple(env._e.labels())))
    return trace, env.games_done


def test_subset_run_equals_full_run():
    names = ("pilot_stall", "tower", "lookahead@depth=1,worlds=1", "pilot_pivot@sets=fixed", "random", "pilot_screens@oracle=1")
    base, done = _drive("full", names, 90, 72, SEED + 5, 8)
    assert done > 10, done
    for mode, threads in (("subset", 8), ("subset", 1), ("multi", 8)):
        t, _ = _drive(mode, names, 90, 72, SEED + 5, threads)
        assert t == base, (mode, threads, next(i for i in range(len(t)) if t[i] != base[i]))


def test_multi_equals_per_name():
    n = 48
    names = ["pilot_stall", "tower@oracle=1", "max_damage", "lookahead@depth=2,worlds=1", "pilot_trickroom@endgame=0"]
    rng = random.Random(SEED + 9)
    for threads in (1, 8):
        env = cg.BatchEnv(TEAMS, n, seed=SEED + 31, threads=threads)
        for step in range(40):
            if step % 5 == 0:
                player = [rng.randrange(-1, len(names)) for _ in range(n)]
                want = [-1] * n
                for k, name in enumerate(names):
                    rows = [g for g in range(n) if player[g] == k]
                    a = env.builtin_actions(name, seed=7, games=rows)
                    for g in rows:
                        want[g] = a[g]
                assert list(env.builtin_actions_multi(names, player, seed=7)) == want, step
                out = array.array("q", [SENTINEL] * n)
                env.builtin_actions_multi(names, array.array("q", player), seed=7, out=out)
                assert list(out) == [w if p >= 0 else SENTINEL for w, p in zip(want, player)]
                assert list(env.builtin_actions_multi(names, [-1] * n, seed=7)) == [-1] * n
                assert list(env.builtin_actions_multi([], [-1] * n)) == [-1] * n
            env.act(_random_actions(env, rng))


def test_bad_input_raises_before_computing():
    n = 12
    env = cg.BatchEnv(TEAMS, n, seed=SEED + 1, threads=4)
    env.act(env.builtin_actions("tower"))
    obs = env._e.observe()
    out = array.array("i", [SENTINEL] * n)
    for games in ([n], [-1], [0, 3, 0], [2, 2]):
        _raises(ValueError, env.builtin_actions, "tower", out=out, games=games)
    _raises(cg.CGError, env.builtin_actions, "no_such_player", out=out, games=[0, 1])
    _raises(cg.CGError, env.builtin_actions, "pilot_stall@endgame=9", out=out, games=[0])
    _raises(cg.CGError, env.builtin_actions, "tower", out=array.array("i", [0] * (n - 1)), games=[0])
    ok = [0] * n
    _raises(cg.CGError, env.builtin_actions_multi, ["tower", "nope"], ok, out=out)
    _raises(ValueError, env.builtin_actions_multi, ["tower"], [1] + [0] * (n - 1), out=out)
    _raises(ValueError, env.builtin_actions_multi, ["tower"], [-2] + [0] * (n - 1), out=out)
    _raises(ValueError, env.builtin_actions_multi, ["tower"], [0] * (n + 1), out=out)
    _raises(cg.CGError, env.builtin_actions_multi, ["tower"], ok, out=array.array("i", [0] * (n + 1)))
    assert list(out) == [SENTINEL] * n
    assert env._e.observe() == obs


def test_act_opponent_unchanged():
    n = 40
    agent = [g % 2 for g in range(n)]
    for name in ("pilot_stall", "lookahead@depth=1,sets=pool", "tower@oracle=1"):
        e1 = cg.BatchEnv(TEAMS, n, seed=SEED + 13, agent_seat=agent, threads=8)
        e2 = cg.BatchEnv(TEAMS, n, seed=SEED + 13, agent_seat=agent)
        rng = random.Random(11)
        for step in range(80):
            seat, _ = e1._e.pending()
            _, _, m = e1._e.observe()
            learner = [rng.choice(_legal(m, g)) if seat[g] == agent[g] else 999 for g in range(n)]
            e1.act(learner, opponent=name, opponent_seed=step)
            opp = e2.builtin_actions(name, seed=step)
            s2, _ = e2._e.pending()
            e2.act([learner[g] if s2[g] == agent[g] else opp[g] for g in range(n)])
            assert e1._e.observe() == e2._e.observe() and e1._e.results() == e2._e.results(), (name, step)
        assert e1.games_done > 5, (name, e1.games_done)
    _raises(cg.CGError, e1.act, [0] * n, opponent="nope")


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
