"""Tests of the per-seat doubles mode (`champions_gym.DoublesEnv(..., per_seat=True)`,
docs/doubles-interface.md). Run with pytest, or as a plain script:
PYTHONPATH=python python python/tests/test_doubles_seat.py
They need no numpy (they read the raw bytes the extension returns)."""

import random
from array import array
import re
import struct
import sys

import champions_gym as cg
from champions_gym import _cg

P = 2025
T = cg.DOUBLES_N_TURN_ACTIONS
ONE = re.compile(b"\x01")
PER_POSITION_KEYS = {"asked", "auto", "refusals", "steps", "rows", "games", "truncated", "capped", "panics",
                     "unimplemented", "engine_errors", "problems"}


def seat_env(games, seed=0, **kw):
    return cg.DoublesEnv(None, games=games, seed=seed, per_seat=True, **kw)


def legal_rows(env):
    """Each game's legal pairs, from the raw pair mask bytes (game, left, right)."""
    m = env._e.pair_masks()
    assert len(m) == env.games * P
    return [[x.start() - g * P for x in ONE.finditer(m, g * P, (g + 1) * P)] for g in range(env.games)]


def random_pairs(env, rng):
    """One uniformly random legal pair per game; checks every pending seat has a choice."""
    _, kind = env._e.pending()
    out = []
    for g, legal in enumerate(legal_rows(env)):
        assert kind[g] in (1, 2), (g, kind[g])
        assert len(legal) >= 2, "game %d asked with %d pairs" % (g, len(legal))
        out.append(rng.choice(legal))
    return out


def raises(f, *words):
    try:
        f()
    except cg.CGError as e:
        for w in words:
            assert w in str(e), (w, str(e))
        return str(e)
    raise AssertionError("no CGError")


def test_pair_round_trip():
    for left in range(T):
        for right in range(T):
            p = cg.doubles_pair(left, right)
            assert p == left * 45 + right
            assert cg.doubles_unpair(p) == (left, right)
    assert cg.doubles_unpair(P - 1) == (44, 44)
    for l, r in [(-1, 0), (0, -1), (45, 0), (0, 45)]:
        raises(lambda: cg.doubles_pair(l, r))
    for p in (-1, P, 10**6):
        raises(lambda: cg.doubles_unpair(p))
    assert "doubles_pair" in cg.__all__ and "doubles_unpair" in cg.__all__
    assert cg.doubles.doubles_pair is cg.doubles_pair


def test_constructor_validation():
    raises(lambda: cg.DoublesEnv(None, games=2, picker="random"), "per_seat")
    raises(lambda: cg.DoublesEnv(None, games=2, picker=("tower", "random")), "per_seat")
    raises(lambda: seat_env(2, picker="nobody"), "nobody", "tower")
    raises(lambda: seat_env(2, picker=("random", "nobody")), "nobody")
    raises(lambda: seat_env(2, picker=["random"]))
    raises(lambda: seat_env(2, picker=("random", "random", "random")))
    raises(lambda: seat_env(2, picker=(1, 2)))
    raises(lambda: seat_env(2, picker=5))
    raises(lambda: seat_env(2, max_steps=0), "max_steps")
    for picker in (None, "tower", "max_damage", ("tower", "random"), ["random", "max_damage"]):
        env = seat_env(3, seed=1, picker=picker)
        assert env._per_seat and env._e.per_seat
        assert len(env.pending()) == 2
    assert not cg.DoublesEnv(None, games=2)._e.per_seat
    # the raw extension: both arguments last, positional
    path = cg.DOUBLES_TEAMS
    e = _cg.DoublesEnv(path, 2, 0, 1, 1000, False, True, cg.DEFAULT_DOUBLES_RULESET, None, None, True, "tower")
    assert e.per_seat and len(e.pending()) == 2
    e = _cg.DoublesEnv(path, 2, 0, 1, 1000, False, True, cg.DEFAULT_DOUBLES_RULESET, None, None, True, None)
    assert e.per_seat
    raises(lambda: _cg.DoublesEnv(path, 2, 0, 1, 1000, False, True, cg.DEFAULT_DOUBLES_RULESET, None, None, False, "random"), "per_seat")
    raises(lambda: _cg.DoublesEnv(path, 2, per_seat=True, picker=("random", "x")), "x")


def test_pending_shape_and_kinds():
    env = seat_env(16, seed=2, threads=2)
    p = env.pending()
    assert len(p) == 2
    seat, kind = env._e.pending()
    assert len(seat) == 16 and len(kind) == 16
    assert all(k == 1 for k in kind), list(kind)  # a game's first asked decision is a turn
    assert all(s in (0, 1) for s in seat)
    for g in range(16):
        s = env.snapshot(g)
        assert s.pending == (seat[g], kind[g], 0)
        assert s.decision == 0
        assert s.turn >= 1
    c = env.counters()
    assert set(c) == PER_POSITION_KEYS | {"unasked"}
    assert c["asked"] == 16 and c["refusals"] == 0


def test_random_100k_decisions():
    env = seat_env(256, seed=11, threads=4, max_steps=400)
    rng = random.Random(1)
    done = 0
    kinds = {1: 0, 2: 0}
    while env.decisions < 100_000:
        acts = random_pairs(env, rng)
        _, kind = env._e.pending()
        for k in kind:
            kinds[k] += 1
        env.act(acts)
        done += sum(env._e.results()[0])
        lab = env.labels()
        assert not any(bytes(lab.refused)), "a refusal in per-seat mode"
    c = env.counters()
    print("per seat random: %d decisions, %d games, %d unasked, %d steps, asked %d, auto %d, truncated %d, kinds %s, problems %s"
          % (env.decisions, c["games"], c["unasked"], c["steps"], c["asked"], c["auto"], c["truncated"], kinds, dict(c["problems"])))
    assert done + c["unasked"] == c["games"] and done > 1000
    # every answered decision was asked, and every game waits on one more
    assert c["asked"] == env.decisions + env.games
    assert c["refusals"] == 0
    assert c["engine_errors"] == 0, c["problems"]
    assert kinds[1] > 1000 and kinds[2] > 100, kinds


def test_decision_ids_from_zero_per_game():
    env = seat_env(8, seed=6)
    rng = random.Random(6)
    ids = [env.snapshot(g).decision for g in range(8)]
    assert ids == [0] * 8
    restarts = 0
    for _ in range(300):
        env.act(random_pairs(env, rng))
        lab = list(struct.unpack("<8q", bytes(env.labels().decision)))
        assert lab == ids, (lab, ids)
        done = env._e.results()[0]
        for g in range(8):
            now = env.snapshot(g).decision
            if done[g]:
                assert now == 0
                restarts += 1
            else:
                assert now == ids[g] + 1, (g, now, ids[g])
            ids[g] = now
    assert restarts > 5


def test_illegal_pair_raises_before_any_game_moves():
    env = seat_env(4, seed=3)
    rng = random.Random(3)
    for _ in range(3):
        env.act(random_pairs(env, rng))

    def state():
        return (env.decisions, bytes(env._e.pending()[0]), bytes(env._e.pending()[1]), env._e.team_ids(), env._e.pair_masks(),
                [(s.turn, s.steps, s.decision) for s in (env.snapshot(g) for g in range(4))])

    before = state()
    legal = legal_rows(env)
    bad = [next(p for p in range(P) if p not in set(row)) for row in legal]
    raises(lambda: env.act(bad), "game 0")
    assert state() == before
    # one bad game among legal ones: nothing moves, the message names it
    acts = [row[0] for row in legal]
    acts[2] = bad[2]
    raises(lambda: env.act(acts), "game 2", "seat")
    assert state() == before
    for wrong in (P, -1, 90):
        acts = [row[0] for row in legal]
        acts[1] = wrong
        if wrong == 90 and 90 in legal[1]:
            continue
        e1 = raises(lambda: env.act(acts), "game 1")
        e2 = raises(lambda: env._e.act(array("q", acts)), "act: game 1")
        if wrong in (P, -1):
            assert "0..2025" in e1 and "0..2025" in e2, (e1, e2)
        assert state() == before
    env.act([row[0] for row in legal])
    assert env.decisions == before[0] + 4


def test_builtins_inside_the_mask_and_same_for_threads():
    traces = []
    for threads in (1, 8):
        env = seat_env(64, seed=4, threads=threads, picker=("tower", "max_damage"))
        trace = []
        for i in range(150):
            legal = [set(row) for row in legal_rows(env)]
            outs = {}
            for name in cg.DOUBLES_BUILTIN_PLAYERS:
                a = list(env.builtin_actions(name, seed=9))
                for g in range(64):
                    assert a[g] in legal[g], (name, g, cg.doubles_unpair(a[g]))
                outs[name] = a
            acts = outs[cg.DOUBLES_BUILTIN_PLAYERS[i % 3]]
            trace.append(tuple(acts))
            env.act(acts)
            trace.append(bytes(env._e.results()[0]))
        trace.append(tuple(sorted((k, v) for k, v in env.counters().items() if k != "problems")))
        traces.append(trace)
    assert traces[0] == traces[1]


def test_pickers_depend_on_seed_slot_episode_only():
    def picks(env):
        return [tuple(m["brought"] for m in env.view(g, s)["own"]["mons"]) for g in range(env.games) for s in (0, 1)]

    a = seat_env(16, seed=8, threads=1, picker="tower")
    b = seat_env(16, seed=8, threads=8, picker="tower")
    assert picks(a) == picks(b)
    assert a._e.team_ids() == b._e.team_ids()
    c = seat_env(16, seed=8, picker="random")
    assert c._e.team_ids() == a._e.team_ids()  # the team draw does not depend on the picker
    assert picks(c) != picks(a)


def _play_on(a, b, g, rng, limit=200):
    """Plays game g of `a` and `b` with the same random pairs (others legal at random) until it ends;
    the two must stay identical."""
    for _ in range(limit):
        assert a.legal_actions(g) == b.legal_actions(g)
        assert a.view(g, 0) == b.view(g, 0) and a.view(g, 1) == b.view(g, 1)
        assert list(a.builtin_actions("random"))[g] == list(b.builtin_actions("random"))[g]
        pa = random_pairs(a, rng)
        pb = random_pairs(b, random.Random(0))
        pb[g] = pa[g]
        a.act(pa)
        b.act(pb)
        ra = [x[g : g + 1] if i not in (2, 4) else None for i, x in enumerate(a._e.results())]
        rb = [x[g : g + 1] if i not in (2, 4) else None for i, x in enumerate(b._e.results())]
        assert ra == rb
        if a._e.results()[0][g]:
            ta = struct.unpack("<%dH" % a.games, a._e.results()[2])[g]
            tb = struct.unpack("<%dH" % b.games, b._e.results()[2])[g]
            assert ta == tb
            return True
    return False


def _find(env, rng, want, limit=400):
    """Plays random pairs until some game's pending decision satisfies want(seat, kind); its index."""
    for _ in range(limit):
        seat, kind = env._e.pending()
        for g in range(env.games):
            if want(seat[g], kind[g]):
                return g
        env.act(random_pairs(env, rng))
    raise AssertionError("no such decision")


def test_snapshot_round_trips():
    cases = [("seat 0", lambda s, k: s == 0 and k == 1), ("seat 1", lambda s, k: s == 1 and k == 1),
             ("replace", lambda s, k: k == 2)]
    for name, want in cases:
        a = seat_env(8, seed=13)
        rng = random.Random(len(name))
        g = _find(a, rng, want)
        snap = a.snapshot(g)
        seat, kind = a._e.pending()
        assert snap.pending == (seat[g], kind[g], 0), name
        assert snap.legal_actions() == a.legal_actions(g)
        assert all(0 <= p < P for p in snap.legal_actions())
        b = seat_env(8, seed=13)
        b.restore(g, snap)
        assert b.legal_actions(g) == a.legal_actions(g)
        assert b.snapshot(g).decision == snap.decision
        raises(lambda: b.restore(g, snap), "being played")
        assert _play_on(a, b, g, random.Random(5)), name
    # a fork restored into a new environment
    a = seat_env(4, seed=14)
    f = a.fork(1, 99)
    assert f.seed == 99 and f.legal_actions() == a.legal_actions(1)
    c = seat_env(4, seed=14)
    c.restore(1, f)
    assert c.legal_actions(1) == a.legal_actions(1)


def test_cross_mode_restore_refused():
    s = seat_env(2, seed=1)
    p = cg.DoublesEnv(None, games=2, seed=1)
    raises(lambda: p.restore(0, s.snapshot(0)), "other settings")
    raises(lambda: s.restore(1, p.snapshot(0)), "other settings")


def test_restore_after_a_restart_inside_act():
    env = seat_env(8, seed=15)
    rng = random.Random(15)
    src = seat_env(8, seed=99)
    snap = src.snapshot(3)
    for _ in range(400):
        env.act(random_pairs(env, rng))
        done = env._e.results()[0]
        if done[3]:
            break
    else:
        raise AssertionError("game 3 never ended")
    env.restore(3, snap)
    assert env.legal_actions(3) == src.legal_actions(3)
    raises(lambda: env.restore(3, snap), "being played")


def test_masks_and_observe_raise():
    env = seat_env(4, seed=1)
    raises(env.masks, "per-seat")
    raises(env.observe, "per-seat")
    raises(env._e.masks, "per-seat")
    raises(lambda: env._e.observe_into(*cg.new_doubles_obs(4)), "per-seat")
    raises(cg.DoublesEnv(None, games=2)._e.pair_masks, "per_seat")


def test_per_position_environment_unchanged():
    env = cg.DoublesEnv(None, games=4, seed=3)
    p = env.pending()
    assert len(p) == 3 and len(env._e.pending()) == 3
    seat, kind, pos = env._e.pending()
    assert list(kind) == [0, 0, 0, 0]
    assert set(env.counters()) == PER_POSITION_KEYS
    assert env.snapshot(0).pending == (seat[0], 0, pos[0])
    assert len(env._e.masks()) == 4 * cg.DOUBLES_N_ACTIONS
    assert env.legal_actions(0) == list(range(cg.DOUBLES_N_PREVIEW_ACTIONS))
    raises(lambda: env.act([0, 0, 0, 90]), "act: game 3: action 90 outside 0..90")
    raises(lambda: env._e.act(array("q", [0, 0, 0, 90])), "act: game 3 seat", "position", "outside 0..90")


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
