"""Tests of the open observation of the per-seat doubles mode (`DoublesEnv.observe_open`,
`doubles_open_spec`, `doubles_open_check`; contracts/MODEL-DOUBLES-OPEN.md). Run with pytest, or as a plain
script: PYTHONPATH=python python python/tests/test_doubles_open.py
Tests that need numpy skip without it (`need_numpy`); the memoryview tests do not need it."""

import os
import random
import re
import subprocess
import sys

import champions_gym as cg

try:
    import numpy as np
except ImportError:  # pragma: no cover
    np = None


class Skipped(Exception):
    """A skip in plain-script mode when pytest is not installed."""


def need_numpy():
    """numpy, or the test is skipped when it is not installed."""
    if np is None:
        try:
            import pytest
        except ImportError:
            raise Skipped("numpy is not installed") from None
        pytest.importorskip("numpy")
    return np


HERE = os.path.dirname(os.path.abspath(__file__))
CONTRACT = os.path.join(HERE, "..", "..", "contracts", "MODEL-DOUBLES-OPEN.md")
PINNED_HASH = "038f226ea13a1f6a"
SHAPES = {
    "rows": (12, 219), "row_ids": (12, 11), "field": (59,), "positions": (4, 19), "pos_rows": (4,),
    "last": (12, 8), "last_ids": (12, 2), "context": (3,), "actions": (2, 45, 46), "action_ids": (2, 45),
    "pair_mask": (45, 45), "seat": (), "kind": (), "slot": (), "episode": (), "decision": (), "turn": (),
    "pending": (), "has_decision": (),
}
DTYPES = {
    "rows": "float32", "row_ids": "int32", "field": "float32", "positions": "float32", "pos_rows": "int32",
    "last": "float32", "last_ids": "int32", "context": "float32", "actions": "float32", "action_ids": "int32",
    "pair_mask": "uint8", "seat": "uint8", "kind": "uint8", "slot": "int32", "episode": "uint64",
    "decision": "int64", "turn": "uint16", "pending": "uint8", "has_decision": "uint8",
}


def seat_env(games, seed=0, **kw):
    return cg.DoublesEnv(None, games=games, seed=seed, per_seat=True, **kw)


def raises(f, *words):
    try:
        f()
    except cg.CGError as e:
        for w in words:
            assert w in str(e), (w, str(e))
        return str(e)
    raise AssertionError("no CGError")


def random_pairs(env, rng):
    return [rng.choice(env.legal_actions(g)) for g in range(env.games)]


def _copy(obs):
    return cg.DoublesOpenObs(*(np.array(x, copy=True) for x in obs))


def _same(a, b):
    return all(np.asarray(x).tobytes() == np.asarray(y).tobytes() for x, y in zip(a, b))


def test_spec_keys_shapes_and_hash():
    spec = cg.doubles_open_spec()
    assert set(spec) == {"interface", "arrays", "columns", "move_slot", "id_columns", "vocab", "types", "volatiles", "hash"}
    assert spec["interface"] == "D2"
    assert spec["hash"] == PINNED_HASH and re.fullmatch(r"[0-9a-f]{16}", spec["hash"])
    assert list(spec["arrays"]) == list(cg.DoublesOpenObs._fields)
    for name, (shape, dtype, lo, hi, what) in spec["arrays"].items():
        assert shape == SHAPES[name], name
        assert dtype == DTYPES[name], name
        assert lo <= hi and what, name
    assert set(spec["columns"]) == {"rows", "field", "positions", "last", "context", "actions"}
    for arr, cols in spec["columns"].items():
        at = 0
        for name, off, size, lo, hi, what in cols:
            assert off == at, (arr, name)
            assert size > 0 and lo < hi, (arr, name)
            at += size
        assert at == SHAPES[arr][-1], arr
    rows = {c[0]: c[1:3] for c in spec["columns"]["rows"]}
    assert rows["first_turn"] == (217, 1) and rows["protect_run"] == (218, 1)
    assert [c[0] for c in spec["columns"]["context"]] == ["turn", "replace_end", "replace_mid"]
    assert all(c[0] in ("row_ids", "last_ids") for c in spec["id_columns"])
    assert set(spec["vocab"]) == {"species", "moves", "items", "abilities", "row"} and spec["vocab"]["row"] == 12
    assert len(spec["types"]) == 18 and len(spec["volatiles"]) == 48
    # inside a move slot: contiguous, 27 wide, in the order of the contract
    slot = spec["move_slot"]
    assert [c[0] for c in slot] == ["known", "pp", "power", "accuracy", "priority", "spread", "category", "type"]
    at = 0
    for name, off, size, lo, hi, what in slot:
        assert off == at and size > 0 and lo < hi and what, name
        at += size
    assert at == 27 and rows["moves"] == (109, 4 * 27)
    # the old tables are the same for the shared arrays
    old = cg.doubles_obs_spec()["columns"]
    for arr in ("field", "positions", "last", "actions"):
        assert [c[:5] for c in spec["columns"][arr]] == [c[:5] for c in old[arr]], arr
    assert [c[:5] for c in spec["columns"]["rows"][:-2]] == [c[:5] for c in old["rows"]]
    assert spec["volatiles"] == cg.doubles_obs_spec()["volatiles"]
    for name in ("DoublesOpenObs", "doubles_open_spec", "doubles_open_check", "new_doubles_open_obs"):
        assert name in cg.__all__ and name in cg.doubles.__all__, name


def test_contract_holds_the_hash():
    # the contract ships with the repository: a missing file is a failure
    assert os.path.isfile(CONTRACT), CONTRACT
    text = open(CONTRACT, encoding="utf-8").read()
    assert "\nInterface D2," in text
    assert "spec hash `%s`" % cg.doubles_open_spec()["hash"] in text


def test_hash_equal_in_two_processes():
    code = "import champions_gym as cg; print(cg.doubles_open_spec()['hash'])"
    env = dict(os.environ)
    env["PYTHONPATH"] = os.path.join(HERE, "..") + os.pathsep + env.get("PYTHONPATH", "")
    out = subprocess.run([sys.executable, "-c", code], capture_output=True, text=True, timeout=120, env=env)
    assert out.returncode == 0, out.stderr
    assert out.stdout.strip() == cg.doubles_open_spec()["hash"]


def test_observe_open_seats_and_out():
    need_numpy()
    env = seat_env(24, seed=3, threads=4)
    rng = random.Random(3)
    for _ in range(25):
        seat, kind = env.pending()
        a = env.observe_open()
        cg.doubles_open_check(a)
        for name in cg.DoublesOpenObs._fields:
            x = getattr(a, name)
            assert x.shape == (24,) + SHAPES[name] and str(x.dtype) == DTYPES[name], name
        assert list(a.seat) == list(seat) and list(a.kind) == list(kind)
        assert list(a.slot) == list(range(24)) and all(a.pending == 1) and all(a.has_decision == 1)
        s0, s1 = env.observe_open(seat=0), env.observe_open(seat=1)
        cg.doubles_open_check(s0)
        cg.doubles_open_check(s1)
        assert all(s0.seat == 0) and all(s1.seat == 1)
        for g in range(24):
            mine = s0 if seat[g] == 0 else s1
            other = s1 if seat[g] == 0 else s0
            assert all(np.asarray(getattr(mine, f)[g]).tobytes() == np.asarray(getattr(a, f)[g]).tobytes() for f in cg.DoublesOpenObs._fields)
            assert other.pending[g] == 0
            assert (other.kind[g], other.decision[g], other.turn[g], other.episode[g]) == (a.kind[g], a.decision[g], a.turn[g], a.episode[g])
        # written into: the package's own buffers, then arrays of the caller's
        out = cg.new_doubles_open_obs(24)
        r = env.observe_open(seat=1, out=out)
        assert r is out and _same(out, s1)
        mine = cg.DoublesOpenObs(*(np.full((24,) + SHAPES[f], 7, dtype=DTYPES[f]) for f in cg.DoublesOpenObs._fields))
        env.observe_open(out=mine)
        assert _same(mine, a)
        env.act(random_pairs(env, rng))


FMT = {"float32": "f", "int32": "i", "uint8": "B", "uint16": "H", "uint64": "Q", "int64": "q"}
SIZE = {"float32": 4, "int32": 4, "uint8": 1, "uint16": 2, "uint64": 8, "int64": 8}


def _view(field, games, data=None, read_only=False):
    """A typed memoryview of one array of a batch (zeros, or a copy of `data`'s bytes)."""
    shape = (games,) + SHAPES[field]
    n = 1
    for d in shape:
        n *= d
    raw = bytes(n * SIZE[DTYPES[field]]) if data is None else bytes(data)
    return memoryview(raw if read_only else bytearray(raw)).cast(FMT[DTYPES[field]], shape)


def _views(games, read_only=(), wrong=()):
    """A `DoublesOpenObs` of memoryviews; the arrays named in `read_only` are read-only, those in `wrong`
    hold one game fewer."""
    return cg.DoublesOpenObs(*(_view(f, games - (f in wrong), read_only=f in read_only) for f in cg.DoublesOpenObs._fields))


def test_memoryview_buffers():
    env = seat_env(6, seed=4)
    out = env.observe_open(out=_views(6))
    cg.doubles_open_check(out)
    seat, kind = env.pending()
    assert list(out.seat) == list(seat) and list(out.kind) == list(kind)
    if np is not None:
        ref = env.observe_open()
        assert all(bytes(x) == np.asarray(y).tobytes() for x, y in zip(out, ref))


def test_out_read_only_or_wrongly_sized_is_refused():
    env = seat_env(4, seed=10)
    for f in ("rows", "pair_mask", "episode", "turn"):
        raises(lambda: env.observe_open(out=_views(4, read_only=(f,))), f, "read-only")
        raises(lambda: env.observe_open(out=_views(4, wrong=(f,))), f, "elements")
    # the same array twice: both named
    o = _views(4)
    raises(lambda: env.observe_open(out=o._replace(kind=o.seat)), "seat and kind share memory")
    raises(lambda: env.observe_open(out=o._replace(has_decision=o.pending)), "pending and has_decision share memory")
    env.observe_open(out=o)
    cg.doubles_open_check(o)


def test_out_that_is_not_an_open_batch_is_refused():
    env = seat_env(3, seed=11)
    good = cg.new_doubles_open_obs(3)
    raises(lambda: env.observe_open(out=cg.new_doubles_obs(3)), "DoublesObs", "DoublesOpenObs", "19")
    raises(lambda: env.observe_open(out=tuple(good)[:18]), "tuple of 18 arrays", "DoublesOpenObs", "19")
    raises(lambda: env.observe_open(out=tuple(good)), "tuple of 19 arrays", "DoublesOpenObs")
    raises(lambda: env.observe_open(out=list(good)), "list", "DoublesOpenObs", "19")
    raises(lambda: env.observe_open(out=good.rows), "DoublesOpenObs", "19")
    env.observe_open(out=good)


def test_check_accepts_read_only_memoryviews():
    env = seat_env(5, seed=12)
    rng = random.Random(12)
    for _ in range(10):
        o = env.observe_open(out=_views(5))
        ro = cg.DoublesOpenObs(*(_view(f, 5, data=x, read_only=True) for f, x in zip(cg.DoublesOpenObs._fields, o)))
        assert all(x.readonly for x in ro)
        cg.doubles_open_check(ro)
        env.act(random_pairs(env, rng))


def test_same_for_any_thread_count():
    need_numpy()
    rng = random.Random(5)
    env = seat_env(64, seed=5, threads=4)
    for _ in range(12):
        one = env.observe_open(threads=1)
        many = env.observe_open(threads=4)
        assert _same(one, many)
        assert _same(env.observe_open(seat=0, threads=1), env.observe_open(seat=0, threads=4))
        env.act(random_pairs(env, rng))


def test_observe_open_changes_nothing():
    need_numpy()
    env = seat_env(8, seed=6)

    def state():
        return ([list(x) for x in env.pending()], [env.legal_actions(g) for g in range(8)], env.decisions, env.counters(), [env.snapshot(g).decision for g in range(8)])

    before = state()
    for seat in (None, 0, 1):
        env.observe_open(seat=seat)
    assert state() == before
    acts = random_pairs(env, random.Random(6))
    a, b = seat_env(8, seed=6), seat_env(8, seed=6)
    a.observe_open()
    a.observe_open(seat=1)
    a.act(acts)
    b.act(acts)
    assert _same(a.observe_open(), b.observe_open())


def test_check_passes_on_batches_and_accepts_read_only():
    need_numpy()
    env = seat_env(32, seed=7, threads=4)
    rng = random.Random(7)
    for _ in range(60):
        for seat in (None, 0, 1):
            o = env.observe_open(seat=seat)
            cg.doubles_open_check(o)
        env.act(random_pairs(env, rng))
    ro = _copy(env.observe_open())
    for x in ro:
        x.setflags(write=False)
    cg.doubles_open_check(ro)
    # a game kept after its end (made only by Rust tools): all zero but kind 255
    z = cg.new_doubles_open_obs(2)
    z.kind[:] = 255
    cg.doubles_open_check(z)
    z.rows[1, 0, 0] = 0.5
    raises(lambda: cg.doubles_open_check(z), "observation 1", "rows")


def test_check_raises_on_broken_batches():
    need_numpy()
    env = seat_env(8, seed=8)
    good = env.observe_open()
    cg.doubles_open_check(good)

    def broken(**change):
        o = _copy(good)
        for k, f in change.items():
            f(getattr(o, k))
        return o

    def nan(x):
        x[3, 2, 40] = np.nan

    raises(lambda: cg.doubles_open_check(broken(rows=nan)), "observation 3", "rows")

    def bad_id(x):
        x[1, 4, 4] = 10**7

    raises(lambda: cg.doubles_open_check(broken(row_ids=bad_id)), "observation 1", "row_ids")

    def no_pairs(x):
        x[2] = 0

    raises(lambda: cg.doubles_open_check(broken(pair_mask=no_pairs)), "observation 2", "pair_mask")

    # a filled actions row of a single action in no legal pair
    o = _copy(good)
    g = 0
    pm = o.pair_mask[g]
    left = [a for a in range(45) if not pm[a].any()]
    assert left, "every left action is legal"
    o.actions[g, 0, left[0], 0] = 0.5
    raises(lambda: cg.doubles_open_check(o), "observation 0", "actions")
    # wrong shapes and dtypes, named
    o = _copy(good)
    raises(lambda: cg.doubles_open_check(o._replace(rows=o.rows[:, :, :218].copy())), "rows", "shape")
    raises(lambda: cg.doubles_open_check(o._replace(context=np.zeros((7, 3), dtype=np.float32))), "context", "shape")
    raises(lambda: cg.doubles_open_check(o._replace(turn=o.turn.astype(np.int64))), "turn")
    raises(lambda: cg.doubles_open_check(tuple(o)[:18]), "19")
    # entries
    raises(lambda: cg.doubles_open_check(o._replace(context=np.roll(o.context, 1, axis=1).copy())), "context")
    raises(lambda: cg.doubles_open_check(o._replace(has_decision=np.zeros(8, dtype=np.uint8))), "has_decision")


def test_modes_refuse_the_other_call():
    env = seat_env(3, seed=9)
    raises(env.observe, "per-seat", "observe_open")
    raises(env.masks, "per-seat")
    raises(lambda: env._e.observe_into(*cg.new_doubles_obs(3)), "per-seat", "observe_open")
    raises(lambda: env.observe_open(seat=2), "seat")
    raises(lambda: env._e.observe_open_into(*cg.new_doubles_open_obs(3), of_seat=2), "seat 2")
    raises(lambda: env._e.observe_open_into(*cg.new_doubles_open_obs(4)), "rows")
    pp = cg.DoublesEnv(None, games=3, seed=9)
    raises(pp.observe_open, "per_seat=True")
    raises(lambda: pp._e.observe_open_into(*cg.new_doubles_open_obs(3)), "per_seat=True")
    pp.observe()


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
