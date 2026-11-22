"""Tests of the oracle observation (`observe_tensors(oracle=...)`, `Game.tensors(seat, oracle=True)`,
`game_tensors(..., oracle=...)`): off it changes nothing; on, the opponent's rows hold the truth (labels'
conventions), damage and speed agree with the other seat's view of its own team, nothing is kept, and
threads change nothing. Plain script or pytest: PYTHONPATH=python python python/tests/test_oracle.py
(CG_SEED=n for other games, CG_VERBOSE=1 for counts). No numpy needed (arrays are compared as bytes)."""

import os
import random
import sys

import champions_gym as cg

PAIR = ("tower", "max_damage")
VERBOSE = os.environ.get("CG_VERBOSE") == "1"
# added to every seed: CG_SEED=123 runs the same checks on other games
SEED = int(os.environ.get("CG_SEED", "0"))

F = cg.FEATURES
C_BROUGHT = F["F4-1"].offset
C_NOT_BROUGHT = F["F4-2"].offset
C_ACTIVE = F["F3-9"].offset
C_HP = F["F3-1"].offset
C_STATS = F["F2-4.1"].offset
C_FASTER = F["F5-1.1"].offset
C_SLOWER = F["F5-1.2"].offset
I_SPECIES = F["F1-3"].offset
I_ITEM = F["F2-6"].offset
I_ABILITY = F["F2-7"].offset
I_MOVES = F["F7-13"].offset
# per move slot: effectiveness, damage mean and max
SLOT_COLS = [F[k].offset for k in ("F7-9", "F7-10.1", "F7-10.2")]
MB, MS = cg.obs.MOVE_BASE, cg.obs.MOVE_STRIDE


def say(*a):
    if VERBOSE:
        print(*a)


def entry(arr, g, n):
    """Entry g of an [n, ...] array as bytes."""
    b = arr.tobytes()
    per = len(b) // n
    return b[g * per : (g + 1) * per]


def diff(x, y, n, g=None):
    """Fields of two batch tuples where entry g (or any entry) differs."""
    if g is None:
        return [k for k in x._fields if getattr(x, k).tobytes() != getattr(y, k).tobytes()]
    return [k for k in x._fields if entry(getattr(x, k), g, n) != entry(getattr(y, k), g, n)]


def copy(t):
    """A Tensors of bytes snapshots (an `out` buffer is reused by the next call)."""
    return type(t)(*(bytes(getattr(t, k).tobytes()) for k in t._fields))


def pair_actions(env, seed):
    seats, _ = env.pending()
    a = env.builtin_actions(PAIR[0], seed=seed).tolist()
    b = env.builtin_actions(PAIR[1], seed=seed + 1).tolist()
    return [a[g] if s == 0 else b[g] for g, s in enumerate(seats.tolist())]


def has_illusion(env, g, seat):
    """The other seat's roster has Illusion (the Battle can name the wrong Pokémon)."""
    return any(p.ability == "illusion" for p in env.battle(g, 1 - seat).team)


def one_vs_batch(t, obs, g, n):
    bad = []
    for k in t._fields:
        a, b = getattr(t, k), getattr(obs, k)
        ok = a == b.tolist()[g] if isinstance(a, int) else a.tobytes() == entry(b, g, n)
        if not ok:
            bad.append(k)
    return bad


def test_off_is_unchanged_and_nothing_stays():
    """Two environments with the same seeds and actions; one also makes oracle calls (random games and
    seats, threads 4) and restores snapshots like the other. Every ordinary observation, the oracle
    entries of games whose mask is off, built-in actions, labels, results and snapshot views are
    identical, over at least 10,000 requests."""
    n = 64
    requests = 0
    changed = 0
    for rbr in (True, False):
        plain = cg.BatchEnv(None, n, seed=SEED + 501 + rbr, replace_before_rows=rbr)
        mixed = cg.BatchEnv(None, n, seed=SEED + 501 + rbr, replace_before_rows=rbr, threads=4)
        rng = random.Random(SEED + 7 + rbr)
        held = []
        for step in range(100):
            want = plain.observe_tensors()
            mask = [[rng.random() < 0.5 for _ in range(2)] for _ in range(n)]
            got_or = copy(mixed.observe_tensors(oracle=mask))
            got = mixed.observe_tensors()
            assert not diff(want, got, n), (step, diff(want, got, n))
            for none in (None, False, [False] * n, [[False, False]] * n):
                assert not diff(want, mixed.observe_tensors(oracle=none), n), (step, none)
            seats, kinds = want.seat.tolist(), want.kind.tolist()
            for g in range(n):
                on = mask[g][seats[g]] and kinds[g] != cg.KIND_PREVIEW
                bad = [k for k in want._fields if entry(getattr(want, k), g, n) != entry(_Bytes(getattr(got_or, k)), g, n)]
                if not on:
                    assert not bad, (step, g, bad)
                else:
                    assert set(bad) <= {"rows", "row_ids", "field", "opp_prior"}, (step, g, bad)
                    changed += bool(bad)
            requests += n
            for name in ("tower", "random", "disciplined"):
                assert plain.builtin_actions(name, seed=step).tobytes() == mixed.builtin_actions(name, seed=step).tobytes()
            # snapshots with views: the same in both, and so are their tensors
            for g in rng.sample(range(n), 4):
                if kinds[g] == cg.KIND_PREVIEW:
                    continue
                a, b = plain.snapshot(g, views=True), mixed.snapshot(g, views=True)
                assert a.same_state(b)
                for s in (0, 1):
                    ta, tb = a.tensors(s), b.tensors(s)
                    assert [k for k in ta._fields if (getattr(ta, k) if isinstance(getattr(ta, k), int) else getattr(ta, k).tobytes()) != (getattr(tb, k) if isinstance(getattr(tb, k), int) else getattr(tb, k).tobytes())] == []
                    b.tensors(s, oracle=True)
                if len(held) < 8:
                    held.append((a, b))
            acts = pair_actions(plain, SEED + step)
            plain.act(acts)
            mixed.act(acts)
            assert not diff(plain.labels(), mixed.labels(), n), step
            assert not diff(plain.results(), mixed.results(), n), step
            # a finished game's slot takes a snapshot back, in both
            done = plain.results().done.tolist()
            for g in range(n):
                if done[g] and held:
                    a, b = held.pop(0)
                    plain.restore(g, a, seed=step)
                    mixed.restore(g, b, seed=step)
    say("off unchanged: %d requests, %d oracle entries changed" % (requests, changed))
    assert requests >= 10_000
    assert changed > 1000


class _Bytes:
    """bytes with a `tobytes` (for `entry`)."""

    def __init__(self, b):
        self.b = b

    def tobytes(self):
        return self.b


def _moves(ids):
    return ids[I_MOVES : I_MOVES + 4]


def test_ids_are_the_truth():
    """With the oracle on, every opponent row of every turn and replace request (both seats, both delivery
    orders) shows the labels' truth: brought flags, the four moves in the labels' slots, the item and the
    ability (the Battle's own reading where it has one: a used-up or removed item, a changed ability, a
    Mega form's). Rows of Pokémon not brought keep only the preview species and are marked not brought."""
    n = 48
    count = {}
    skipped = {"illusion": 0, "copied_moves": 0}
    for rbr in (True, False):
        env = cg.BatchEnv(None, n, seed=SEED + 611 + rbr, replace_before_rows=rbr)
        pending = {}
        for step in range(150):
            o = env.observe_tensors(oracle=True)
            oids, orows = o.row_ids.tolist(), o.rows.tolist()
            nm = env.observe_tensors()
            nids, nrows = nm.row_ids.tolist(), nm.rows.tolist()
            seats, kinds, decs = o.seat.tolist(), o.kind.tolist(), o.decision.tolist()
            assert o.mask.tobytes() == nm.mask.tobytes() and o.action_mask.tobytes() == nm.action_mask.tobytes()
            for g in range(n):
                if kinds[g] == cg.KIND_PREVIEW:
                    assert entry(o.rows, g, n) == entry(nm.rows, g, n) and entry(o.row_ids, g, n) == entry(nm.row_ids, g, n)
                    continue
                # our own rows never change
                assert oids[g][:6] == nids[g][:6], (step, g)
                pending[(g, decs[g])] = (decs[g], seats[g], kinds[g], oids[g][6:], [r[C_BROUGHT] for r in orows[g][6:]], [r[C_NOT_BROUGHT] for r in orows[g][6:]], nids[g][6:], has_illusion(env, g, seats[g]))
            env.act(pair_actions(env, SEED + 1000 * rbr + step))
            lab = env.labels()
            valid, refused, ldec = lab.valid.tolist(), lab.refused.tolist(), lab.decision.tolist()
            tb, tm, ti, ta = lab.opp_true_brought.tolist(), lab.opp_true_moves.tolist(), lab.opp_true_item.tolist(), lab.opp_true_ability.tolist()
            for g in range(n):
                for seat_ in (0, 1):
                    if not valid[g][seat_]:
                        continue
                    p = pending.pop((g, ldec[g][seat_]), None)
                    if p is None or refused[g][seat_]:
                        continue
                    dec, seat, kind, oid, brought, notb, nid, illusion = p
                    assert seat == seat_
                    if illusion:
                        skipped["illusion"] += 1
                        continue
                    key = (seat, kind, rbr)
                    count[key] = count.get(key, 0) + 1
                    for r in range(6):
                        ctx = (step, g, seat, kind, rbr, 6 + r)
                        assert brought[r] == tb[g][seat][r], ctx
                        if not tb[g][seat][r]:
                            assert oid[r] == nid[r] and notb[r] == 1.0, ctx
                            continue
                        want_item = nid[r][I_ITEM] or ti[g][seat][r]
                        want_ab = nid[r][I_ABILITY] or ta[g][seat][r]
                        assert oid[r][I_ITEM] == want_item, (ctx, oid[r][I_ITEM], nid[r][I_ITEM], ti[g][seat][r])
                        assert oid[r][I_ABILITY] == want_ab, (ctx, oid[r][I_ABILITY], nid[r][I_ABILITY], ta[g][seat][r])
                        assert oid[r][I_SPECIES] == nid[r][I_SPECIES] or nid[r][I_SPECIES] == 0, ctx
                        if _moves(oid[r]) != tm[g][seat][r]:
                            # their active's copied moves while transformed: as the Battle shows them
                            assert r == 0 and _moves(oid[r]) == _moves(nid[r]) and any(m and m not in tm[g][seat][r] for m in _moves(nid[r])), (ctx, _moves(oid[r]), tm[g][seat][r])
                            skipped["copied_moves"] += 1
    say("ids are the truth: decisions by (seat, kind, replace_before_rows) %s; %s" % (sorted(count.items()), skipped))
    for seat in (0, 1):
        for kind in (cg.KIND_TURN, cg.KIND_REPLACE):
            for rbr in (True, False):
                assert count.get((seat, kind, rbr), 0) > 100, (seat, kind, rbr, count)


def _active_row(rows):
    return next(r for r in range(3) if rows[r][C_ACTIVE] == 1.0)


def test_damage_matches_the_other_seats_own_view():
    """Both seats asked in the same turn, both observed with the oracle (Game views): what one seat's
    oracle shows of the opposing active (ids, stats, each move's effectiveness and damage on our active,
    speed relations) equals what the other seat shows of the same Pokémon as its own, where everything
    really is known. Skipped where the two HP readings differ (own exact, theirs a whole percent; damage
    can depend on HP) and for rosters with Illusion."""
    n = 32
    compared = {"pairs": 0, "moves": 0, "hp_skip": 0}
    bad = []
    for rbr in (True, False):
        env = cg.BatchEnv(None, n, seed=SEED + 701 + rbr, replace_before_rows=rbr)
        for step in range(120):
            seats, kinds = env.pending()
            seats, kinds = seats.tolist(), kinds.tolist()
            for g in range(n):
                if seats[g] != 0 or kinds[g] != cg.KIND_TURN or has_illusion(env, g, 0) or has_illusion(env, g, 1):
                    continue
                snap = env.snapshot(g, views=True)
                t0, t1 = snap.tensors(0, oracle=True), snap.tensors(1, oracle=True)
                if t1.kind != cg.KIND_TURN:
                    continue
                r0, r1 = t0.rows.tolist(), t1.rows.tolist()
                i0, i1 = t0.row_ids.tolist(), t1.row_ids.tolist()
                a0, a1 = _active_row(r0), _active_row(r1)
                compared["pairs"] += 1
                # (their active in one view, the same Pokémon as our active in the other)
                for x, xr, xi, y, yr, yi in ((6, r0, i0, a1, r1, i1), (6, r1, i1, a0, r0, i0)):
                    ctx = (rbr, step, g, x, y)
                    for k in (I_SPECIES, I_ITEM, I_ABILITY):
                        if xi[x][k] != yi[y][k]:
                            bad.append(("id", k, ctx, xi[x][k], yi[y][k]))
                    if xr[x][C_STATS : C_STATS + 6] != yr[y][C_STATS : C_STATS + 6]:
                        bad.append(("stats", ctx, xr[x][C_STATS : C_STATS + 6], yr[y][C_STATS : C_STATS + 6]))
                    if sorted(_moves(xi[x])) != sorted(_moves(yi[y])):
                        bad.append(("moves", ctx, _moves(xi[x]), _moves(yi[y])))
                        continue
                    if xr[x][C_FASTER] != yr[y][C_FASTER] or xr[x][C_SLOWER] != yr[y][C_SLOWER]:
                        bad.append(("speed", ctx))
                # damage needs both Pokémon's HP read alike
                hp_same = abs(r0[6][C_HP] - r1[a1][C_HP]) < 1e-6 and abs(r1[6][C_HP] - r0[a0][C_HP]) < 1e-6
                if not hp_same:
                    compared["hp_skip"] += 1
                    continue
                for x, xr, xi, y, yr, yi in ((6, r0, i0, a1, r1, i1), (6, r1, i1, a0, r0, i0)):
                    for j, m in enumerate(_moves(xi[x])):
                        if not m:
                            continue
                        k = _moves(yi[y]).index(m)
                        va = [xr[x][MB + MS * j + c] for c in SLOT_COLS]
                        vb = [yr[y][MB + MS * k + c] for c in SLOT_COLS]
                        compared["moves"] += 1
                        if va != vb:
                            bad.append(("damage", (rbr, step, g, x, y), m, va, vb))
            env.act(pair_actions(env, SEED + 31 * step + rbr))
    say("damage mirror: %s; differences %d" % (compared, len(bad)), bad[:5])
    assert compared["pairs"] > 500 and compared["moves"] > 3000, compared
    assert not bad, bad[:10]


def test_game_tensors_equal_observe_tensors():
    """`Game.tensors(seat, oracle=True)` and `game_tensors(..., oracle=...)` on views snapshots equal the
    batch's oracle entries; a Game from `game_from_battle` (truth unknown) raises CGError."""
    n = 24
    env = cg.BatchEnv(None, n, seed=SEED + 801)
    checked = 0
    raised = 0
    for step in range(80):
        obs = env.observe_tensors(oracle=True)
        seats, kinds = obs.seat.tolist(), obs.kind.tolist()
        games, gseats, gs = [], [], []
        for g in range(n):
            if kinds[g] == cg.KIND_PREVIEW:
                continue
            snap = env.snapshot(g, views=True)
            t = snap.tensors(seats[g], oracle=True)
            assert not one_vs_batch(t, obs, g, n), (step, g, one_vs_batch(t, obs, g, n))
            games.append(snap)
            gseats.append(seats[g])
            gs.append(g)
            checked += 1
            if step % 10 == 0 and len(gs) == 1:
                b = env.battle(g, seats[g])
                seen = [i for i, p in enumerate(b.opponent_team) if p.revealed]
                act = [i for i, p in enumerate(b.opponent_team) if p.active]
                order = act + [i for i in seen if i not in act]
                order += [i for i in range(6) if i not in order][: 3 - len(order)]
                mine = env.battle(g, 1 - seats[g]).team
                guesses = [{"slot": i, "moves": [m for m, _ in mine[i].moves]} for i in order[:3]]
                live, _ = cg.game_from_battle(b, guesses, seat=seats[g])
                live.tensors(seats[g])
                try:
                    live.tensors(seats[g], oracle=True)
                    raise AssertionError("oracle on a Game from a live Battle must raise")
                except cg.CGError as e:
                    assert "not known" in str(e)
                try:
                    cg.game_tensors([live], [seats[g]], oracle=True)
                    raise AssertionError("game_tensors oracle on a Game from a live Battle must raise")
                except cg.CGError:
                    raised += 1
                cg.game_tensors([live, snap], [seats[g], seats[g]], oracle=[False, True])
        if games:
            for threads in (1, 4):
                bt = cg.game_tensors(games, gseats, threads=threads, oracle=True)
                for i, g in enumerate(gs):
                    assert not one_vs_batch(_one(bt, i, len(gs)), obs, g, n), (step, g)
            # per-entry flags: off entries are the plain observation
            flags = [i % 2 == 0 for i in range(len(gs))]
            mixed = cg.game_tensors(games, gseats, oracle=flags)
            plain = cg.game_tensors(games, gseats)
            for i in range(len(gs)):
                src = bt if flags[i] else plain
                assert [k for k in mixed._fields if entry(getattr(mixed, k), i, len(gs)) != entry(getattr(src, k), i, len(gs))] == []
        env.act(pair_actions(env, SEED + step))
    say("game tensors: %d views checked, %d raised" % (checked, raised))
    assert checked > 1000 and raised > 0


def _one(bt, i, n):
    """Entry i of a batch Tensors as a one-game Tensors of byte buffers and ints."""
    o = {}
    for k in bt._fields:
        a = getattr(bt, k)
        o[k] = a.tolist()[i] if k in ("seat", "kind", "decision") else _Bytes(entry(a, i, n))
    return type(bt)(**o)


def test_threads_change_nothing():
    """Oracle observations on 1 and 8 threads, and on an environment built with 8 workers, are identical."""
    n = 96
    a = cg.BatchEnv(None, n, seed=SEED + 901)
    b = cg.BatchEnv(None, n, seed=SEED + 901, threads=8)
    rng = random.Random(SEED + 3)
    for step in range(60):
        mask = [rng.random() < 0.7 for _ in range(n)]
        x = copy(a.observe_tensors(oracle=mask, threads=1))
        y = copy(a.observe_tensors(oracle=mask, threads=8))
        z = copy(b.observe_tensors(oracle=mask))
        assert x == y == z, step
        acts = pair_actions(a, SEED + step)
        a.act(acts)
        b.act(acts)


def test_mask_forms():
    """True, bool[N] (the pending seat) and bool[N, 2] (by seat) agree; a wrong shape raises."""
    n = 16
    env = cg.BatchEnv(None, n, seed=SEED + 951)
    for step in range(30):
        env.act(pair_actions(env, step))
    seats = env.pending()[0].tolist()
    all_on = copy(env.observe_tensors(oracle=True))
    assert copy(env.observe_tensors(oracle=[True] * n)) == all_on
    assert copy(env.observe_tensors(oracle=[[True, True]] * n)) == all_on
    by_seat = [[s == 0, s == 1] for s in seats]
    assert copy(env.observe_tensors(oracle=by_seat)) == all_on
    other = [[s == 1, s == 0] for s in seats]
    assert copy(env.observe_tensors(oracle=other)) == copy(env.observe_tensors())
    for bad in ([True] * (n + 1), [[True] * 3] * n):
        try:
            env.observe_tensors(oracle=bad)
            raise AssertionError("bad oracle shape accepted")
        except ValueError:
            pass


if __name__ == "__main__":
    tests = [(k, f) for k, f in sorted(globals().items()) if k.startswith("test_") and callable(f)]
    failed = 0
    for name, f in tests:
        try:
            f()
            print("ok  ", name)
        except Exception as e:  # noqa: BLE001
            failed += 1
            print("FAIL", name, repr(e)[:2000])
    print("%d passed, %d failed" % (len(tests) - failed, failed))
    sys.exit(1 if failed else 0)
