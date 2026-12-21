"""Tests of the replay environment (`DoublesReplays`, docs/doubles-interface.md section 5.4) on a small set of
engine games written by the bench tool `doubles_replay_check --write-set`. Run with pytest, or as a plain
script: PYTHONPATH=python python python/tests/test_doubles_replays.py
Every test skips with its reason when numpy, the bench tool or its set is missing."""

import gzip
import os
import shutil
import subprocess
import sys
import tempfile

import champions_gym as cg

try:
    import numpy as np
except ImportError:  # pragma: no cover
    np = None

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, "..", ".."))
TEAMS = os.path.join(ROOT, "python", "champions_gym", "data", "teams_doubles.json")
GAMES = 12
_SET = {}


class Skipped(Exception):
    """A skip in plain-script mode when pytest is not installed."""


def skip(why):
    try:
        import pytest
    except ImportError:
        raise Skipped(why) from None
    pytest.skip(why)


def the_set():
    """The folder of a small set of engine games (made once per process), or a skip."""
    if np is None:
        skip("numpy is not installed")
    if "dir" in _SET:
        return _SET["dir"]
    exe = os.path.join(ROOT, "target", "release", "doubles_replay_check" + (".exe" if os.name == "nt" else ""))
    if not os.path.isfile(exe):
        skip("the bench tool doubles_replay_check is not built (cargo build --release -p bench)")
    d = os.path.join(tempfile.mkdtemp(prefix="cg-replays-"), "set")
    subprocess.run([exe, "--games", str(GAMES), "--teams", TEAMS, "--hp", "public", "--seed", "3", "--write-set", d],
                   capture_output=True, text=True, timeout=300)
    if not os.path.isfile(os.path.join(d, "games.jsonl")):
        skip("the bench tool wrote no set")
    _SET["dir"] = d
    return d


def raises(f, *words):
    try:
        f()
    except cg.CGError as e:
        for w in words:
            assert w in str(e), (w, str(e))
        return str(e)
    raise AssertionError("no CGError")


def copy_set(name):
    src = the_set()
    dst = os.path.join(os.path.dirname(src), name)
    shutil.rmtree(dst, ignore_errors=True)
    shutil.copytree(src, dst)
    return dst


def whole_run(r, seat=None):
    """Every batch of a run to the end: (observation copies, label copies, results copies)."""
    batches = []
    obs = lab = None
    for _ in range(10000):
        _, kind = r.pending()
        obs = r.observe_open(seat=seat, out=obs)
        lab = r.labels(out=lab)
        batches.append((tuple(np.array(x, copy=True) for x in obs), tuple(np.array(x, copy=True) for x in lab),
                        tuple(np.array(x, copy=True) for x in r.results())))
        if (np.asarray(kind) == 255).all():
            return batches
        r.step()
    raise AssertionError("the run did not end")


def same(a, b):
    return len(a) == len(b) and all(x.tobytes() == y.tobytes() for p, q in zip(a, b) for u, v in zip(p, q) for x, y in zip(u, v))


def test_shapes_checks_and_labels():
    r = cg.DoublesReplays(the_set(), threads=2)
    g = r.games
    assert g >= 1 and len(r) == g
    spec = cg.doubles_open_spec()["arrays"]
    lspec = cg.replays.replay_labels_spec()
    done = np.zeros(g, dtype=int)
    for obs, lab, res in whole_run(r):
        for name, x in zip(cg.DoublesOpenObs._fields, obs):
            assert x.shape == (g,) + spec[name][0] and str(x.dtype) == spec[name][1], name
        for name, x in zip(cg.ReplayLabels._fields, lab):
            assert x.shape == (g,) + lspec[name][0] and str(x.dtype) == lspec[name][1], name
        cg.doubles_open_check(obs)
        o, l = cg.DoublesOpenObs(*obs), cg.ReplayLabels(*lab)
        done += res[0]
        for i in range(g):
            if o.kind[i] == 255:
                assert all(not np.asarray(x[i]).any() for name, x in zip(o._fields, o) if name != "kind"), i
                assert l.pair[i] == -1 and all(not np.asarray(x[i]).any() for name, x in zip(l._fields, l) if name != "pair")
                continue
            assert o.kind[i] in (1, 2) and o.pending[i] == 1 and o.has_decision[i] == 1
            m = o.pair_mask[i].astype(bool)
            la, ra = l.left_allowed[i].astype(bool), l.right_allowed[i].astype(bool)
            assert not (la & ~m.any(axis=1)).any() and not (ra & ~m.any(axis=0)).any()
            assert (la[:, None] & ra[None, :] & m).any()
            if l.pair[i] != -1:
                lo, ro = divmod(int(l.pair[i]), 45)
                assert la.sum() == 1 and ra.sum() == 1 and la[lo] and ra[ro] and m[lo, ro]
            else:
                assert not (la.sum() == 1 and ra.sum() == 1)
            assert l.outcome[i] in (-1, 0, 1) and set(np.unique(l.completed[i])) <= {0, 1}
    assert (done == 1).all()
    rep = r.report()
    assert rep["games_kept"] == g and rep["games_read"] == g + sum(len(v) for v in rep["left_out"].values())
    assert sum(rep["decisions"].values()) == sum(rep["classes"].values())
    assert set(r.left_out) == set(rep["left_out"])
    assert r.episodes.dtype == np.uint64 and r.held_out.dtype == np.uint8 and r.team_ids().shape == (g, 2)
    assert r.cut_causes() == [None] * g


def test_other_seat():
    r = cg.DoublesReplays(the_set())
    seat, kind = r.pending()
    for s in (0, 1):
        o = r.observe_open(seat=s)
        cg.doubles_open_check(o)
        live = np.asarray(kind) != 255
        assert (o.seat[live] == s).all()
        assert ((o.pending[live] == 1) == (np.asarray(seat)[live] == s)).all()
        assert (o.kind[live] == np.asarray(kind)[live]).all()


def test_gz_and_plain_equal():
    gz = copy_set("gz")
    with open(os.path.join(gz, "games.jsonl"), "rb") as f, gzip.open(os.path.join(gz, "games.jsonl.gz"), "wb") as g:
        g.write(f.read())
    os.remove(os.path.join(gz, "games.jsonl"))
    assert same(whole_run(cg.DoublesReplays(the_set())), whole_run(cg.DoublesReplays(gz)))


def test_threads_equal():
    assert same(whole_run(cg.DoublesReplays(the_set(), threads=1)), whole_run(cg.DoublesReplays(the_set(), threads=4)))
    a, b = cg.DoublesReplays(the_set(), threads=1), cg.DoublesReplays(the_set(), threads=4)
    assert a.report() == b.report()


def test_reset_gives_the_first_batch_again():
    r = cg.DoublesReplays(the_set(), threads=2)
    first = whole_run(r)[0]
    r.reset()
    for _ in range(3):
        r.step()
    r.reset()
    again = (tuple(np.array(x) for x in r.observe_open()), tuple(np.array(x) for x in r.labels()), first[2])
    assert same([first], [again])
    assert r.episodes.tolist() == cg.DoublesReplays(the_set()).episodes.tolist()


def test_select():
    full = cg.DoublesReplays(the_set())
    eps = full.episodes.tolist()
    pick = [eps[-1], eps[0]]
    r = cg.DoublesReplays(the_set(), games=pick)
    assert r.episodes.tolist() == pick
    rows_full, rows_sub = {}, {}
    for run, store in ((whole_run(full), rows_full), (whole_run(r), rows_sub)):
        for obs, lab, _ in run:
            o = cg.DoublesOpenObs(*obs)
            for i in range(len(o.kind)):
                if o.kind[i] != 255:
                    key = (int(o.episode[i]), int(o.decision[i]))
                    store[key] = b"".join(np.asarray(x[i]).tobytes() for n, x in zip(o._fields, o) if n != "slot") + \
                        b"".join(np.asarray(x[i]).tobytes() for x in lab)
    assert rows_sub and all(rows_full[k] == v for k, v in rows_sub.items())
    assert {k[0] for k in rows_sub} == set(pick)
    raises(lambda: cg.DoublesReplays(the_set(), games=[0, 0]), "index 0", "twice")
    raises(lambda: cg.DoublesReplays(the_set(), games=[10**6]), "index 1000000")
    raises(lambda: cg.DoublesReplays(the_set(), games=[-1]), "index -1")
    raises(lambda: cg.DoublesReplays(the_set(), games=["a"]), "games")


def test_errors():
    raises(lambda: cg.DoublesReplays(the_set(), threads=0), "threads")
    d = copy_set("broken")
    with open(os.path.join(d, "games.jsonl"), encoding="utf-8") as f:
        lines = f.read().splitlines()
    import json

    rec = json.loads(lines[1])
    del rec["winner"]
    lines[1] = json.dumps(rec)
    with open(os.path.join(d, "games.jsonl"), "w", encoding="utf-8") as f:
        f.write("\n".join(lines) + "\n")
    raises(lambda: cg.DoublesReplays(d), "game 1 of the set: no key 'winner'")
    rec["winner"] = 0.5
    lines[1] = json.dumps(rec)
    with open(os.path.join(d, "games.jsonl"), "w", encoding="utf-8") as f:
        f.write("\n".join(lines) + "\n")
    raises(lambda: cg.DoublesReplays(d), "game 1 of the set", "winner")
    m = copy_set("no-ruleset")
    with open(os.path.join(m, "manifest.json"), "w", encoding="utf-8") as f:
        f.write('{"games": 1}\n')
    raises(lambda: cg.DoublesReplays(m), "ruleset")
    with open(os.path.join(m, "manifest.json"), "w", encoding="utf-8") as f:
        f.write('{"ruleset": "no-such-ruleset"}\n')
    raises(lambda: cg.DoublesReplays(m), "DoublesReplays")
    t = copy_set("teams-not-a-list")
    with open(os.path.join(t, "teams.json"), "w", encoding="utf-8") as f:
        f.write('{"a": 1}\n')
    raises(lambda: cg.DoublesReplays(t), "DoublesReplays")
    os.remove(os.path.join(t, "teams.json"))
    raises(lambda: cg.DoublesReplays(t), "teams.json")
    g = copy_set("no-games")
    os.remove(os.path.join(g, "games.jsonl"))
    raises(lambda: cg.DoublesReplays(g), "games.jsonl")
    r = cg.DoublesReplays(the_set())
    raises(lambda: r.observe_open(out=cg.new_doubles_open_obs(r.games + 1)), "rows")
    raises(lambda: r.labels(out=cg.new_replay_labels(r.games + 1)), "left_allowed")
    raises(lambda: r.observe_open(seat=2), "seat")


def test_turn_check():
    r = cg.DoublesReplays(the_set(), threads=2)
    t = r.turn_check(8, 1)
    n = len(t["kind"])
    assert n > 0 and all(len(t[k]) == n for k in ("game", "episode", "step", "turn", "outcome", "hp_no_interval"))
    assert set(np.unique(t["outcome"]).tolist()) <= set(t["outcomes"])
    assert t["outcomes"][0] == "inside"
    t1 = cg.DoublesReplays(the_set(), threads=1).turn_check(8, 1)
    assert all(np.asarray(t[k]).tobytes() == np.asarray(t1[k]).tobytes() for k in t if k != "outcomes")


if __name__ == "__main__":
    tests = [(n, f) for n, f in sorted(globals().items()) if n.startswith("test_") and callable(f)]
    failed = skipped = 0
    for name, f in tests:
        try:
            f()
            print("PASS", name)
        except KeyboardInterrupt:
            raise
        except BaseException as e:  # report every test; a skip (pytest's or ours) is not a failure
            if type(e).__name__ == "Skipped":
                skipped += 1
                print("SKIP", name, e)
                continue
            failed += 1
            print("FAIL", name, type(e).__name__, e)
    print("%d passed, %d failed, %d skipped" % (len(tests) - failed - skipped, failed, skipped))
    sys.exit(1 if failed else 0)
