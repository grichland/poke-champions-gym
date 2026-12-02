"""The observation arrays through Python. Plain-script mode, no numpy needed:
PYTHONPATH=python python python/tests/test_obs.py"""

import random
import sys

import champions_gym as cg

TEAMS = cg.TEAMS
A = cg.N_ACTIONS


def _random_actions(env, rng):
    m = env._e.masks()
    return [rng.choice([a for a in range(A) if m[g * A + a]]) for g in range(env.games)]


def _list(x):
    return x.tolist()


def _at(x, g):
    """Entry g of a batch array as lists (a memoryview has no sub-views of several dimensions)."""
    return x[g].tolist() if hasattr(x, "dtype") else x.tolist()[g]


FMT = {"float32": "f", "int32": "il", "uint8": "B", "int8": "b", "int64": "qlL"}


def _fmt(arr):
    return getattr(arr, "format", None) or arr.dtype.char


def test_shapes_and_dtypes():
    want = {
        "rows": (6, 312), "row_ids": (6, 8), "field": (86,), "last": (45,), "last_ids": (4,), "mask": (14,), "opp_prior": (14,),
        "opp_preview": (6,), "opp_preview_seen": (6,), "seat": (), "kind": (), "decision": (),
    }  # fmt: skip
    assert cg.Tensors._fields == tuple(want) and cg.SHAPES == want
    assert "action_mask" not in cg.Tensors._fields
    env = cg.BatchEnv(TEAMS, 5, seed=2)
    t = env.observe_tensors()
    for name in cg.Tensors._fields:
        arr = getattr(t, name)
        assert tuple(arr.shape) == (5,) + cg.SHAPES[name], (name, arr.shape)
        assert _fmt(arr) in FMT[cg.DTYPES[name]], (name, _fmt(arr))
    b = env.battle(0).tensors()
    for name in cg.Tensors._fields[:9]:
        assert tuple(getattr(b, name).shape) == cg.SHAPES[name]
    assert (b.seat, b.kind, b.decision) == (t.seat[0], t.kind[0], t.decision[0])
    # OppSets: one game, a batch, and the labels in the same form
    assert len(cg.NATURES) == 25 and cg.NATURES[23] == "serious" and cg.NATURES == tuple(sorted(cg.NATURES))
    one, many = cg.new_opp_sets(), cg.new_opp_sets(5)
    shapes = {"slot": (3,), "moves": (3, 4), "item": (3,), "ability": (3,), "nature": (3,), "points": (3, 6)}
    dtypes = {"slot": "int8", "moves": "int32", "item": "int32", "ability": "int32", "nature": "uint8", "points": "uint8"}
    for k in cg.OppSets._fields:
        assert tuple(getattr(one, k).shape) == shapes[k] and tuple(getattr(many, k).shape) == (5,) + shapes[k], k
        assert _fmt(getattr(many, k)) in FMT[dtypes[k]], k
    assert _list(one.slot) == [-1, -1, -1] and not any(_list(one.moves)[0])
    env.act(_random_actions(env, random.Random(1)))
    lab = env.labels()
    for k in cg.OppSets._fields:
        arr = getattr(lab, "opp_true_" + k)
        assert tuple(arr.shape) == (5, 2) + shapes[k] and _fmt(arr) in FMT[dtypes[k]], k
    sets = lab.opp_sets(t.seat)
    for k in cg.OppSets._fields:
        assert tuple(getattr(sets, k).shape) == (5,) + shapes[k] and _fmt(getattr(sets, k)) in FMT[dtypes[k]], k
    assert tuple(lab.opp_prior.shape) == (5, 2, 14) and tuple(lab.own_action.shape) == (5, 2)
    for gone in ("opp_picks", "opp_true_brought"):
        assert gone not in cg.Labels._fields


def test_layout_covers_every_column():
    for block, width in (("rows", 312), ("field", 86), ("last", 45), ("row_ids", 8), ("last_ids", 4), ("mask", 14)):
        cols = []
        for f in cg.FEATURES.values():
            if f.block == block:
                cols += f.columns()
        assert sorted(cols) == list(range(width)), block
    ids = [f for f in cg.FEATURES.values() if f.block in ("row_ids", "last_ids")]
    assert all(f.vocab in cg.VOCAB and f.vocab_size == cg.VOCAB[f.vocab] for f in ids)
    # a feature that can be missing (-1 in the player's view) has lo -1; of the others only boosts go below 0
    missing = [f for f in cg.FEATURES.values() if f.missing]
    assert missing and all(f.lo == -1 for f in missing)
    assert all(f.lo >= 0 or f.id.startswith("F3-4.") for f in cg.FEATURES.values() if not f.missing and f.block in ("rows", "field", "last"))


def test_batch_matches_battle_view_and_ranges():
    env = cg.BatchEnv(TEAMS, 16, seed=4)
    rng = random.Random(2)
    out = cg.new_tensors(env.games)
    lo_hi = {}
    for f in cg.FEATURES.values():
        if f.block in ("rows", "field", "last"):
            for c in f.columns():
                lo_hi[(f.block, c)] = (f.lo, f.hi)
    kinds = set()
    for step in range(120):
        t = env.observe_tensors(out=out)
        assert t is out
        masks = env._e.masks()
        seats, k = env._e.pending()
        for g in range(env.games):
            assert t.seat[g] == seats[g] and t.kind[g] == k[g]
            kinds.add(t.kind[g])
            assert _at(t.mask, g) == list(masks[g * A : (g + 1) * A])
            assert not any(_at(t.mask, g)[11:]) and any(_at(t.mask, g))
            if step % 10 == 0:
                b = env.battle(g).tensors()
                for name in cg.Tensors._fields[:9]:
                    assert _at(getattr(t, name), g) == _list(getattr(b, name)), (name, g)
                rows = _at(t.rows, g)
                for r in range(6):
                    for c, x in enumerate(rows[r]):
                        lo, hi = lo_hi[("rows", c)]
                        assert lo <= x <= hi, (r, c, x)
                for c, x in enumerate(_at(t.field, g)):
                    assert lo_hi[("field", c)][0] <= x <= lo_hi[("field", c)][1]
                prior = _at(t.opp_prior, g)
                assert all(0 <= x <= 1 for x in prior) and any(prior) and not any(prior[11:])
                assert all(x > 0 for x in _at(t.opp_preview, g)) and set(_at(t.opp_preview_seen, g)) <= {0, 1}
        env.act(_random_actions(env, rng))
    assert kinds == {cg.KIND_TURN, cg.KIND_REPLACE}


def test_same_seed_same_tensors():
    def run(seed):
        env = cg.BatchEnv(TEAMS, 8, seed=seed)
        rng = random.Random(9)
        out = []
        for _ in range(60):
            t = env.observe_tensors()
            out.append([_list(x) for x in t])
            env.act(_random_actions(env, rng))
        return out

    assert run(3) == run(3)
    assert run(3) != run(4)


def test_bad_buffers_are_refused():
    env = cg.BatchEnv(TEAMS, 3, seed=1)
    good = cg.new_tensors(3)
    small = cg.new_tensors(2)
    for i, name in enumerate(cg.Tensors._fields):
        bad = list(good)
        bad[i] = getattr(small, name)
        try:
            env.observe_tensors(out=cg.Tensors(*bad))
        except cg.CGError:
            pass
        else:
            raise AssertionError("accepted a short %s" % name)
    try:
        env._e.observe_into(*([bytes(4 * 3 * 3600)] + list(good[1:])))
    except cg.CGError:
        pass
    else:
        raise AssertionError("accepted read-only rows")
    bad = list(good)
    bad[10] = good[9]  # kind and seat the same array
    try:
        env.observe_tensors(out=cg.Tensors(*bad))
    except cg.CGError:
        pass
    else:
        raise AssertionError("accepted shared memory")


def test_labels_follow_decisions():
    """Each label is the decision observed with its id; the opponent's action is live in the oracle's
    opp_prior (the engine's options, exact) and in the player's (the label's own `opp_prior`: every empty
    move slot is live, so a move not shown yet, which the label puts in its true slot, is too), but under
    Illusion (a Pokemon shown doing what another did)."""
    env = cg.BatchEnv(TEAMS, 8, seed=6)
    rng = random.Random(3)
    taken = {}  # (game, decision) -> (seat, action, oracle opp_prior, player opp_prior, Illusion)
    labelled = 0
    misses = {"oracle": 0, "player": 0, "illusion": 0}
    for _ in range(300):
        t = env.observe_tensors(oracle=True)
        p = env.observe_tensors()
        acts = _random_actions(env, rng)
        for g in range(env.games):
            seat = int(t.seat[g])
            illusion = any(x.ability == "illusion" for x in env.battle(g, 1 - seat).team)
            taken[(g, int(t.decision[g]))] = (seat, acts[g], _at(t.opp_prior, g), _at(p.opp_prior, g), illusion)
        env.act(acts)
        lab = env.labels()
        valid = _list(lab.valid)
        dec = _list(lab.decision)
        own = _list(lab.own_action)
        oa = _list(lab.opp_action)
        mk = _list(lab.opp_prior)
        for g in range(env.games):
            for s in (0, 1):
                if not valid[g][s]:
                    continue
                labelled += 1
                seat, a, prior, player, illusion = taken[(g, dec[g][s])]
                assert seat == s and own[g][s] == a
                assert 0 <= oa[g][s] < 11 and mk[g][s] == player
                for view, pr in (("oracle", prior), ("player", player)):
                    if pr[oa[g][s]] == 0:
                        misses["illusion" if illusion else view] += 1
    assert labelled > 1500
    assert misses["oracle"] == 0 and misses["player"] == 0, (misses, labelled)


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
