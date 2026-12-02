"""Tests of the champions_gym Python interface. Run with pytest, or as a plain script:
PYTHONPATH=python python python/tests/test_env.py
They need no numpy (they read the raw bytes the extension returns)."""

import random
import sys

import champions_gym as cg

TEAMS = cg.TEAMS
A = cg.N_ACTIONS


def random_actions(env, rng):
    """One uniformly random legal action per game, from the raw mask bytes."""
    _, _, m = env._e.observe()
    out = []
    for g in range(env.games):
        row = m[g * A : (g + 1) * A]
        legal = [a for a in range(A) if row[a]]
        assert legal, "game %d has no legal action" % g
        out.append(rng.choice(legal))
    return out


def test_action_space():
    assert A == 14 and cg.N_TURN_ACTIONS == 11
    assert cg.picks_ok((0, 1, 2)) and cg.picks_ok((5, 0, 3))
    assert not cg.picks_ok((0, 0, 1)) and not cg.picks_ok((0, 1, 6))
    for name in ("PREVIEW0", "preview_picks", "preview_action"):
        assert not hasattr(cg, name), name


def _picks(env, g, seat):
    return list(env.battle(g, seat).picks)


def _never_preview(env, rng, steps):
    """Plays `steps` random acts; no game ever shows team preview, every mask is 14 wide with 11..13 off."""
    for _ in range(steps):
        seat, kind, m = env._e.observe()
        assert len(m) == env.games * A
        for g in range(env.games):
            assert kind[g] in (cg.KIND_TURN, cg.KIND_REPLACE), (g, kind[g])
            row = m[g * A : (g + 1) * A]
            assert any(row[:11]) and not any(row[11:]), (g, list(row))
            assert env.legal_actions(g) == [a for a in range(A) if row[a]]
        t = env.observe_tensors()
        assert all(int(t.kind[g]) in (1, 2) for g in range(env.games))
        assert bytes(memoryview(t.mask).cast("B")) == bytes(m)
        env.act(random_actions(env, rng))


def test_picker_random_is_reproducible():
    """The default picker: seeded random picks, the same for any thread count, different for another seed."""
    runs = []
    for seed, threads in ((5, 1), (5, 4), (6, 1)):
        env = cg.BatchEnv(TEAMS, 12, seed=seed, threads=threads)
        assert env.picker == ("random", "random")
        assert cg.BatchEnv(TEAMS, 2, seed=seed, picker="random").picker == ("random", "random")
        picks = [(_picks(env, g, 0), _picks(env, g, 1)) for g in range(env.games)]
        for a, b in picks:
            assert cg.picks_ok(tuple(a)) and cg.picks_ok(tuple(b))
        _never_preview(env, random.Random(1), 60)
        runs.append(picks)
    assert runs[0] == runs[1]
    assert runs[0] != runs[2]


def test_picker_builtin_and_callable():
    """A built-in name (Rust), a callable on one or both seats, a Player object, and a pair."""
    calls = []

    def lead_last(battle):
        assert battle.kind == cg.KIND_PREVIEW and battle.teampreview
        assert not any(battle.mask) and battle.legal_actions() == []
        assert len(battle.opponent_preview) == 6
        calls.append((battle.game, battle.seat))
        return [5, 4, 3]

    rng = random.Random(2)
    env = cg.BatchEnv(TEAMS, 6, seed=3, picker="tower")
    assert env.picker == ("tower", "tower")
    _never_preview(env, rng, 30)

    # the same picks as the Python BuiltinPlayer on the same preview Battle
    seen = {}

    def via_python(battle):
        p = cg.BuiltinPlayer("tower", 0).teampreview(battle)
        seen[(battle.game, battle.seat)] = list(p)
        return p

    a = cg.BatchEnv(TEAMS, 6, seed=3, picker=via_python)
    b = cg.BatchEnv(TEAMS, 6, seed=3, picker=cg.BuiltinPlayer("tower"))
    assert b.picker == ("tower", "tower")
    for g in range(6):
        for s in (0, 1):
            assert _picks(a, g, s) == seen[(g, s)] == _picks(b, g, s)

    env = cg.BatchEnv(TEAMS, 6, seed=3, picker=lead_last)
    assert sorted(calls) == [(g, s) for g in range(6) for s in (0, 1)]
    assert all(_picks(env, g, s) == [5, 4, 3] for g in range(6) for s in (0, 1))
    del calls[:]
    done = 0
    for _ in range(400):
        env.act(random_actions(env, rng))
        r = env.results()
        ended = [g for g in range(6) if r.done[g]]
        done += len(ended)
        # a game that ended restarted, and its preview was answered inside act
        assert sorted(calls) == sorted((g, s) for g in ended for s in (0, 1)), (calls, ended)
        del calls[:]
        assert all(k in (1, 2) for k in env.pending()[1])
    assert done > 0

    # a pair: Rust on seat 0, Python on seat 1; a Player object is its teampreview
    env = cg.BatchEnv(TEAMS, 6, seed=3, picker=("tower", lead_last))
    assert env.picker[0] == "tower" and env.picker[1] is lead_last
    assert sorted(calls) == [(g, 1) for g in range(6)]
    del calls[:]
    _never_preview(env, rng, 40)
    assert all(s == 1 for _, s in calls)
    del calls[:]
    p = cg.RandomPlayer(4)
    env = cg.BatchEnv(TEAMS, 6, seed=3, picker=(p, None))
    assert env.picker[1] == "random"
    _never_preview(env, rng, 20)

    for bad in ([0, 0, 1], [0, 1], [0, 1, 6], None):
        try:
            cg.BatchEnv(TEAMS, 2, seed=3, picker=lambda b, bad=bad: bad)
        except ValueError:
            pass
        else:
            raise AssertionError("picks %r accepted" % (bad,))
    for bad in ("manual", "no_such_player", ("random",), 3):
        try:
            cg.BatchEnv(TEAMS, 2, seed=3, picker=bad)
        except (ValueError, TypeError):
            pass
        else:
            raise AssertionError("picker %r accepted" % (bad,))


class _FlakyPicker:
    """Picks [5, 4, 3]; the calls numbered in `fail` (1-based) raise, or return bad picks."""

    def __init__(self, fail=(), bad=False):
        self.fail, self.bad, self.calls = set(fail), bad, 0

    def __call__(self, battle):
        self.calls += 1
        if self.calls in self.fail:
            if self.bad:
                return [0, 0, 1]
            raise RuntimeError("picker failed on call %d" % self.calls)
        return [5, 4, 3]


def _trace(env, steps, rng, errors):
    """Random acts; an act whose picker fails is recorded in `errors` and the run goes on."""
    out = []
    for _ in range(steps):
        while True:
            try:
                kinds = list(env.pending()[1])  # finishes any preview a failed picker left open
                break
            except (RuntimeError, ValueError) as e:
                errors.append(e)
        assert all(k in (cg.KIND_TURN, cg.KIND_REPLACE) for k in kinds), kinds
        try:
            env.act(random_actions(env, rng))
        except (RuntimeError, ValueError) as e:
            errors.append(e)
            assert any(k == cg.KIND_PREVIEW for k in env._e.pending()[1])
        r = env.results()
        out.append((bytes(r.done), bytes(r.winner), bytes(r.turns)))
    return out


def test_picker_failure_is_recoverable():
    """A picker that raises (or gives bad picks) inside `act` or the constructor: the error propagates,
    the picks made before it are kept, and the environment then plays exactly as with a picker that never
    failed."""
    ref = _FlakyPicker()
    want = _trace(cg.BatchEnv(TEAMS, 6, seed=3, picker=ref), 300, random.Random(9), [])
    assert ref.calls > 12  # some game restarted inside an act

    for bad in (False, True):
        # inside act: the first restart's second call fails, then (the retry) its third call
        p = _FlakyPicker(fail=(14, 15), bad=bad)
        env = cg.BatchEnv(TEAMS, 6, seed=3, picker=p)
        errors = []
        assert _trace(env, 300, random.Random(9), errors) == want
        assert len(errors) == 2 and not env._previews_open
        assert all(isinstance(e, ValueError if bad else RuntimeError) for e in errors)
        # the retry failed once more (inside pending); every other pick was asked once
        assert p.calls == ref.calls + 2, (p.calls, ref.calls)

        # in the constructor: no environment; the next one is the same as the reference
        p = _FlakyPicker(fail=(3,), bad=bad)
        try:
            cg.BatchEnv(TEAMS, 6, seed=3, picker=p)
        except (RuntimeError, ValueError):
            pass
        else:
            raise AssertionError("constructor did not raise")
        env = cg.BatchEnv(TEAMS, 6, seed=3, picker=p)
        assert _trace(env, 300, random.Random(9), []) == want

    # every recovering call: masks, observe, observe_tensors, legal_actions, builtin_actions
    for call in (
        lambda e: e.masks(),
        lambda e: e.observe(),
        lambda e: e.observe_tensors(),
        lambda e: e.legal_actions(0),
        lambda e: e.builtin_actions("random"),
    ):
        p = _FlakyPicker(fail=(13,))
        env = cg.BatchEnv(TEAMS, 6, seed=3, picker=p)
        rng = random.Random(9)
        while True:
            try:
                env.act(random_actions(env, rng))
            except RuntimeError:
                break
        assert env._previews_open
        call(env)
        assert not env._previews_open
        assert all(k in (cg.KIND_TURN, cg.KIND_REPLACE) for k in env._e.pending()[1])


def test_same_seed_same_games():
    def run(seed):
        env = cg.BatchEnv(TEAMS, 16, seed=seed)
        rng = random.Random(5)
        trace = []
        for _ in range(400):
            trace.append(env._e.observe())
            env.act(random_actions(env, rng))
            trace.append(env._e.results())
        return trace, env.games_done

    a, da = run(7)
    b, db = run(7)
    c, _ = run(8)
    assert da > 0 and da == db
    assert a == b
    assert a != c


def test_threads_same_games():
    """Stepping and observing on worker threads gives exactly the single-thread results."""

    def run(threads):
        env = cg.BatchEnv(TEAMS, 200, seed=13, threads=threads)
        assert env.threads == threads
        rng = random.Random(9)
        out = cg.new_tensors(env.games)
        trace = []
        for i in range(150):
            env.observe_tensors(out=out)
            if i % 25 == 0:
                trace.append([bytes(memoryview(x).cast("B")) for x in out])
            env.act(random_actions(env, rng))
            trace.append(env._e.results())
            trace.append(env._e.labels())
        return trace, env.games_done

    one, d1 = run(1)
    assert d1 > 0
    for t in (4, 16):
        many, dt = run(t)
        assert dt == d1 and many == one, "%d threads differ" % t


def test_100k_random_decisions_inside_mask():
    env = cg.BatchEnv(TEAMS, 256, seed=11)
    rng = random.Random(1)
    calls = 0
    while env.decisions < 100_000:
        acts = random_actions(env, rng)
        env.act(acts)
        calls += 1
    assert env.decisions >= 100_000
    assert env.games_done > 1000
    # an action outside the mask is refused and nothing moves
    _, _, m = env._e.observe()
    for g in range(env.games):
        row = m[g * A : (g + 1) * A]
        assert not any(row[11:])
        bad = [a for a in range(A) if not row[a]]
        if bad:
            acts = random_actions(env, rng)
            acts[g] = bad[0]
            before = env._e.observe()
            try:
                env.act(acts)
            except cg.CGError:
                pass
            else:
                raise AssertionError("illegal action accepted")
            assert env._e.observe() == before
            break


def test_errors_are_exceptions():
    env = cg.BatchEnv(TEAMS, 4, seed=1)
    for bad in ([0, 0, 0], [1000] * 4, [-1] * 4, [11] * 4, [13] * 4, [14] * 4):
        try:
            env.act(bad)
        except cg.CGError:
            pass
        else:
            raise AssertionError("accepted %r" % (bad,))
    # 11..13 are refused in any one game, before any game moves
    for x in (11, 12, 13):
        acts = random_actions(env, random.Random(x))
        acts[2] = x
        before = env._e.observe()
        try:
            env.act(acts)
        except cg.CGError:
            pass
        else:
            raise AssertionError("action %d accepted" % x)
        assert env._e.observe() == before
    env.snapshot(0)  # every game is past preview from the start
    try:
        env.snapshot(9)
    except IndexError:
        pass
    else:
        raise AssertionError("bad index")
    try:
        cg.BatchEnv("no/such/teams.json", 4)
    except cg.CGError:
        pass
    else:
        raise AssertionError("missing team file")


def _in_turn(env, rng, g, steps):
    """Plays random actions until game g has gone `steps` decisions past preview and waits on seat 0."""
    n = 0
    while True:
        seat, kind = env._e.pending()
        if kind[g] != cg.KIND_PREVIEW and seat[g] == 0:
            n += 1
            if n > steps:
                return
        env.act(random_actions(env, rng))


def test_fork_reproduces():
    rng = random.Random(3)
    env = cg.BatchEnv(TEAMS, 8, seed=21)
    checked = 0
    for trial in range(40):
        g = trial % env.games
        _in_turn(env, rng, g, rng.randrange(6))
        snap = env.snapshot(g)
        k = snap.kinds()
        sm = snap.masks()
        # the env asks the deciding seats in order; the snapshot steps once with both. Under the Battle
        # rule a seat locked into a move is not asked (it takes the State's first legal action), and the
        # step may resolve after seat 0 alone.
        chosen = [None, None]
        ended = resolved = False
        for s in (0, 1):
            if k[s] < 0:
                continue
            if resolved or (s == 1 and not snap.same_state(env.snapshot(g))):
                chosen[s] = _legal(sm, s)[0]
                continue
            seat, _ = env._e.pending()
            assert seat[g] == s
            acts = random_actions(env, rng)
            # an action the State also allows, so that the env does not refuse it and ask again
            row = env._e.masks()[g * A : (g + 1) * A]
            both = [x for x in _legal(sm, s) if row[x]]
            if both:
                acts[g] = rng.choice(both)
            chosen[s] = acts[g]
            env.act(acts)
            if env._e.results()[0][g]:
                ended = resolved = True
        snap.step(chosen[0], chosen[1])
        if ended:
            assert snap.ended
            continue
        assert snap.same_state(env.snapshot(g))
        checked += 1
        # a snapshot replays the same continuation; forks with one seed agree with each other
        a, b = snap.snapshot(), snap.snapshot()
        f1, f2 = snap.fork(99), snap.fork(99)
        for x, y in ((a, b), (f1, f2)):
            for _ in range(30):
                if x.ended:
                    break
                m = x.masks()
                acts = [rng.choice(_legal(m, s)) if kk >= 0 else None for s, kk in enumerate(x.kinds())]
                x.step(*acts)
                y.step(*acts)
                assert x.same_state(y)
    assert checked >= 10


def _mask_at(m, s, x):
    return bool(m[s, x])


def _legal(m, s):
    return [x for x in range(cg.N_TURN_ACTIONS) if _mask_at(m, s, x)]


def test_enumerate_sums_to_one():
    rng = random.Random(4)
    env = cg.BatchEnv(TEAMS, 8, seed=31)
    done = 0
    multi = 0
    for trial in range(60):
        g = trial % env.games
        _in_turn(env, rng, g, rng.randrange(8))
        game = env.snapshot(g)
        m = game.masks()
        acts = [rng.choice(_legal(m, s)) if k >= 0 else None for s, k in enumerate(game.kinds())]
        for merge in (True, False):
            res = game.outcomes(acts[0], acts[1], merge=merge, max_branches=20_000)
            if res.capped:
                continue
            total = sum(o.p for o in res.outcomes)
            assert abs(total - 1.0) < 1e-9, total
            assert abs(res.covered - 1.0) < 1e-9
            multi += len(res.outcomes) > 1
            # each outcome is reproduced by forcing its path
            for o in res.outcomes[:20]:
                h = game.snapshot()
                h.step_forced(acts[0], acts[1], o.path)
                assert h.same_state(o.game)
        done += 1
    assert done >= 40 and multi >= 10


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
