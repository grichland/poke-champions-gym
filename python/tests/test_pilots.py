"""The style pilots and the `sets=` / `oracle=` options through every by-name entry point: BuiltinPlayer,
play_games, builtin_actions (any thread count), act(opponent=...), the live Session's name check; names with
options and bad options; same seed, same games. Plain-script mode:
PYTHONPATH=python python python/tests/test_pilots.py (no numpy needed). CG_SEED=<n> changes the seeds."""

import os
import random
import sys

import champions_gym as cg

TEAMS = cg.TEAMS
SEED = int(os.environ.get("CG_SEED", "0"))
POOLS = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "bench", "data", "pools")
PILOTS = ("pilot_stall", "pilot_pivot", "pilot_sweeper", "pilot_substitute", "pilot_status", "pilot_screens", "pilot_trickroom")


def _legal(mask, g):
    row = mask[g * cg.N_ACTIONS : (g + 1) * cg.N_ACTIONS]
    return [a for a in range(cg.N_ACTIONS) if row[a]]


def _raises(exc, f, *a, **k):
    try:
        f(*a, **k)
    except exc as e:
        return str(e)
    raise AssertionError("no %s from %s" % (exc.__name__, getattr(f, "__name__", f)))


def test_names_and_options():
    assert cg.BUILTIN_PLAYERS[12:] == PILOTS
    for name in PILOTS + ("pilot_stall@p_style=1.0,endgame=0,seed=7", "pilot_pivot@sets=fixed,oracle=1,samples=2",
                          "tower@sets=pool", "lookahead@depth=2,oracle=1", "pilot_hazard@sets=pool,oracle=0"):
        assert cg.builtin_player(name, 1).name == name
        assert cg._cg.live_has_player(name)
    for bad in ("pilot_stall@p_style=2", "pilot_stall@endgame=3", "pilot_stall@sets=x", "pilot_stall@oracle=2",
                "pilot_stall@nope=1", "tower@sets=maybe", "tower@x=1", "pilot_stalls"):
        _raises(cg.CGError, cg.builtin_player, bad)


def test_play_games_and_same_seed_same_games():
    for name in PILOTS:
        r = cg.play_games(name, "tower", 12, TEAMS, seed=SEED + 2, batch=12)
        assert len(r.games) == 12 and r.truncated == 0, (name, r.truncated)
        r2 = cg.play_games(name, "tower", 12, TEAMS, seed=SEED + 2, batch=12)
        assert [(g.winner, g.turns) for g in r.games] == [(g.winner, g.turns) for g in r2.games], name
    for name in ("pilot_status@oracle=1", "tower@sets=pool", "lookahead@oracle=1"):
        r = cg.play_games(name, "max_damage", 10, os.path.join(POOLS, "pilot_status.json"), seed=SEED + 3, batch=10)
        assert len(r.games) == 10


def test_builtin_actions_any_threads_and_act_opponent():
    n = 32
    agent = [g % 2 for g in range(n)]
    for name in PILOTS + ("pilot_screens@oracle=1", "tower@oracle=1"):
        e1 = cg.BatchEnv(TEAMS, n, seed=SEED + 11, agent_seat=agent, threads=4)
        e2 = cg.BatchEnv(TEAMS, n, seed=SEED + 11, agent_seat=agent)
        rng = random.Random(7)
        for step in range(120):
            seat, _ = e1._e.pending()
            _, _, m = e1._e.observe()
            learner = [rng.choice(_legal(m, g)) if seat[g] == agent[g] else 999 for g in range(n)]
            e1.act(learner, opponent=name, opponent_seed=5)
            opp = e2.builtin_actions(name, seed=5)
            s2, _ = e2._e.pending()
            e2.act([learner[g] if s2[g] == agent[g] else opp[g] for g in range(n)])
            assert e1._e.observe() == e2._e.observe() and e1._e.results() == e2._e.results(), (name, step)
        assert e1.games_done > 5, (name, e1.games_done)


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
