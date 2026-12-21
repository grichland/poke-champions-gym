"""Weighted teams, build alternatives and brings (docs/guide.md, "Weighted teams, build alternatives and
brings"): a team object may carry "weight", members with "builds" (drawn jointly per game, reported by
team_builds), and "brings" (picker="observed", lookahead's seenweight). A file without them plays exactly
the games of a plain file (test_teams_builtin.py's golden digests).
Plain-script mode: PYTHONPATH=python python python/tests/test_request_o.py"""

import copy
import importlib.util
import json
import os
import sys
import tempfile
from pathlib import Path

import champions_gym as cg
from champions_gym import neural as N
from champions_gym import neural_examples as E

ROOT = Path(__file__).resolve().parents[2]
FIXTURE = ROOT / "env" / "tests" / "data" / "seen_teams_o.json"


def _load(path):
    with open(path, encoding="utf-8") as f:
        return json.load(f)


def _write(teams):
    fd, path = tempfile.mkstemp(suffix=".json", prefix="cg-o-")
    with os.fdopen(fd, "w", encoding="utf-8") as f:
        json.dump(teams, f)
    return path


def _raises(exc, f, *a, **kw):
    try:
        f(*a, **kw)
    except exc as e:
        return str(e)
    raise AssertionError("no %s" % exc.__name__)


def _module(path, name):
    spec = importlib.util.spec_from_file_location(name, ROOT / path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def _alt_team(team, i0, i1):
    """The team with member 0 holding two builds (its own item and member 1's) and member 1 two (its own and
    member 0's): the only combinations with distinct items are (0, 0) at 0.5 x 0.8 and (1, 1) at 0.5 x 0.2."""
    t = copy.deepcopy(team)
    a, b = t[0], t[1]
    t[0] = {"species": a["species"], "builds": [dict(a, share=0.5), dict(a, item=i1, share=0.5)]}
    t[1] = {"species": b["species"], "builds": [dict(b, share=8), dict(b, item=i0, share=2)]}
    return t


def test_file_weights_draw_in_proportion():
    teams = _load(cg.TEAMS)[:4]
    w = [1.0, 3.0, 0.0, 4.0]
    path = _write([{"id": "t%d" % i, "weight": w[i], "team": t} for i, t in enumerate(teams)])
    try:
        n, counts = 0, [0, 0, 0, 0]
        for seed in range(4):
            env = cg.BatchEnv(path, 400, seed=seed)
            assert env.team_file_weights == w
            ids = env.team_ids()
            for g in range(env.games):
                counts[int(ids[g, 0])] += 1
                assert int(ids[g, 0]) != 2 and int(ids[g, 1]) != 2
                n += 1
            names = env.team_ids_str()
            assert names[0] == ("t%d" % ids[0, 0], "t%d" % ids[0, 1])
        for i in range(4):
            assert abs(counts[i] / n - w[i] / 8) < 0.03, counts
        # team_weights replaces them: team 2 drawn
        env = cg.BatchEnv(path, 200, seed=1, team_weights=[1, 1, 1, 1])
        assert any(int(env.team_ids()[g, 0]) == 2 for g in range(200))
        # filters first, then the weights; a zero total is an error
        dated = _write([{"date": "2026-12-0%d" % (1 + i), "weight": [1, 1, 0, 0][i], "team": t} for i, t in enumerate(teams)])
        try:
            msg = _raises(cg.CGError, cg.BatchEnv, dated, 2, since="2026-12-03")
            assert "weight 0" in msg, msg
            # an explicit team_weights replaces them: the file's zero total is not checked
            env = cg.BatchEnv(dated, 64, since="2026-12-03", team_weights=[1, 1, 1, 1])
            assert env.team_count == 2 and {int(x) for x in env.team_ids()[:, 0]} == {0, 1}
            assert "only team 1" in _raises(cg.CGError, cg.BatchEnv, dated, 2, recent=3)
            assert cg.BatchEnv(dated, 2, recent=4).team_count == 4
        finally:
            os.remove(dated)
        # play_games and neural.evaluate draw by the file's weights too
        r = cg.play_games("random", "random", 12, teams=path, seed=3, batch=12)
        assert all(2 not in g.team_ids and g.team_names[0] is not None for g in r.games)
        res = N.evaluate(E.UniformPolicy(), "random", games=8, seed=13, batch=8, threads=1, teams=path, record=True)
        assert len(res.teams) == 8 and all(2 not in t["team_ids"] for t in res.teams)
    finally:
        os.remove(path)


def test_alternatives_are_drawn_and_reported():
    pool = _load(cg.TEAMS)
    t0 = pool[0]
    path = _write([{"id": "alt", "team": _alt_team(t0, t0[0]["item"], t0[1]["item"])}, pool[1], pool[2]])
    try:
        n, errs, more = cg.check_teams(path, details=True)
        assert (n, errs) == (3, []) and more == {"weighted": False, "alternatives": 1, "brings": 0}
        ones = total = 0
        for seed in range(6):
            env = cg.BatchEnv(path, 300, seed=seed, threads=2)
            b, ids, names = env.team_builds(), env.team_ids(), env.team_ids_str()
            assert tuple(b.shape) == (300, 2, 6)
            for g in range(300):
                for s in (0, 1):
                    if int(ids[g, s]) == 0:
                        assert names[g][s] == "alt"
                        x = [int(v) for v in b[g, s]]
                        assert x[0] == x[1] and x[2:] == [-1] * 4, x
                        ones += x[0]
                        total += 1
                    else:
                        assert names[g][s] is None and [int(v) for v in b[g, s]] == [-1] * 6
        assert total > 1000 and abs(ones / total - 0.2) < 0.03, (ones, total)
        # the same seed draws the same builds for any thread count
        a, c = cg.BatchEnv(path, 64, seed=9, threads=1), cg.BatchEnv(path, 64, seed=9, threads=4)
        for _ in range(60):
            assert a._e.team_builds() == c._e.team_builds()
            acts = a.builtin_actions("max_damage", seed=1)
            a.act(acts)
            c.act(acts)
            ea, ec = a.ended_teams(), c.ended_teams()
            assert ea.team_ids_str == ec.team_ids_str and a._e.ended_teams() == c._e.ended_teams()
            done = a.results().done
            for g in range(64):
                if done[g]:
                    assert int(ea.team_ids[g, 0]) != int(ea.team_ids[g, 1])
                else:
                    assert ea.team_ids_str[g] == (None, None)
    finally:
        os.remove(path)


def test_bad_alternatives_are_reported():
    pool = _load(cg.TEAMS)
    t0 = pool[0]
    bad = copy.deepcopy(t0)
    first = t0[0]["moves"][0]
    bad[0] = {"species": t0[0]["species"], "builds": [dict(t0[0], share=1), dict(t0[0], moves=t0[0]["moves"][1:], share=1)],
              "confirmed": {"moves": [first], "item": None, "ability": None}}
    clash = copy.deepcopy(t0)
    clash[0] = {"species": t0[0]["species"], "builds": [dict(t0[0], item=t0[1]["item"])]}
    def with_conf(conf):
        t = copy.deepcopy(t0)
        t[0] = {"species": t0[0]["species"], "builds": [dict(t0[0], share=1)], "confirmed": conf}
        return t

    many = copy.deepcopy(t0)
    many[0] = {"species": t0[0]["species"], "builds": [dict(t0[0], share=1)] * 128}
    path = _write([bad, clash, pool[1], pool[2], with_conf("x"), with_conf({"moves": first}), many])
    try:
        n, errs = cg.check_teams(path)
        assert n == 2 and [e[0] for e in errs] == [0, 1, 4, 5, 6], errs
        assert "confirmed move" in errs[0][1] and "six distinct items" in errs[1][1], errs
        assert "confirmed is not an object" in errs[2][1] and "confirmed moves is not a list" in errs[3][1], errs
        assert "128 builds (at most 127)" in errs[4][1], errs
        probs = cg.team_problems(path, "regmd-singles")
        assert any(k == "confirmed" and "build 1" in m for k, m in probs[0]), probs[0]
        assert any(k == "item clause" for k, _ in probs[1]), probs[1]
        assert any(k == "confirmed" and m.endswith("confirmed is not an object") for k, m in probs[4]), probs[4]
        assert any(k == "confirmed" and m.endswith("confirmed moves is not a list") for k, m in probs[5]), probs[5]
        assert any(k == "builds" and "128 builds (at most 127)" in m for k, m in probs[6]), probs[6][:3]
        # tools/data/check_team.py finds the same problems
        CT = _module("tools/data/check_team.py", "check_team")
        rs = CT.Ruleset("regmd-singles", ROOT / "data" / "ids.json", CT.GENERATED)
        for i, t in enumerate(_load(path)):
            assert sorted(rs.check_team(t)) == sorted(tuple(x) for x in probs[i]), i
        msg = _raises(ValueError, cg.BatchEnv, path, 2, strict_teams=True)
        assert "confirmed" in msg
    finally:
        os.remove(path)


def test_the_real_export():
    """A ladder export of the live-play client (env/tests/data/seen_teams_o.json): it reads, its checks agree between the
    Rust checker and check_team.py, check_export.py reports it, and lookahead's notes count its sightings."""
    raw = _load(FIXTURE)
    n, errs, dates, more = cg.check_teams(str(FIXTURE), dates=True, details=True)
    assert (n, errs) == (151, []) and more == {"weighted": False, "alternatives": 151, "brings": 150}
    assert dates["dated"] == 151
    probs = cg.team_problems(str(FIXTURE), "regmd-singles")
    CT = _module("tools/data/check_team.py", "check_team")
    rs = CT.Ruleset("regmd-singles", ROOT / "data" / "ids.json", CT.GENERATED)
    for i, t in enumerate(raw[:40]):
        assert sorted(rs.check_team(t)) == sorted(tuple(x) for x in probs[i]), i
    CE = _module("tools/pools/check_export.py", "check_export")
    pool_teams, pool_sets = CE.pool_index(cg.TEAMS)
    r = CE.check_file(str(FIXTURE), "regmd-singles", pool_teams, pool_sets, {})
    assert r["teams"] == 151 and r["alternatives"] == 151 and r["brings"] == 150
    assert r["accepted"] + len(r["rejected"]) == 151
    assert "with recorded brings: 150" in CE.report(r, 3)
    # the observed picker over the export: games start, the seat's picks among a recorded bring when it has one
    env = cg.BatchEnv(str(FIXTURE), 32, seed=4, picker=("observed", "observed:tower"))
    assert env.picker == ("observed", "observed:tower")
    for g in range(32):
        b = env.battle(g, 0)
        tid = int(env.team_ids()[g, 0])
        brought = [set(x["brought"]) for x in raw[tid].get("brings", [])]
        picks = set(int(i) for i in b.picks if i is not None)
        assert not brought or any(s <= picks for s in brought), (tid, picks, brought)
    _raises(ValueError, cg.BatchEnv, str(FIXTURE), 2, picker="observed:manual")
    _raises(ValueError, cg.BatchEnv, str(FIXTURE), 2, picker="observed:nobody")


def test_seenweight_option():
    assert "seenweight" in _raises(cg.CGError, cg.BuiltinPlayer, "lookahead@seenweight=-1")
    cg.BuiltinPlayer("lookahead@seenweight=5")


if __name__ == "__main__":
    for name, f in list(globals().items()):
        if name.startswith("test_") and callable(f):
            f()
            print("ok", name)
    sys.exit(0)
