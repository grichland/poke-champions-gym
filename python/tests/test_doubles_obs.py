"""Tests of the doubles observation (`DoublesEnv.observe`, contracts/MODEL-DOUBLES.md). Run with pytest, or
as a plain script: PYTHONPATH=python python python/tests/test_doubles_obs.py
They need no numpy (they read the arrays as lists)."""

import hashlib
import os
import random
import re
import sys

import champions_gym as cg
from champions_gym import _cg

A = cg.DOUBLES_N_ACTIONS
HERE = os.path.dirname(os.path.abspath(__file__))
CONTRACT = os.path.join(HERE, "..", "..", "contracts", "MODEL-DOUBLES.md")


def _random_actions(env, rng):
    m = env._e.masks()
    return [rng.choice([a for a in range(A) if m[g * A + a]]) for g in range(env.games)]


def _flat(x):
    """All values of an array as one flat list (numpy array or memoryview)."""
    if hasattr(x, "dtype"):
        return x.reshape(-1).tolist()
    out = []

    def walk(v):
        if isinstance(v, list):
            for y in v:
                walk(y)
        else:
            out.append(v)

    walk(x.tolist())
    return out


def _bytes(x):
    return x.tobytes()


def test_spec_matches_the_arrays_and_the_contract():
    spec = cg.doubles_obs_spec()
    env = cg.DoublesEnv(None, games=3, seed=1)
    o = env.observe()
    assert list(spec["arrays"]) == list(cg.DoublesObs._fields)
    fmt = {"float32": "f", "int32": "i", "uint8": "B", "int64": "q"}
    for name in cg.DoublesObs._fields:
        shape, dtype = spec["arrays"][name][:2]
        x = getattr(o, name)
        assert tuple(x.shape) == (3,) + tuple(shape), (name, x.shape, shape)
        if hasattr(x, "dtype"):
            assert str(x.dtype) == dtype, name
        else:
            assert x.format == fmt[dtype], name
    for arr, cols in spec["columns"].items():
        at = 0
        for name, off, size, lo, hi, _ in cols:
            assert off == at and size > 0 and lo < hi, (arr, name)
            at += size
        assert at == spec["arrays"][arr][0][-1], arr
    assert spec["vocab"] == cg.VOCAB
    assert len(spec["volatiles"]) == spec["columns"]["rows"][[c[0] for c in spec["columns"]["rows"]].index("volatiles")][2]
    if os.path.isfile(CONTRACT):
        with open(CONTRACT, encoding="utf-8") as f:
            doc = f.read().replace("\r\n", "\n")
        version = re.search(r"^Version (\d+\.\d+),", doc, re.M).group(1)
        assert version == spec["version"] == "0.3"
        body = doc.split("<!-- columns:begin (generated from obs/src/doubles/layout.rs) -->\n")[1].split("<!-- columns:end -->")[0]
        assert body == _cg.doubles_obs_spec()["markdown"], "contract column list differs from the code"
        for name in cg.DoublesObs._fields[:12]:
            shape = ", ".join(str(d) for d in spec["arrays"][name][0])
            assert "| `%s` | [%s] |" % (name, shape) in doc, name


def test_values_in_range_and_mask_and_pending():
    spec = cg.doubles_obs_spec()
    env = cg.DoublesEnv(None, games=48, seed=5, threads=2, max_steps=300)
    rng = random.Random(2)
    o = None
    decisions = 0
    kinds = [0, 0, 0]
    vocab = spec["vocab"]
    while decisions < 6000:
        o = env.observe(out=o)
        n = env.games
        masks = env._e.masks()
        seat, kind, pos = env._e.pending()
        for name, cols in spec["columns"].items():
            vals = _flat(getattr(o, name))
            width = spec["arrays"][name][0][-1]
            lim = []
            for _, off, size, lo, hi, _ in cols:
                lim += [(lo, hi)] * size
            for i, x in enumerate(vals):
                lo, hi = lim[i % width]
                assert lo <= x <= hi and x == x, (name, i % width, x)
        assert _flat(o.mask) == [int(b) for b in masks]
        assert _flat(o.seat) == list(seat) and _flat(o.kind) == list(kind) and _flat(o.pos) == list(pos)
        ids = _flat(o.row_ids)
        for i, x in enumerate(ids):
            c = i % 11
            top = vocab["species"] if c < 2 else vocab["items"] if c == 2 else vocab["moves"] if 4 <= c < 8 else vocab["abilities"]
            assert 0 <= x < top, (c, x)
        assert all(-1 <= x < 12 for x in _flat(o.pos_rows))
        assert all(0 <= x < vocab["moves"] for x in _flat(o.action_ids))
        for k in _flat(o.kind):
            kinds[k] += 1
        decisions += n
        env.act(_random_actions(env, rng))
    print("doubles observation: %d decisions in range (preview %d, turn %d, replace %d)" % (decisions, *kinds))
    assert all(k > 50 for k in kinds)


def _run(threads, games=64, steps=120):
    env = cg.DoublesEnv(None, games=games, seed=9, threads=threads, max_steps=300)
    h = hashlib.sha256()
    o = None
    for i in range(steps):
        o = env.observe(out=o)
        for name in cg.DoublesObs._fields:
            h.update(_bytes(getattr(o, name)))
        env.act(env.builtin_actions("max_damage" if i % 2 else "random", seed=i))
    return h.hexdigest()


def test_same_arrays_for_any_thread_count():
    a, b = _run(1), _run(4)
    print("observation hash", a[:16])
    assert a == b


def test_labels_name_the_decision_answered():
    env = cg.DoublesEnv(None, games=128, seed=3, threads=2)
    rng = random.Random(4)
    refused = 0
    for _ in range(400):
        o = env.observe()
        before = _flat(o.decision)
        env.act(_random_actions(env, rng))
        lab = env.labels()
        assert _flat(lab.decision) == before
        refused += sum(_flat(lab.refused))
    assert refused == env.counters()["refusals"], (refused, env.counters()["refusals"])
    print("labels: %d refused" % refused)


def test_out_is_written_in_place():
    env = cg.DoublesEnv(None, games=4, seed=2)
    out = cg.new_doubles_obs(4)
    assert env.observe(out=out) is out
    assert _flat(out.kind) == [0, 0, 0, 0]
    try:
        env.observe(out=cg.new_doubles_obs(3))
        raise AssertionError("wrong game count accepted")
    except cg.CGError:
        pass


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
