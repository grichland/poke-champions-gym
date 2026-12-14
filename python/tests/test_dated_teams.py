"""Dated teams and the filter to the most recent (pcsa request N): a team may be an object
{"date", "source", "id", "team"}; BatchEnv, DoublesEnv, play_games and check_teams take recent= and since=.
Plain-script mode: PYTHONPATH=python python python/tests/test_dated_teams.py"""

import json
import os
import struct
import sys
import tempfile

import champions_gym as cg


def _load(path):
    with open(path, encoding="utf-8") as f:
        return json.load(f)


def _write(teams):
    fd, path = tempfile.mkstemp(suffix=".json", prefix="cg-dated-")
    with os.fdopen(fd, "w", encoding="utf-8") as f:
        json.dump(teams, f)
    return path


def _dated(teams, dates):
    """The teams as objects, dated by `dates` (None: left a plain list)."""
    out = []
    for i, (t, d) in enumerate(zip(teams, dates)):
        out.append(t if d is None else {"date": d, "source": "pcsa-ladder", "id": "battle-%d" % i, "team": t})
    return out


def _run(env, steps):
    for _ in range(steps):
        env.act(env.builtin_actions("max_damage", seed=1))


def test_both_formats_read_alike():
    teams = _load(cg.TEAMS)[:30]
    plain, dated = _write(teams), _write(_dated(teams, ["2026-12-%02d" % (1 + i % 5) for i in range(30)]))
    try:
        assert cg.check_teams(plain) == cg.check_teams(dated) == (30, [])
        assert cg.check_teams(plain, ruleset="regmd-singles") == cg.check_teams(dated, ruleset="regmd-singles")
        assert cg.team_problems(plain, "regmd-singles") == cg.team_problems(dated, "regmd-singles")
        a, b = cg.BatchEnv(plain, 4, seed=3), cg.BatchEnv(dated, 4, seed=3)
        assert a.team_count == b.team_count == 30 and a.team_file_index == b.team_file_index
        assert a.team_dates == [None] * 30 and b.team_dates[0] == "2026-12-01"
        _run(a, 30)
        _run(b, 30)
        assert a._e.observe() == b._e.observe() and a._e.results() == b._e.results()
    finally:
        os.remove(plain)
        os.remove(dated)


def test_check_teams_reports_dates():
    teams = _load(cg.TEAMS)[:6]
    path = _write(_dated(teams, ["2026-12-03", None, "2026-12-05T01:34:08", "2026-12-01", None, "2026-12-04"]))
    try:
        n, errs, d = cg.check_teams(path, dates=True)
        assert (n, errs) == (6, [])
        assert d == {"dated": 4, "undated": 2, "first": "2026-12-01", "last": "2026-12-05T01:34:08", "filtered": 0}
        n, _, d = cg.check_teams(path, recent=2, dates=True)
        assert n == 2 and d["first"] == "2026-12-04" and d["filtered"] == 4
        n, _, d = cg.check_teams(path, since="2026-12-03", dates=True)
        assert n == 3 and d["undated"] == 0
        # the shipped pool (0.9.0.dev21): 869 undated teams, then 990 dated pcsa-ladder teams of 4-14 Dec 2026 and
        # 26 dated op.gg teams of 2-7 Dec (0.9.0.dev20's pool (1,550 teams): 655 ladder teams of 4-11 Dec, 681 dated;
        # 0.9.0.dev17's pool (1,385 teams): 490 ladder teams of 4-9 Dec, 516 dated)
        n, _, d = cg.check_teams(cg.TEAMS, dates=True)
        assert n == 1885 and d == {"dated": 1016, "undated": 869, "first": "2026-12-02", "last": "2026-12-14", "filtered": 0}
        n, _, d = cg.check_teams(cg.TEAMS, recent=1016, dates=True)
        assert n == 1016 and d == {"dated": 1016, "undated": 0, "first": "2026-12-02", "last": "2026-12-14", "filtered": 869}
        bad = _write([{"date": "5 Dec", "team": teams[0]}] + teams[1:])
        try:
            n, errs = cg.check_teams(bad)
            assert n == 5 and errs[0][0] == 0 and "ISO date" in errs[0][1], errs
        finally:
            os.remove(bad)
    finally:
        os.remove(path)


def test_batch_env_keeps_the_most_recent():
    teams = _load(cg.TEAMS)[:10]
    dates = [None, "2026-12-04", "2026-12-01", None, "2026-12-05", "2026-12-04", "2026-11-20", None, "2026-12-02", "2026-12-03"]
    path = _write(_dated(teams, dates))
    try:
        e = cg.BatchEnv(path, 4, seed=1, recent=3)
        assert e.team_count == 3 and e.team_file_index == [1, 4, 5] and e.team_filtered == 7
        assert e.team_dates == ["2026-12-04", "2026-12-05", "2026-12-04"]
        _run(e, 200)
        raw = e._e.team_ids()
        assert set(struct.unpack("<%dI" % (len(raw) // 4), raw)) <= {0, 1, 2}
        s = cg.BatchEnv(path, 2, seed=1, since="2026-12-03")
        assert s.team_file_index == [1, 4, 5, 9]
        # weights stay one per team in the file
        w = cg.BatchEnv(path, 2, seed=1, recent=3, team_weights=[1.0] * 10)
        assert w.team_count == 3
        # a bad value is refused (ValueError), and so is a filter that leaves fewer than two teams
        for kw, exc in (({"recent": 0}, ValueError), ({"since": "December"}, ValueError), ({"recent": 1}, Exception), ({"since": "2027-01-01"}, Exception)):
            try:
                cg.BatchEnv(path, 2, seed=1, **kw)
            except exc as e:
                assert "recent" in str(e) or "since" in str(e), e
                continue
            raise AssertionError(kw)
        # no filter: as read
        n = cg.BatchEnv(path, 2, seed=1)
        assert n.team_count == 10 and n.team_filtered == 0
    finally:
        os.remove(path)


def test_shipped_pool_unchanged_without_a_filter():
    a = cg.BatchEnv(None, 3, seed=11)
    dated = [t["date"] for t in _load(cg.TEAMS) if isinstance(t, dict)]
    assert len(dated) == 1016 and set(dated) == {"2026-12-%02d" % d for d in range(2, 15)}
    assert a.team_count == 1885 and a.team_filtered == 0 and a.team_dates == [None] * 869 + dated
    s = cg.BatchEnv(None, 3, seed=11, since="2026-12-02")
    assert s.team_count == 1016 and s.team_file_index == list(range(869, 1885)) and s.team_filtered == 869
    b = cg.BatchEnv(None, 3, seed=11, recent=None, since=None)
    _run(a, 40)
    _run(b, 40)
    assert a._e.observe() == b._e.observe()


def test_play_games_doubles_and_lookahead_take_the_filter():
    teams = _load(cg.TEAMS)[:8]
    path = _write(_dated(teams, ["2026-12-0%d" % (1 + i) for i in range(8)]))
    try:
        r = cg.play_games("lookahead@depth=1,worlds=2,recent=3", "max_damage", 2, teams=path, recent=4)
        assert len(r.games) == 2
    finally:
        os.remove(path)
    dteams = _load(cg.DOUBLES_TEAMS)[:6]
    dpath = _write(_dated(dteams, [None, "2026-12-01", "2026-12-02", "2026-12-03", None, None]))
    try:
        d = cg.DoublesEnv(dpath, 2, seed=1, recent=2)
        assert d.team_count == 2 and d.team_dates == ["2026-12-02", "2026-12-03"] and d.team_filtered == 4
    finally:
        os.remove(dpath)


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
