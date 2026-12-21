"""Guessed versions of the other side at a decision (`champions_gym.doubles_versions`), on a small set of engine
games written by the bench tool `doubles_replay_check`: the calls of the cells, the arrays, the history, the
given mask, the refusals, the tables object and its kept replays, and the errors."""

import json
import os
import subprocess
import tempfile

import champions_gym as cg

try:
    import numpy as np
except ImportError:  # pragma: no cover
    np = None

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, "..", ".."))
TEAMS = os.path.join(ROOT, "python", "champions_gym", "data", "teams_doubles.json")
_SET = {}


class Skipped(Exception):
    """A skip in plain-script mode when pytest is not installed."""


def skip(why):
    """A skip, or a failure when CG_REQUIRE_BENCH_TOOLS=1 says the bench tools must be there."""
    if os.environ.get("CG_REQUIRE_BENCH_TOOLS") == "1":
        raise AssertionError("CG_REQUIRE_BENCH_TOOLS=1 and " + why)
    try:
        import pytest
    except ImportError:
        raise Skipped(why) from None
    pytest.skip(why)


def the_set():
    """(records, teams, ruleset) of a small set of engine games (made once per process), or a skip."""
    if np is None:
        skip("numpy is not installed")
    if "set" in _SET:
        return _SET["set"]
    exe = os.path.join(ROOT, "target", "release", "doubles_replay_check" + (".exe" if os.name == "nt" else ""))
    if not os.path.isfile(exe):
        skip("the bench tool doubles_replay_check is not built (cargo build --release -p bench)")
    d = os.path.join(tempfile.mkdtemp(prefix="cg-versions-"), "set")
    subprocess.run([exe, "--games", "8", "--teams", TEAMS, "--hp", "public", "--seed", "5", "--write-set", d],
                   capture_output=True, text=True, timeout=300)
    if not os.path.isfile(os.path.join(d, "games.jsonl")):
        skip("the bench tool wrote no set")
    with open(os.path.join(d, "games.jsonl")) as f:
        recs = [json.loads(x) for x in f if x.strip()]
    with open(os.path.join(d, "teams.json")) as f:
        teams = json.load(f)
    with open(os.path.join(d, "manifest.json")) as f:
        ruleset = json.load(f)["ruleset"]
    _SET["set"] = (recs, teams, ruleset)
    return _SET["set"]


def raises(f, *words):
    try:
        f()
    except cg.CGError as e:
        for w in words:
            assert w in str(e), (w, str(e))
        return
    raise AssertionError("no CGError")


def first_versions(decision=1, seat=0, **kw):
    """Versions of the first game that has them at `decision` of `seat`; (versions, record, team)."""
    recs, teams, ruleset = the_set()
    for r in recs:
        team = teams[r["teams"][seat]]
        try:
            v = cg.doubles_versions(r["lines"], seat, ruleset, team, decision=decision, **kw)
        except cg.CGError as e:
            if "leads" in str(e) or "asked" in str(e) or "single_pair" in str(e):
                continue
            raise
        return v, r, team
    skip("no game with that decision")


def test_the_calls_of_the_cells_and_the_arrays():
    v, _, _ = first_versions(decision=1, seat=0)
    n = len(v)
    assert n >= 1
    assert v.weights.shape == (n,) and abs(float(v.weights.sum()) - 1.0) < 1e-5
    assert v.their_four.shape == (n, 4) and v.their_seen.shape == (n, 6)
    assert v.build_kind.shape == (n, 6) and set(np.unique(v.build_kind)) <= {0, 1, 2, 3}
    assert v.evidence.shape == (n, 6, 5) and v.cands_left.shape == (6,)
    assert v.version_hash.shape == (n,) and len(v.names()) == n
    assert v.rejected == []
    assert list(v.origin.game) == list(range(n))
    seat, kind = v.pending()
    assert set(seat.tolist()) == {0}
    obs = v.observe_open()
    cg.doubles_open_check(obs)
    assert set(obs.slot.tolist()) == set(range(n))
    assert set(obs.decision.tolist()) == {1}
    other = v.observe_open(seat=1)
    cg.doubles_open_check(other)
    assert (other.pending == 0).all()


def test_a_turn_is_played_through_expand_and_act_is_refused():
    recs, teams, ruleset = the_set()
    for d in range(0, 6):
        v, _, _ = first_versions(decision=d, seat=0)
        _, kind = v.pending()
        if (kind == 1).all():
            break
    else:
        skip("no turn decision found")
    obs = v.observe_open()
    p0 = np.array([[int(np.flatnonzero(m.reshape(-1))[0])] for m in obs.pair_mask], dtype=np.int32)
    other = v.observe_open(seat=1)
    p1 = np.array([[int(np.flatnonzero(m.reshape(-1))[0])] for m in other.pair_mask], dtype=np.int32)
    raises(lambda: v.act(p0[:, 0]), "through expand")
    child = v.expand(p0, p1, 7)
    assert isinstance(child, cg.DoublesCells) and len(child) == len(v)


def test_the_given_mask_only_takes_pairs_away():
    v, r, team = first_versions(decision=1, seat=0)
    obs = v.observe_open()
    legal = obs.pair_mask[0].reshape(-1)
    first = int(np.flatnonzero(legal)[0])
    mask = np.ones((45, 45), dtype=np.uint8)
    mask.reshape(-1)[first] = 0
    _, _, ruleset = the_set()
    w = cg.doubles_versions(r["lines"], 0, ruleset, team, decision=1, own_options=mask)
    o = w.observe_open()
    assert (o.pair_mask.reshape(len(w), -1)[:, first] == 0).all()
    p0 = np.full((len(w), 1), first, dtype=np.int32)
    p1 = np.full((len(w), 1), -1, dtype=np.int32)
    raises(lambda: w.expand(p0, np.zeros((len(w), 1), dtype=np.int32) + int(np.flatnonzero(w.observe_open(seat=1).pair_mask[0].reshape(-1))[0]), 1), "not offered")
    assert len(w.expand(p0, p1, 1)) == 0


def test_a_decision_with_one_pair_is_refused_by_name():
    from champions_gym.versions import SINGLE_PAIR
    assert SINGLE_PAIR == "single_pair" and cg.SINGLE_PAIR == SINGLE_PAIR and "SINGLE_PAIR" in cg.__all__
    v, r, team = first_versions(decision=1, seat=0)
    _, _, ruleset = the_set()
    one = np.zeros((45, 45), dtype=np.uint8)
    one.reshape(-1)[int(np.flatnonzero(v.observe_open().pair_mask[0].reshape(-1))[0])] = 1
    raises(lambda: cg.doubles_versions(r["lines"], 0, ruleset, team, decision=1, own_options=one), "single_pair")
    # every decision of the set: a refusal by name is one with a single pair, and no history entry has one
    recs, teams, _ = the_set()
    refused = 0
    for rec in recs:
        for seat in (0, 1):
            for d in range(40):
                try:
                    w = cg.doubles_versions(rec["lines"], seat, ruleset, teams[rec["teams"][seat]], decision=d)
                except cg.CGError as e:
                    if "single_pair" in str(e):
                        refused += 1
                        continue
                    if "decision" in str(e):
                        break
                    continue
                h = w.history(15).rows(seat, 0)
                assert all(int(m.sum()) >= 2 for m in h["pair_mask"])
                assert (w.observe_open().has_decision == 1).all()
    print("decisions refused as single_pair", refused)


def test_history_gives_our_earlier_decisions_and_none_of_theirs():
    v, _, _ = first_versions(decision=4, seat=0)
    h = v.history(3)
    rows = h.rows(0, 0)
    assert rows["decision"].tolist() == [1, 2, 3]
    assert rows["rows"].shape[0] == 3 and rows["pair_mask"].shape == (3, 45, 45)
    assert h.rows(0, 0, below=2)["decision"].tolist() == [0, 1]
    assert h.rows(1, 0)["decision"].shape == (0,)
    assert v.history(100).rows(0, 0)["decision"].tolist() == [0, 1, 2, 3]
    raises(lambda: h.rows(0, len(v)), "row")


def test_the_tables_object_keeps_finished_replays_for_the_same_input_only():
    v, r, team = first_versions(decision=1, seat=0)
    _, _, ruleset = the_set()
    t = cg.doubles_tables()
    a = cg.doubles_versions(r["lines"], 0, ruleset, team, decision=1, tables=t, key=5)
    assert a.cache_counts()[0] == 0
    b = cg.doubles_versions(r["lines"], 0, ruleset, team, decision=1, tables=t, key=5)
    assert b.cache_counts()[0] == len(b)
    for x, y in zip(a.observe_open(), b.observe_open()):
        assert np.array_equal(x, y)
    c = cg.doubles_versions(r["lines"], 0, ruleset, team, decision=2, tables=t, key=5)
    assert c.cache_counts()[0] == 0
    raises(lambda: cg.doubles_tables(builds=os.path.join(HERE, "no-such-file.json")), "no-such-file")


def test_the_errors_say_where():
    recs, teams, ruleset = the_set()
    r = recs[0]
    team = teams[r["teams"][0]]
    raises(lambda: cg.doubles_versions(r["lines"], 0, "no-such-ruleset", team), "ruleset")
    raises(lambda: cg.doubles_versions(r["lines"], 0, ruleset, team, decision=10000), "decision")
    raises(lambda: cg.doubles_versions(r["lines"], 0, ruleset, team, decision=0, versions=8, options="versions=16"), "versions")
    raises(lambda: cg.doubles_versions(r["lines"], 0, ruleset, team, decision=0, options="speed=1"), "options")
    raises(lambda: cg.doubles_versions(r["lines"], 0, ruleset, team, decision=0, own_options=np.zeros((3, 3))), "45")
    other = teams[r["teams"][1]]
    raises(lambda: cg.doubles_versions(r["lines"], 0, ruleset, other, decision=0), "own_team")
    raises(lambda: cg.doubles_versions(["not a line"], 0, ruleset, team), "line 0")


def test_versions_in_the_options_alone_is_the_setting():
    v, r, team = first_versions(decision=1, seat=0)
    _, _, ruleset = the_set()
    a = cg.doubles_versions(r["lines"], 0, ruleset, team, decision=1, options="versions=16")
    b = cg.doubles_versions(r["lines"], 0, ruleset, team, decision=1, versions=16)
    c = cg.doubles_versions(r["lines"], 0, ruleset, team, decision=1, versions=16, options="versions=16")
    assert a.names() == b.names() == c.names() and len(a) >= len(v)
    raises(lambda: cg.doubles_versions(r["lines"], 0, ruleset, team, decision=1, versions=8, options="versions=16"), "versions=16", "versions=8")


def test_the_argument_types_say_where():
    recs, teams, ruleset = the_set()
    r = recs[0]
    team = teams[r["teams"][0]]
    raises(lambda: cg.doubles_versions(r["lines"], 0, ruleset, team, tables="x"), "tables")
    raises(lambda: cg.doubles_versions(r["lines"], -1, ruleset, team), "seat -1")
    raises(lambda: cg.doubles_versions(r["lines"], 2, ruleset, team), "seat 2")
    raises(lambda: cg.doubles_versions("\n".join(r["lines"]), 0, ruleset, team), "lines")
    raises(lambda: cg.doubles_versions(7, 0, ruleset, team), "lines")
    raises(lambda: cg.doubles_versions(r["lines"], 0, ruleset, team, decision=-1), "decision -1")
    raises(lambda: cg.doubles_versions(r["lines"], 0, ruleset, team, versions=0), "versions 0")
    raises(lambda: cg.doubles_versions(r["lines"], 0, ruleset, team, key=-1), "key -1")
    raises(lambda: cg.doubles_versions(r["lines"], 0, ruleset, team, own_four=[0, 0, 1, 2]), "own_four", "repeats")
    raises(lambda: cg.doubles_versions(r["lines"], 0, ruleset, team, own_four=[0, 1, 2, 9]), "own_four")
    raises(lambda: cg.doubles_tables(builds=5), "builds")
    v, _, _ = first_versions(decision=1, seat=0)
    raises(lambda: v.history(-1), "depth")
    raises(lambda: v.history(3).rows(-1, 0), "seat")
    raises(lambda: v.history(3).rows(0, -1), "row")


if __name__ == "__main__":
    for name, f in sorted(globals().items()):
        if name.startswith("test_") and callable(f):
            try:
                f()
                print("ok", name)
            except Skipped as e:
                print("skipped", name, e)
