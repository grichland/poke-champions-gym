"""lookahead's rule masks from Python: the options by name, `rule_mask` on the Battles of self-played games (the
open actions are legal, never all closed, nothing at a replace request) and no closed action played by
`lookahead@rules=1`. Plain-script mode: PYTHONPATH=python python python/tests/test_masks.py (no numpy needed).
CG_SEED=<n> changes the seeds."""

import os
import sys

import champions_gym as cg

SEED = int(os.environ.get("CG_SEED", "0"))
PLAYER = "lookahead@depth=1,worlds=1,rules=1"


def _raises(exc, f, *a, **k):
    try:
        f(*a, **k)
    except exc as e:
        return str(e)
    raise AssertionError("no %s from %s" % (exc.__name__, getattr(f, "__name__", f)))


def test_names():
    for name in ("lookahead@rules=1", "lookahead@maxsame=2,nonull=1", "lookahead@rules=1,maxsame=4,mirrors=primarina+garchomp",
                 "lookahead@nofailstatus=1,noredundant=1,nodoubleprotect=1,nowasted=1,noboostko=1,maxboosts=2,maxheals=2"):
        cg.builtin_player(name)
    assert "unknown species" in _raises(cg.CGError, cg.builtin_player, "lookahead@mirrors=notamon")
    assert "need 0 or 1" in _raises(cg.CGError, cg.builtin_player, "lookahead@nonull=2")
    assert "0..255" in _raises(cg.CGError, cg.builtin_player, "lookahead@maxsame=x")


def test_rule_mask_on_played_games():
    turns = closed_any = 0
    rules = set()
    for k in range(12):
        _, decs = cg._cg.live_selfplay(cg.TEAMS, 9100 + SEED + k, PLAYER, "tower")
        for seq, battle, action in decs:
            if battle.kind not in (1, 2):
                continue
            legal = list(battle.mask)[: 11]
            open_, closed = cg.rule_mask(battle)
            assert len(open_) == 11
            for a, rule in closed:
                assert legal[a] and not open_[a], (a, rule)
                rules.add(rule)
            assert all(open_[a] <= legal[a] for a in range(11))
            assert any(open_) or not any(legal), "never all closed"
            assert open_[action], "a closed action was played: %d %s" % (action, closed)
            if battle.kind == 2:
                assert closed == [] and cg.rule_mask(battle, 2) == (legal, [])
            else:
                turns += 1
                closed_any += bool(closed)
                # with the rules off nothing is closed
                assert cg.rule_mask(battle, 1, "rules=0") == (legal, [])
    print("turn decisions %d, something closed at %d, rules seen %s" % (turns, closed_any, sorted(rules)))
    assert turns > 30 and closed_any > 0
    assert "need 0 or 1" in _raises(cg.CGError, cg.rule_mask, battle, 1, "rules=2")
    assert "kind" in _raises(cg.CGError, cg.rule_mask, battle, 0)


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
