"""Tests of `DoublesEnv.expand` and `DoublesCells` (docs/doubles-interface.md section 6.1). Run with pytest,
or as a plain script: PYTHONPATH=python python python/tests/test_doubles_expand.py
Every test needs numpy (`need_numpy`).

The by-hand comparison plays each cell through the public calls: a fresh slot per cell in a new environment
with the same teams, step cap and ruleset, `restore` of `fork(g, doubles_cell_seed(seed, slot, episode,
decision))`, then the pairs by `act`. For an origin at seat 1 the public calls cannot replace seat 0's stored
choice, so there a cell is played by hand only for the candidate equal to the stored pair."""

import random
import sys
from collections import namedtuple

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


FIELDS = cg.DoublesOpenObs._fields
# the restore path keeps the hand slot's own numbers
NOT_COMPARED = ("slot", "episode")
SHAPES = {
    "rows": (12, 219), "row_ids": (12, 11), "field": (59,), "positions": (4, 19), "pos_rows": (4,),
    "last": (12, 8), "last_ids": (12, 2), "context": (3,), "actions": (2, 45, 46), "action_ids": (2, 45),
    "pair_mask": (45, 45), "seat": (), "kind": (), "slot": (), "episode": (), "decision": (), "turn": (),
    "pending": (), "has_decision": (),
}
CAP = 40

# one cell's hand play: origin seat, the two pairs, whether both are acted, the origin's turn
Plan = namedtuple("Plan", "seat p0 p1 two turn")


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


def legal(obs, g):
    """The legal pairs of observation g's seat (its pair mask)."""
    return [int(p) for p in np.flatnonzero(obs.pair_mask[g].reshape(-1))]


def copy_obs(obs):
    return cg.DoublesOpenObs(*(np.array(x, copy=True) for x in obs))


def same(a, b):
    return all(np.asarray(x).tobytes() == np.asarray(y).tobytes() for x, y in zip(a, b))


class Play:
    """An environment under random play that remembers each game's seat 0 choice of the turn in progress."""

    def __init__(self, games, seed, **kw):
        self.env = seat_env(games, seed=seed, **kw)
        self.rng = random.Random(seed)
        self.stored = [None] * games

    def step(self):
        env = self.env
        seat, kind = env.pending()
        acts = [self.rng.choice(env.legal_actions(g)) for g in range(env.games)]
        env.act(acts)
        dec = env.labels().decision
        for g in range(env.games):
            self.stored[g] = (int(dec[g]), acts[g]) if seat[g] == 0 and kind[g] == 1 else None

    def known(self, o, o0):
        """Seat 0's stored choice in game g when it waits on seat 1 at a turn, else None."""

        def f(g):
            s = self.stored[g]
            if s is not None and int(o.decision[g]) == s[0] + 1:
                return s[1]
            return single(o0, g)

        return f


def single(o0, g):
    """Seat 0's only legal pair (a seat with one pair is not asked), else None."""
    l0 = legal(o0, g)
    return l0[0] if len(l0) == 1 else None


def cands(rng, pairs, k_max):
    """1..k_max random candidates with duplicates and some -1 padding; exactly the pair for a seat with one."""
    if len(pairs) == 1:
        row = list(pairs)
    else:
        row = [rng.choice(pairs) for _ in range(rng.randint(1, k_max))]
    for _ in range(rng.randint(0, 2)):
        row.insert(rng.randint(0, len(row)), -1)
    return row


def table(o, o0, o1, rng, k_max, known):
    """Candidate tables for every game (cell) at a turn and the hand plan of every cell they make: pairs0,
    pairs1 (int32 [N, K]), the expected origins [(g, i, j)] and the plans (None where not played by hand)."""
    n = len(o.kind)
    rows0, rows1, stored = [], [], {}
    for g in range(n):
        if o.kind[g] != 1:
            rows0.append([-1])
            rows1.append([-1])
            continue
        c0 = cands(rng, legal(o0, g), k_max)
        if o.seat[g] == 1:
            s = known(g)
            if s is None:
                rows0.append([-1])
                rows1.append([-1])
                continue
            stored[g] = s
            c0.insert(rng.randint(0, len(c0)), s)
        rows0.append(c0)
        rows1.append(cands(rng, legal(o1, g), k_max))
    k0, k1 = max(map(len, rows0)), max(map(len, rows1))
    p0 = np.array([r + [-1] * (k0 - len(r)) for r in rows0], dtype=np.int32)
    p1 = np.array([r + [-1] * (k1 - len(r)) for r in rows1], dtype=np.int32)
    origins, plans = [], []
    for g in range(n):
        if (p0[g] == -1).all() or (p1[g] == -1).all():
            continue
        two = o.seat[g] == 0 and len(legal(o1, g)) >= 2
        for i in range(k0):
            for j in range(k1):
                a, b = int(p0[g, i]), int(p1[g, j])
                if a == -1 or b == -1:
                    continue
                origins.append((g, i, j))
                ok = o.seat[g] == 0 or a == stored[g]
                plans.append(Plan(int(o.seat[g]), a, b, bool(two), int(o.turn[g])) if ok else None)
    return p0, p1, origins, plans


def snaps_for(fork, o, seed, origins, plans):
    """Each played-by-hand cell's start: `fork(g, luck)` with the luck from the origin's entries."""
    out = {}
    for c, (g, _, _) in enumerate(origins):
        if plans[c] is not None:
            luck = cg.doubles_cell_seed(seed, int(o.slot[g]), int(o.episode[g]), int(o.decision[g]))
            out[c] = fork(g, luck)
    return out


def by_hand(snaps, plans, kw):
    """Plays the cells by hand; `act` takes an entry for every slot, so the cells that need seat 1's act
    too are played in a second environment. Returns [(environment, cells)]."""
    out = []
    for two in (False, True):
        cs = [c for c, p in enumerate(plans) if p is not None and p.two == two]
        if not cs:
            continue
        h = seat_env(len(cs), **kw)
        for s, c in enumerate(cs):
            h.restore(s, snaps[c])
        h.act([plans[c].p1 if plans[c].seat == 1 else plans[c].p0 for c in cs])
        if two:
            seat, kind = h.pending()
            turn = h.observe_open().turn
            for s, c in enumerate(cs):
                # the second act only where seat 1 is pending in the same turn
                assert (seat[s], kind[s], turn[s]) == (1, 1, plans[c].turn), (c, seat[s], kind[s], turn[s])
            h.act([plans[c].p1 for c in cs])
        out.append((h, cs))
    return out


def compare(child, hands, counts):
    """Every played-by-hand cell equals its hand play: arrays and entries of both seats and the pending
    seat (but `slot` and `episode`), `pending()`; a finished cell through `results()`."""
    done, winner = child.done, child.winner
    seat, kind = child.pending()
    obs = {s: child.observe_open(seat=s) for s in (None, 0, 1)}
    for s in obs:
        cg.doubles_open_check(obs[s])
    where = {}
    for h, cs in hands:
        hobs = {s: h.observe_open(seat=s) for s in obs}
        res = h.results()
        hseat, hkind = h.pending()
        for slot, c in enumerate(cs):
            where[c] = (h, slot)
            if done[c]:
                assert res.done[slot] == 1 and res.winner[slot] == winner[c], (c, res.winner[slot], winner[c])
                assert (seat[c], kind[c]) == (0, 255)
                counts["finished"] += 1
                continue
            assert res.done[slot] == 0, c
            assert winner[c] == -1
            assert (hseat[slot], hkind[slot]) == (seat[c], kind[c]), c
            for s in obs:
                for name in FIELDS:
                    if name in NOT_COMPARED:
                        continue
                    a, b = getattr(obs[s], name)[c], getattr(hobs[s], name)[slot]
                    assert np.array_equal(a, b), (c, s, name)
            counts["replace" if kind[c] == 2 else "turn"] += 1
    return where


def check_origin(child, origins):
    g, i, j = child.origin
    assert len(child) == len(origins)
    assert [tuple(map(int, t)) for t in zip(g, i, j)] == origins


def observe3(x):
    return x.observe_open(), x.observe_open(seat=0), x.observe_open(seat=1)


def test_shapes_and_dtypes():
    need_numpy()
    env = seat_env(6, seed=3)
    o, o0, o1 = observe3(env)
    p0 = np.array([legal(o0, g)[:3] + [-1] * (3 - len(legal(o0, g)[:3])) for g in range(6)], dtype=np.int32)
    p1 = np.array([legal(o1, g)[:2] + [-1] * (2 - len(legal(o1, g)[:2])) for g in range(6)], dtype=np.int32)
    c = env.expand(p0, p1, 5)
    assert isinstance(c, cg.DoublesCells) and len(c) > 0
    n = len(c)
    org = c.origin
    assert isinstance(org, cg.DoublesCellOrigin)
    for a in org:
        assert np.asarray(a).dtype == np.int32 and np.asarray(a).shape == (n,)
    assert np.asarray(c.done).dtype == np.uint8 and np.asarray(c.done).shape == (n,)
    assert np.asarray(c.winner).dtype == np.int8 and np.asarray(c.winner).shape == (n,)
    seat, kind = c.pending()
    assert np.asarray(seat).dtype == np.uint8 and np.asarray(kind).dtype == np.uint8
    assert set(int(k) for k in kind) <= {1, 2, 255}
    obs = c.observe_open()
    assert isinstance(obs, cg.DoublesOpenObs)
    for name in FIELDS:
        assert np.asarray(getattr(obs, name)).shape == (n,) + SHAPES[name], name
    cg.doubles_open_check(obs)
    # cells by game, then i, then j
    want = [(g, i, j) for g in range(6) for i in range(3) for j in range(2) if p0[g, i] != -1 and p1[g, j] != -1]
    check_origin(c, want)
    # slot is the cell number, episode the origin's, decision greater
    assert list(obs.slot) == list(range(n))
    for k in range(n):
        g = int(org.game[k])
        if not c.done[k]:
            assert obs.episode[k] == o.episode[g] and obs.decision[k] > o.decision[g] and obs.turn[k] >= o.turn[g]
    # lists are converted; the same cells
    d = env.expand(p0.tolist(), p1.tolist(), 5)
    assert same(d.observe_open(), obs)
    for name in ("DoublesCells", "DoublesCellOrigin", "doubles_cell_seed"):
        assert name in cg.__all__ and name in cg.doubles.__all__
    assert cg.doubles.doubles_cell_seed is cg.doubles_cell_seed
    assert not hasattr(c, "counters")


def run_by_hand(seed, rounds, games, k_max, kw, counts):
    """Random play with a table expanded at every round, every cell compared with its hand play."""
    rng = random.Random(seed)
    play = Play(games, seed, **kw)
    for r in range(rounds):
        o, o0, o1 = observe3(play.env)
        p0, p1, origins, plans = table(o, o0, o1, rng, k_max, play.known(o, o0))
        luck = seed * 1000 + r
        child = play.env.expand(p0, p1, luck)
        check_origin(child, origins)
        snaps = snaps_for(play.env.fork, o, luck, origins, plans)
        compare(child, by_hand(snaps, plans, kw), counts)
        for c, p in enumerate(plans):
            if p is None:
                counts["seat 1, other candidate"] += 1
            elif p.seat == 0:
                counts["seat 0 two acts" if p.two else "seat 0 one act"] += 1
            else:
                counts["seat 1"] += 1
        play.step()


def test_cells_equal_play_by_hand():
    need_numpy()
    counts = dict.fromkeys(["finished", "replace", "turn", "seat 0 two acts", "seat 0 one act", "seat 1", "seat 1, other candidate"], 0)
    run_by_hand(1, 30, 12, 4, {}, counts)
    run_by_hand(2, 30, 12, 3, {"max_steps": CAP}, counts)
    print(counts)
    # a seat 1 with one pair is rare in random play; test_single_pair_seat plays those by hand
    for k, v in counts.items():
        assert v > 0 or k == "seat 0 one act", (k, counts)


def test_minus_one_and_padding():
    need_numpy()
    env = seat_env(5, seed=4)
    for _ in range(3):
        env.act([random.Random(9).choice(env.legal_actions(g)) for g in range(5)])
    o, o0, o1 = observe3(env)
    at = [g for g in range(5) if o.kind[g] == 1]
    assert at
    plain0 = np.full((5, 2), -1, dtype=np.int32)
    plain1 = np.full((5, 2), -1, dtype=np.int32)
    for g in at:
        l0, l1 = legal(o0, g), legal(o1, g)
        if o.seat[g] == 1:
            continue
        plain0[g, : min(2, len(l0))] = l0[:2]
        plain1[g, : min(2, len(l1))] = l1[:2]
    a = env.expand(plain0, plain1, 8)
    # the same rows with padding in front and between
    pad0 = np.full((5, 5), -1, dtype=np.int32)
    pad1 = np.full((5, 4), -1, dtype=np.int32)
    pad0[:, [1, 3]] = plain0
    pad1[:, [0, 3]] = plain1
    b = env.expand(pad0, pad1, 8)
    assert len(a) == len(b) and len(a) > 0
    assert same(a.observe_open(), b.observe_open()) and same(a.observe_open(seat=1), b.observe_open(seat=1))
    assert [list(x) for x in a.origin[:1]] == [list(x) for x in b.origin[:1]]
    assert list(b.origin.i) == [[1, 3][i] for i in a.origin.i]
    # a row all -1 on one side skips the game
    g0 = int(a.origin.game[0])
    one = plain1.copy()
    one[g0] = -1
    c = env.expand(plain0, one, 8)
    assert g0 not in set(int(x) for x in c.origin.game)
    assert len(c) == len(a) - sum(1 for x in a.origin.game if x == g0)
    # K = 0: no cells, and every call works on the empty child
    e = env.expand(np.zeros((5, 0), np.int32), np.zeros((5, 3), np.int32), 1)
    assert len(e) == 0 and len(e.done) == 0 and len(e.winner) == 0 and len(e.origin.game) == 0
    assert all(len(x) == 0 for x in e.pending())
    obs = e.observe_open(seat=1)
    cg.doubles_open_check(obs)
    e.act([])
    assert len(e.expand(np.zeros((0, 2), np.int32), np.zeros((0, 1), np.int32), 2)) == 0
    assert len(env.expand([[-1]] * 5, [[-1]] * 5, 1)) == 0


def test_single_pair_seat():
    need_numpy()
    # a seat with one legal pair: exactly that pair, once alone and once with padding
    play = Play(24, 6, max_steps=CAP * 4)
    counts = dict.fromkeys(["finished", "replace", "turn"], 0)
    seen = 0
    for _ in range(80):
        o, o0, o1 = observe3(play.env)
        for g in range(24):
            if o.kind[g] != 1 or o.seat[g] != 0:
                continue
            l1 = legal(o1, g)
            if len(l1) != 1:
                continue
            l0 = legal(o0, g)
            p0 = np.full((24, 2), -1, dtype=np.int32)
            p0[g] = [l0[0], l0[-1]]
            alone = np.full((24, 1), -1, dtype=np.int32)
            alone[g, 0] = l1[0]
            padded = np.full((24, 3), -1, dtype=np.int32)
            padded[g, 2] = l1[0]
            a, b = play.env.expand(p0, alone, 3), play.env.expand(p0, padded, 3)
            assert len(a) == len(b) == 2
            assert same(a.observe_open(), b.observe_open()) and list(a.done) == list(b.done)
            # by hand: seat 0's act alone plays the turn
            origins = [(g, 0, 0), (g, 1, 0)]
            plans = [Plan(0, int(p0[g, i]), l1[0], False, int(o.turn[g])) for i in (0, 1)]
            compare(a, by_hand(snaps_for(play.env.fork, o, 3, origins, plans), plans, {"max_steps": CAP * 4}), counts)
            # another pair for that seat is not legal
            bad = padded.copy()
            bad[g, 0] = next(p for p in range(2025) if p != l1[0])
            raises(lambda: play.env.expand(p0, bad, 3), "pairs1", "not legal")
            seen += 1
        if seen >= 3:
            break
        play.step()
    assert seen > 0


def test_child_act():
    need_numpy()
    rng = random.Random(7)
    play = Play(16, 7, max_steps=CAP)
    finished = answered = 0
    for r in range(40):
        o, o0, o1 = observe3(play.env)
        p0, p1, _, _ = table(o, o0, o1, rng, 3, play.known(o, o0))
        child = play.env.expand(p0, p1, r)
        n = len(child)
        for _ in range(60):
            seat, kind = child.pending()
            done = np.asarray(child.done).copy()
            before = copy_obs(child.observe_open())
            live = [c for c in range(n) if not done[c]]
            # -1 everywhere and any entry for a finished cell leave every cell as it is
            child.act([-1 if not done[c] else rng.choice([-7, 9999, 2025, 0]) for c in range(n)])
            assert same(child.observe_open(), before) and list(child.done) == list(done)
            if live:
                c = rng.choice(live)
                ok = set(legal(before, c))
                bad = [-1] * n
                bad[c] = next(p for p in range(2025) if p not in ok)
                raises(lambda: child.act(bad), "cell %d" % c)
                bad[c] = 2025
                raises(lambda: child.act(bad), "cell %d" % c)
                raises(lambda: child.act([-1] * (n + 1)), "actions")
                assert same(child.observe_open(), before)
            reps = [c for c in live if kind[c] == 2]
            if not reps:
                break
            acts = [-1] * n
            for c in reps:
                acts[c] = rng.choice(legal(before, c))
            child.act(acts)
            answered += len(reps)
            after = child.observe_open()
            for c in range(n):
                if c not in reps:
                    assert same([np.asarray(x)[c] for x in after], [np.asarray(x)[c] for x in before]), c
        # replaces answered: every cell at a turn or finished
        assert set(int(k) for k in child.pending()[1]) <= {1, 255}
        finished += int(np.asarray(child.done).sum())
        play.step()
    assert finished > 0 and answered > 0, (finished, answered)


def test_finished_cells_observe_zero():
    need_numpy()
    rng = random.Random(8)
    play = Play(16, 8, max_steps=CAP)
    for r in range(60):
        o, o0, o1 = observe3(play.env)
        p0, p1, _, _ = table(o, o0, o1, rng, 3, play.known(o, o0))
        child = play.env.expand(p0, p1, r)
        done = np.asarray(child.done)
        if done.any():
            break
        play.step()
    assert done.any()
    seat, kind = child.pending()
    for s in (None, 0, 1):
        out = cg.new_doubles_open_obs(len(child))
        for x in out:
            x.fill(7)
        obs = child.observe_open(seat=s, out=out)
        assert obs is out
        cg.doubles_open_check(obs)
        for c in np.flatnonzero(done):
            assert (seat[c], kind[c]) == (0, 255)
            assert child.winner[c] in (-1, 0, 1)
            for name in FIELDS:
                v = np.asarray(getattr(obs, name)[c])
                assert (v == (255 if name == "kind" else 0)).all(), (c, s, name)
    # a finished cell with candidates raises; all -1 skips it
    c = int(np.flatnonzero(done)[0])
    q0 = np.full((len(child), 1), -1, dtype=np.int32)
    q1 = q0.copy()
    q0[c, 0] = q1[c, 0] = 0
    raises(lambda: child.expand(q0, q1, 1), "finished")
    q0[c, 0] = q1[c, 0] = -1
    assert len(child.expand(q0, q1, 1)) == 0


def test_depth_two_equals_two_turns_by_hand():
    need_numpy()
    rng = random.Random(9)
    counts = dict.fromkeys(["finished", "replace", "turn"], 0)
    replace_raised = 0
    for seed, kw in ((9, {}), (10, {"max_steps": CAP})):
        play = Play(8, seed, **kw)
        for r in range(14):
            o, o0, o1 = observe3(play.env)
            p0, p1, origins, plans = table(o, o0, o1, rng, 3, play.known(o, o0))
            child = play.env.expand(p0, p1, r)
            hands = by_hand(snaps_for(play.env.fork, o, r, origins, plans), plans, kw)
            where = compare(child, hands, {"finished": 0, "replace": 0, "turn": 0})
            # the second level: only cells played by hand and at a turn get candidates
            c_o, c_o0, c_o1 = observe3(child)
            for c in range(len(child)):
                if c not in where:
                    c_o.kind[c] = 0
            q0, q1, origins2, plans2 = table(c_o, c_o0, c_o1, rng, 3, lambda c: single(c_o0, c))
            seed2 = 7000 + r
            grand = child.expand(q0, q1, seed2)
            check_origin(grand, origins2)
            assert all(0 <= x < len(child) for x in grand.origin.game)

            def fork(c, luck):
                h, slot = where[c]
                return h.fork(slot, luck)

            compare(grand, by_hand(snaps_for(fork, c_o, seed2, origins2, plans2), plans2, kw), counts)
            # a cell at a replace with candidates raises; with all -1 it is skipped
            kind = child.pending()[1]
            reps = [c for c in range(len(child)) if kind[c] == 2]
            if reps:
                z0 = np.full((len(child), 1), -1, dtype=np.int32)
                z1 = z0.copy()
                z0[reps[0], 0] = z1[reps[0], 0] = 0
                raises(lambda: child.expand(z0, z1, 1), "Replace")
                replace_raised += 1
            play.step()
    print(counts, replace_raised)
    assert counts["turn"] > 0 and counts["finished"] > 0 and replace_raised > 0, (counts, replace_raised)


def test_luck():
    need_numpy()
    a = cg.doubles_cell_seed(1, 2, 3, 4)
    assert a == cg.doubles_cell_seed(1, 2, 3, 4) and 0 <= a < 2**64
    assert len({a, cg.doubles_cell_seed(9, 2, 3, 4), cg.doubles_cell_seed(1, 9, 3, 4), cg.doubles_cell_seed(1, 2, 9, 4), cg.doubles_cell_seed(1, 2, 3, 9)}) == 5
    rng = random.Random(11)
    play = Play(24, 11)
    for _ in range(4):
        play.step()
    o, o0, o1 = observe3(play.env)
    p0, p1, _, _ = table(o, o0, o1, rng, 4, play.known(o, o0))
    play.env.threads = 1
    a = play.env.expand(p0, p1, 77)
    b = play.env.expand(p0, p1, 77)
    play.env.threads = 8
    c = play.env.expand(p0, p1, 77)
    for s in (None, 0, 1):
        assert same(a.observe_open(seat=s), b.observe_open(seat=s))
        assert same(a.observe_open(seat=s), c.observe_open(seat=s, threads=3))
    assert list(a.done) == list(c.done) and list(a.winner) == list(c.winner)
    d = play.env.expand(p0, p1, 78)
    assert not same(a.observe_open(), d.observe_open())
    # the numbering does not depend on the seed: origins, and for a cell live under both seeds its slot,
    # episode and next asked decision (where it stops, and so which seat is asked, may differ)
    assert all(np.array_equal(x, y) for x, y in zip(a.origin, d.origin))
    oa, od = a.observe_open(), d.observe_open()
    live = [c for c in range(len(a)) if not a.done[c] and not d.done[c]]
    assert len(live) > len(a) // 2, (len(live), len(a))
    for name in ("slot", "episode", "decision"):
        assert np.array_equal(getattr(oa, name)[live], getattr(od, name)[live]), name
    # the luck is mix_seed(mix_seed(mix_seed(seed, slot), episode), decision)
    for s, x, y, z in ((1, 2, 3, 4), (2**64 - 1, 0, 2**63, 5), (77, 3, 12345678901, 40)):
        assert cg.doubles_cell_seed(s, x, y, z) == cg.mix_seed(cg.mix_seed(cg.mix_seed(s, x), y), z)
    assert cg.doubles_cell_seed(1, 2, 3, 4) == 0xB302C4DECEACF700
    # duplicate candidates of one game give equal cells
    g = next(g for g in range(24) if o.kind[g] == 1 and o.seat[g] == 0)
    q0 = np.full((24, 2), -1, dtype=np.int32)
    q1 = np.full((24, 1), -1, dtype=np.int32)
    q0[g] = legal(o0, g)[0]
    q1[g, 0] = legal(o1, g)[0]
    e = play.env.expand(q0, q1, 5).observe_open()
    for name in FIELDS:
        if name != "slot":
            assert np.array_equal(getattr(e, name)[0], getattr(e, name)[1]), name


def test_errors_change_nothing():
    need_numpy()
    play = Play(8, 12)
    while True:
        play.step()
        seat, kind = play.env.pending()
        if 2 in set(int(k) for k in kind) and any(k == 1 and t == 0 for t, k in zip(seat, kind)):
            break
    env = play.env
    o, o0, o1 = observe3(env)
    g = next(g for g in range(8) if o.kind[g] == 1 and o.seat[g] == 0)
    rep = next(g for g in range(8) if o.kind[g] == 2)
    base0 = np.full((8, 2), -1, dtype=np.int32)
    base1 = np.full((8, 2), -1, dtype=np.int32)
    base0[g, 0] = legal(o0, g)[0]
    base1[g, 0] = legal(o1, g)[0]
    before = [copy_obs(x) for x in observe3(env)]
    pend = [np.array(x, copy=True) for x in env.pending()]
    decisions, counters = env.decisions, env.counters()

    def unchanged():
        assert all(same(a, b) for a, b in zip(before, observe3(env)))
        assert all(np.array_equal(a, b) for a, b in zip(pend, env.pending()))
        assert env.decisions == decisions and env.counters() == counters

    def with0(col, v):
        p = base0.copy()
        p[g, col] = v
        return p

    def with1(col, v):
        p = base1.copy()
        p[g, col] = v
        return p

    raises(lambda: env.expand(with0(1, -2), base1, 1), "pairs0", "column 1", "-2")
    raises(lambda: env.expand(with0(0, 2025), base1, 1), "pairs0", "column 0", "2025")
    raises(lambda: env.expand(with0(1, 65536 + int(base0[g, 0])), base1, 1), "pairs0", "column 1")
    raises(lambda: env.expand(base0, with1(1, -2), 1), "pairs1", "column 1", "-2")
    raises(lambda: env.expand(base0, with1(0, 2025), 1), "pairs1", "column 0", "2025")
    raises(lambda: env.expand(base0, with1(1, 65536 + int(base1[g, 0])), 1), "pairs1", "column 1")
    # lists: ragged rows, values that are not int32 or not integers, a seed outside 0..2**64-1
    raises(lambda: env.expand(base0.tolist()[:7] + [[-1]], base1, 1), "pairs0", "row 7")
    raises(lambda: env.expand(base0, base1.tolist()[:7] + [[2**40, -1]], 1), "pairs1", "row 7", "outside")
    raises(lambda: env.expand(base0.tolist()[:7] + [[0.5, -1]], base1, 1), "pairs0", "integers")
    for seed in (-1, 2**64, "1", 1.0):
        raises(lambda: env.expand(base0, base1, seed), "seed")
    illegal = next(p for p in range(2025) if p not in set(legal(o0, g)))
    raises(lambda: env.expand(with0(1, illegal), base1, 1), "pairs0", "not legal")
    r1 = base1.copy()
    r1[rep, 0] = 0
    r0 = base0.copy()
    r0[rep, 0] = 0
    raises(lambda: env.expand(r0, r1, 1), "Replace")
    raises(lambda: env.expand(base0[:7], base1, 1), "pairs0", "shape")
    raises(lambda: env.expand(base0, base1.reshape(-1), 1), "pairs1")
    raises(lambda: env.expand(base0.astype(np.int64), base1, 1), "pairs0")
    raises(lambda: env.expand(base0, base1.astype(np.float32), 1), "pairs1")
    raises(lambda: env.expand(np.asfortranarray(np.repeat(base0, 2, axis=1)), base1, 1), "pairs0", "contiguous")
    unchanged()
    # a game at a replace with all -1 is skipped
    child = env.expand(base0, base1, 1)
    assert len(child) == 1
    # the child's calls change nothing in the environment
    child.observe_open()
    k = child.pending()[1]
    if not child.done[0] and k[0] == 1:
        co, co0, co1 = observe3(child)
        q0 = np.array([[legal(co0, 0)[0]]], dtype=np.int32) if co.seat[0] == 0 else np.array([[single(co0, 0) or -1]], dtype=np.int32)
        child.expand(q0, np.array([[legal(co1, 0)[0]]], dtype=np.int32), 2)
    unchanged()
    pp = cg.DoublesEnv(None, games=2, seed=1)
    raises(lambda: pp.expand([[0]] * 2, [[0]] * 2, 1), "per_seat=True")
    raises(lambda: pp._e.expand(np.zeros((2, 1), np.int32), np.zeros((2, 1), np.int32), 1), "per_seat=True")
    raises(lambda: child.observe_open(seat=2), "seat")


def test_expand_leaves_the_environment_playing_as_its_twin():
    need_numpy()
    rng = random.Random(13)
    a, b = Play(12, 13), Play(12, 13)
    for r in range(20):
        o, o0, o1 = observe3(a.env)
        p0, p1, _, _ = table(o, o0, o1, rng, 3, a.known(o, o0))
        child = a.env.expand(p0, p1, r)
        child.observe_open()
        a.step()
        b.step()
        assert all(same(x, y) for x, y in zip(observe3(a.env), observe3(b.env)))
        assert all(np.array_equal(x, y) for x, y in zip(a.env.results(), b.env.results()))
    assert a.env.counters() == b.env.counters()


def test_child_outlives_its_environment():
    need_numpy()
    # made from one twin, which then plays on and is dropped, the child answers as the twin's child does
    rng = random.Random(14)
    a, b = Play(12, 14), Play(12, 14)
    a.env.threads = 4
    for _ in range(4):
        a.step()
        b.step()
    o, o0, o1 = observe3(a.env)
    p0, p1, _, _ = table(o, o0, o1, rng, 4, a.known(o, o0))
    ca, cb = a.env.expand(p0, p1, 31), b.env.expand(p0, p1, 31)
    assert len(ca) > 0
    for _ in range(10):
        a.step()
    del a
    for _ in range(8):
        kind = cb.pending()[1]
        oa, ob = ca.observe_open(), cb.observe_open()
        assert same(oa, ob) and list(ca.done) == list(cb.done) and list(ca.winner) == list(cb.winner)
        reps = [c for c in range(len(cb)) if kind[c] == 2]
        if not reps:
            break
        acts = [-1] * len(cb)
        for c in reps:
            acts[c] = rng.choice(legal(ob, c))
        ca.act(acts)
        cb.act(acts)
    for s in (0, 1):
        assert same(ca.observe_open(seat=s), cb.observe_open(seat=s))
    co, co0, co1 = observe3(cb)
    q0, q1, origins, _ = table(co, co0, co1, rng, 2, lambda c: single(co0, c))
    ga, gb = ca.expand(q0, q1, 32), cb.expand(q0, q1, 32)
    check_origin(ga, origins)
    assert len(ga) > 0 and same(ga.observe_open(), gb.observe_open())


def test_without_numpy():
    # the package's path without numpy (memoryviews; tables as lists), numpy hidden from it here
    import champions_gym.doubles as dm
    import champions_gym.env as em

    saved = dm.np, em.np
    dm.np = em.np = None
    try:
        env = seat_env(3, seed=1)
        # zero-size tables: K = 0, N = 0 on an empty child, and every call of an empty child
        e = env.expand([[], [], []], [[-1], [-1], [-1]], 1)
        assert len(e) == 0
        assert len(env.expand([[-1]] * 3, [[], [], []], 1)) == 0
        assert [len(x) for x in e.origin] == [0, 0, 0] and len(e.done) == 0 and len(e.winner) == 0
        assert [len(x) for x in e.pending()] == [0, 0]
        assert all(len(x) == 0 for x in e.observe_open(seat=1))
        e.act([])
        raises(lambda: e.act([1]), "1 actions for 0 cells")
        assert len(e.expand([], [], 2**64 - 1)) == 0
        raises(lambda: env.expand([], [], 1), "pairs0", "need [3, K]")
        # bad inputs raise CGError naming the argument
        raises(lambda: env.expand([[-1], [-1, -1], [-1]], [[-1]] * 3, 1), "pairs0", "row 1")
        raises(lambda: env.expand([-1, -1, -1], [[-1]] * 3, 1), "pairs0", "rows")
        raises(lambda: env.expand([[-1]] * 3, [[0.5]] * 3, 1), "pairs1", "integers")
        raises(lambda: env.expand([[2**40]] * 3, [[-1]] * 3, 1), "pairs0", "outside")
        raises(lambda: env.expand([[-1]] * 3, [[2025]] * 3, 1), "pairs1", "2025")
        raises(lambda: env.expand([[-1]] * 3, [[-1]] * 3, -1), "seed")
        # a table with cells: the same cells as through numpy, read back without it
        seat, kind = env.pending()
        g = next(g for g in range(3) if kind[g] == 1 and seat[g] == 0)
        p0 = [[-1, -1] for _ in range(3)]
        p0[g] = [env.legal_actions(g)[0], -1]
        o1 = env.observe_open(seat=1)
        mask = o1.pair_mask.tolist()[g]
        p1 = [[-1] for _ in range(3)]
        p1[g] = [next(p for p in range(2025) if mask[p // 45][p % 45])]
        c = env.expand(p0, p1, 5)
        got = (len(c), [list(x) for x in c.origin], list(c.done), [list(x) for x in c.pending()], c.observe_open().decision.tolist())
    finally:
        dm.np, em.np = saved
    if np is not None:
        c = env.expand(np.array(p0, dtype=np.int32), np.array(p1, dtype=np.int32), 5)
        assert got == (len(c), [list(x) for x in c.origin], list(c.done), [list(x) for x in c.pending()], c.observe_open().decision.tolist())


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
