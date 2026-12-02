"""Tests of the oracle observation (`observe_tensors(oracle=...)`, `Game.tensors(seat, oracle=True)`,
`game_tensors(..., oracle=...)`) and of the caller's `opp_sets`: off it changes nothing; on, the opponent's
rows hold the truth (labels' conventions), damage and speed agree with the other seat's view of its own
team, nothing is kept, and threads change nothing; the labels' true sets fed back as `opp_sets` give
exactly the oracle arrays, bad sets fall back and are counted, and the two fills align. Plain script or pytest: PYTHONPATH=python python python/tests/test_oracle.py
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
C_ACTIVE = F["F3-9"].offset
C_HP = F["F3-1"].offset
C_STATS = F["F2-4.1"].offset
C_FASTER = F["F5-1.1"].offset
C_SLOWER = F["F5-1.2"].offset
I_SPECIES = F["F1-3"].offset
I_ITEM = F["F2-6"].offset
I_ABILITY = F["F2-7"].offset
I_MOVES = F["F7-13"].offset
# per move slot: effectiveness, damage min and max
SLOT_COLS = [F[k].offset for k in ("F7-18", "F7-19.1", "F7-19.2")]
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
                assert kinds[g] != cg.KIND_PREVIEW
                on = mask[g][seats[g]]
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
    """With the oracle on, their rows 3..5 of every turn and replace request (both seats, both delivery
    orders) show the labels' truth by token row: the four moves in the labels' slots, the item and the
    ability (the Battle's own reading where it has one: a used-up or removed item, a changed ability, a
    Mega form's). The rows the player's view fills are the same Pokémon in the same rows (seen ones first),
    the others are empty there; their preview slots are the seen ones of `opp_preview_seen`."""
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
            seen = nm.opp_preview_seen.tolist()
            seats, kinds, decs = o.seat.tolist(), o.kind.tolist(), o.decision.tolist()
            assert o.mask.tobytes() == nm.mask.tobytes() and o.opp_preview.tobytes() == nm.opp_preview.tobytes()
            assert o.opp_preview_seen.tobytes() == nm.opp_preview_seen.tobytes()
            for g in range(n):
                assert kinds[g] in (cg.KIND_TURN, cg.KIND_REPLACE)
                # our own rows' ids never change
                assert oids[g][:3] == nids[g][:3], (step, g)
                empty = [not any(nrows[g][r]) and not any(nids[g][r]) for r in range(3, 6)]
                pending[(g, decs[g])] = (seats[g], kinds[g], oids[g][3:], nids[g][3:], empty, seen[g], has_illusion(env, g, seats[g]))
            env.act(pair_actions(env, SEED + 1000 * rbr + step))
            lab = env.labels()
            valid, refused, ldec = lab.valid.tolist(), lab.refused.tolist(), lab.decision.tolist()
            ts, tm, ti, ta = lab.opp_true_slot.tolist(), lab.opp_true_moves.tolist(), lab.opp_true_item.tolist(), lab.opp_true_ability.tolist()
            for g in range(n):
                for seat_ in (0, 1):
                    if not valid[g][seat_]:
                        continue
                    p = pending.pop((g, ldec[g][seat_]), None)
                    if p is None or refused[g][seat_]:
                        continue
                    seat, kind, oid, nid, empty, seen_g, illusion = p
                    assert seat == seat_
                    if illusion:
                        skipped["illusion"] += 1
                        continue
                    key = (seat, kind, rbr)
                    count[key] = count.get(key, 0) + 1
                    slots = ts[g][seat]
                    assert sorted(set(slots)) == sorted(slots) and all(0 <= x < 6 for x in slots), slots
                    # the seen ones first, in the player's rows; then the empty rows
                    k = sum(1 for e in empty if not e)
                    assert empty == [False] * k + [True] * (3 - k), empty
                    assert sorted(slots[:k]) == sorted(i for i in range(6) if seen_g[i]), (slots, seen_g)
                    for r in range(3):
                        ctx = (step, g, seat, kind, rbr, 3 + r)
                        if empty[r]:
                            assert nid[r] == [0] * cg.SHAPES["row_ids"][1], ctx
                        else:
                            assert oid[r][I_SPECIES] == nid[r][I_SPECIES], ctx
                        want_item = nid[r][I_ITEM] or ti[g][seat][r]
                        want_ab = nid[r][I_ABILITY] or ta[g][seat][r]
                        assert oid[r][I_ITEM] == want_item, (ctx, oid[r][I_ITEM], nid[r][I_ITEM], ti[g][seat][r])
                        assert oid[r][I_ABILITY] == want_ab, (ctx, oid[r][I_ABILITY], nid[r][I_ABILITY], ta[g][seat][r])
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
    oracle shows of the opposing active (row 3: ids, stats, each move's effectiveness and damage range on
    our active, speed relations) equals what the other seat shows of the same Pokémon as its own, where
    everything really is known. Skipped where the two HP readings differ (own exact, theirs a whole
    percent; damage can depend on HP) and for rosters with Illusion. A transformed Pokemon shows the stats
    it copied in both views; the one named exception: its copied moves in its own seat's view are only
    those that seat's Battle has seen used (the Battle does not read them from the request), so there they
    can be fewer, and only the moves both views show are compared."""
    n = 32
    compared = {"pairs": 0, "moves": 0, "hp_skip": 0, "transform": 0, "copied_moves": 0}
    bad = []
    for rbr in (True, False):
        env = cg.BatchEnv(None, n, seed=SEED + 701 + rbr, replace_before_rows=rbr)
        for step in range(120):
            seats, kinds = env.pending()
            seats, kinds = seats.tolist(), kinds.tolist()
            for g in range(n):
                if seats[g] != 0 or kinds[g] != cg.KIND_TURN or has_illusion(env, g, 0) or has_illusion(env, g, 1):
                    continue
                transform = _transform_in_play(env, g)
                compared["transform"] += transform
                snap = env.snapshot(g, views=True)
                t0, t1 = snap.tensors(0, oracle=True), snap.tensors(1, oracle=True)
                if t1.kind != cg.KIND_TURN:
                    continue
                r0, r1 = t0.rows.tolist(), t1.rows.tolist()
                i0, i1 = t0.row_ids.tolist(), t1.row_ids.tolist()
                a0, a1 = _active_row(r0), _active_row(r1)
                compared["pairs"] += 1
                # (their active in one view, the same Pokémon as our active in the other)
                for x, xr, xi, y, yr, yi in ((3, r0, i0, a1, r1, i1), (3, r1, i1, a0, r0, i0)):
                    ctx = (rbr, step, g, x, y)
                    for k in (I_SPECIES, I_ITEM, I_ABILITY):
                        if xi[x][k] != yi[y][k]:
                            bad.append(("id", k, ctx, xi[x][k], yi[y][k]))
                    if xr[x][C_STATS : C_STATS + 6] != yr[y][C_STATS : C_STATS + 6]:
                        bad.append(("stats", ctx, xr[x][C_STATS : C_STATS + 6], yr[y][C_STATS : C_STATS + 6]))
                    if sorted(_moves(xi[x])) != sorted(_moves(yi[y])):
                        # copied moves: the transformed Pokemon's own view has seen some of them only
                        own_seen = [m for m in _moves(yi[y]) if m]
                        if transform and all(m in _moves(xi[x]) for m in own_seen):
                            compared["copied_moves"] += 1
                        else:
                            bad.append(("moves", ctx, _moves(xi[x]), _moves(yi[y])))
                            continue
                    if xr[x][C_FASTER] != yr[y][C_FASTER] or xr[x][C_SLOWER] != yr[y][C_SLOWER]:
                        bad.append(("speed", ctx))
                # damage needs both Pokémon's HP read alike
                hp_same = abs(r0[3][C_HP] - r1[a1][C_HP]) < 1e-6 and abs(r1[3][C_HP] - r0[a0][C_HP]) < 1e-6
                if not hp_same:
                    compared["hp_skip"] += 1
                    continue
                for x, xr, xi, y, yr, yi in ((3, r0, i0, a1, r1, i1), (3, r1, i1, a0, r0, i0)):
                    for j, m in enumerate(_moves(xi[x])):
                        if not m or m not in _moves(yi[y]):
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


# ------------------------------------------------------------------------------------------- opp_sets


def one_sets(lab, g, s):
    """Seat s's truth of game g from the labels, as one game's OppSets (no N axis)."""
    o = cg.new_opp_sets()
    for k in cg.OppSets._fields:
        v = getattr(lab, "opp_true_" + k).tolist()[g][s]
        dst = getattr(o, k)
        for i in range(3):
            if isinstance(v[i], list):
                for j, x in enumerate(v[i]):
                    dst[i, j] = x
            else:
                dst[i] = v[i]
    return o


def one_bytes(t):
    return tuple(getattr(t, k) if isinstance(getattr(t, k), int) else getattr(t, k).tobytes() for k in t._fields)


PRIOR = cg.Tensors._fields.index("opp_prior")


def no_prior(b):
    """`one_bytes` without `opp_prior`: the oracle's is the engine's options, `opp_sets` give obs's own
    computation with the truth (exact too, and the opposing choice live in it, but not always the same)."""
    return b[:PRIOR] + b[PRIOR + 1 :]


def test_true_sets_give_the_oracle():
    """The guarantee (contracts/MODEL.md section 10): the labels' `opp_true_*` fed back as `opp_sets` give
    exactly the oracle observation of that decision, with no fallback, through `BatchEnv.observe_tensors`,
    `Game.tensors`, `game_tensors` and `cg.tensors(battle)`, but `opp_prior`: the oracle's is the engine's
    options, the one `opp_sets` give is obs's computation with the truth; there the label's opposing choice
    is live (but under Illusion). Twin environments (same seeds and actions): one runs a step ahead and gives
    the labels of the decision the other one is still at. Games with no label for their pending seat yet
    (slot -1) get the player's view."""
    n = 32
    fed = viewed = games_fed = prior_differs = 0
    for rbr in (False, True):
        ahead = cg.BatchEnv(None, n, seed=SEED + 1101 + rbr, replace_before_rows=rbr)
        env = cg.BatchEnv(None, n, seed=SEED + 1101 + rbr, replace_before_rows=rbr, threads=3)
        snaps = {}  # (g, decision) -> (Game with views, seat, oracle Tensors of that Game)
        for step in range(150):
            plain = copy(env.observe_tensors())
            oracle = copy(env.observe_tensors(oracle=True))
            seats = env.pending()[0].tolist()
            dec_list = env.observe_tensors().decision.tolist()
            for g in range(n):
                if (g + step) % 7 == 0:
                    gm = env.snapshot(g, views=True)
                    snaps[(g, dec_list[g])] = (gm, seats[g], one_bytes(gm.tensors(seats[g], oracle=True)))
            acts = pair_actions(ahead, SEED + step)
            ahead.act(acts)
            lab = ahead.labels()
            sets = lab.opp_sets(seats)
            got = copy(env.observe_tensors(opp_sets=sets))
            fb = list(env.last_opp_sets_fallbacks)
            valid, refused, ldec = lab.valid.tolist(), lab.refused.tolist(), lab.decision.tolist()
            opp_action = lab.opp_action.tolist()
            slot = sets.slot.tolist()
            for g in range(n):
                s = seats[g]
                labelled = valid[g][s] and not refused[g][s] and ldec[g][s] == dec_list[g]
                if labelled:
                    assert slot[g][0] >= 0
                    bad = [k for k in got._fields if entry(_Bytes(getattr(got, k)), g, n) != entry(_Bytes(getattr(oracle, k)), g, n)]
                    prior_differs += "opp_prior" in bad
                    bad = [k for k in bad if k != "opp_prior"]
                    assert not bad and fb[g] == 0, (rbr, step, g, bad, fb[g])
                    pr = _floats(entry(_Bytes(got.opp_prior), g, n))
                    assert pr[opp_action[g][s]] > 0 or has_illusion(env, g, s), (rbr, step, g, opp_action[g][s], pr)
                    fed += 1
                else:
                    assert slot[g] == [-1, -1, -1] and fb[g] == 0
                    assert [k for k in got._fields if entry(_Bytes(getattr(got, k)), g, n) != entry(_Bytes(getattr(plain, k)), g, n)] == []
            # one Battle: cg.tensors(battle, opp_sets=...) of a labelled game
            for g in range(n):
                s = seats[g]
                if valid[g][s] and not refused[g][s] and ldec[g][s] == dec_list[g]:
                    t, k = cg.tensors(env.battle(g), opp_sets=one_sets(lab, g, s), return_fallbacks=True)
                    differ = [x for x in one_vs_batch(t, _batch(oracle), g, n) if x != "opp_prior"]
                    assert k == 0 and not differ, (step, g, differ)
                    break
            # the snapshots whose decision is labelled now: Game.tensors and game_tensors
            games, gseats, sets_b, want = [], [], [], []
            for g in range(n):
                for s in (0, 1):
                    key = (g, ldec[g][s])
                    if valid[g][s] and not refused[g][s] and key in snaps:
                        gm, seat, ot = snaps.pop(key)
                        assert seat == s
                        os_ = one_sets(lab, g, s)
                        t = gm.tensors(s, opp_sets=os_)
                        assert gm.last_opp_sets_fallbacks == 0 and no_prior(one_bytes(t)) == no_prior(ot), (step, g, s)
                        games.append(gm)
                        gseats.append(s)
                        sets_b.append(os_)
                        want.append(ot)
                        viewed += 1
            if games:
                k = len(games)
                batch_sets = cg.new_opp_sets(k)
                for i, os_ in enumerate(sets_b):
                    for f in cg.OppSets._fields:
                        _put(getattr(batch_sets, f), i, getattr(os_, f))
                fbk = cg.env._zeros_i32(k)
                bt = cg.game_tensors(games, gseats, threads=2, opp_sets=batch_sets, set_fallbacks=fbk)
                assert list(fbk) == [0] * k
                for i in range(k):
                    assert no_prior(one_bytes(_one_bytes(bt, i, k))) == no_prior(want[i]), (step, i)
                games_fed += k
            env.act(acts)
            for k in list(snaps):
                if k[1] < min(dec_list) - 40:
                    del snaps[k]
    say("true sets: %d batch entries fed (opp_prior not the engine's in %d), %d Game views, %d game_tensors entries" % (fed, prior_differs, viewed, games_fed))
    assert fed > 1500 and viewed > 300 and games_fed == viewed


def _put(dst, i, src):
    """dst[i] = src for typed arrays with or without numpy."""
    flat = memoryview(src).cast("B")
    d = memoryview(dst).cast("B")
    per = len(flat)
    d[i * per : (i + 1) * per] = flat


def _batch(t):
    """A Tensors of bytes as something `one_vs_batch` reads (seat, kind, decision from the bytes)."""
    import struct

    o = {}
    for k in t._fields:
        b = getattr(t, k)
        if k in ("seat", "kind"):
            o[k] = _List(list(b))
        elif k == "decision":
            o[k] = _List(list(struct.unpack("<%dq" % (len(b) // 8), b)))
        else:
            o[k] = _Bytes(b)
    return type(t)(**o)


class _List:
    def __init__(self, v):
        self.v = v

    def tolist(self):
        return self.v


def _one_bytes(bt, i, n):
    """Entry i of a batch as a one-game Tensors (ints for seat, kind, decision)."""
    o = {}
    for k in bt._fields:
        a = getattr(bt, k)
        o[k] = int(a.tolist()[i]) if k in ("seat", "kind", "decision") else _Bytes(entry(a, i, n))
    return type(bt)(**o)


def _learnable(table, species, n_moves):
    return [m for m in range(1, n_moves) if table[species, m]]


def test_bad_sets_fall_back_and_are_counted():
    """Sets that are illegal or contradict what was shown fall back (revealed moves only, the item shown or
    none, the ability shown or the species' first, neutral nature, no points) and are counted per game;
    the other games of the batch are untouched. The fallback is exactly the empty guess of that field."""
    n = 24
    ahead = cg.BatchEnv(None, n, seed=SEED + 1201)
    env = cg.BatchEnv(None, n, seed=SEED + 1201)
    table = cg.learnset_table()
    n_moves = cg.VOCAB["moves"]
    checked = {"points": 0, "nature": 0, "move": 0, "slot": 0, "ability": 0}
    for step in range(120):
        seats = env.pending()[0].tolist()
        oracle = copy(env.observe_tensors(oracle=True))
        acts = pair_actions(ahead, SEED + step)
        ahead.act(acts)
        lab = ahead.labels()
        good = lab.opp_sets(seats)
        dec = env.observe_tensors().decision.tolist()
        ok = [bool(lab.valid.tolist()[g][seats[g]]) and not lab.refused.tolist()[g][seats[g]] and lab.decision.tolist()[g][seats[g]] == dec[g] for g in range(n)]
        preview = env.observe_tensors().opp_preview.tolist()
        if sum(ok) < 4:
            env.act(acts)
            continue
        for what in checked:
            bad = cg.new_opp_sets(n)
            for f in cg.OppSets._fields:
                memoryview(getattr(bad, f)).cast("B")[:] = memoryview(getattr(good, f)).cast("B")
            empty = cg.new_opp_sets(n)  # the same with that field's fallback
            for f in cg.OppSets._fields:
                memoryview(getattr(empty, f)).cast("B")[:] = memoryview(getattr(good, f)).cast("B")
            spoiled = []
            for g in range(n):
                if not ok[g] or g % 2:
                    continue
                if what == "points":
                    bad.points[g, 0, 0] = 40  # over 32 in one stat
                    for j in range(6):
                        empty.points[g, 0, j] = 0
                elif what == "nature":
                    bad.nature[g, 1] = 30  # no such nature
                    empty.nature[g, 1] = 23  # serious
                elif what == "slot":
                    bad.slot[g, 2] = bad.slot[g, 1]  # two rows, one preview slot
                elif what == "ability":
                    bad.ability[g, 0] = 0x7FFF  # no such ability
                elif what == "move":
                    species = preview[g][good.slot.tolist()[g][0]]
                    cant = next(m for m in range(1, n_moves) if not table[species, m])
                    bad.moves[g, 0, 3] = cant
                spoiled.append(g)
            if not spoiled:
                continue
            got = copy(env.observe_tensors(opp_sets=bad))
            fb = list(env.last_opp_sets_fallbacks)
            for g in range(n):
                if g in spoiled:
                    assert fb[g] >= 1, (what, step, g, fb[g])
                elif ok[g]:
                    assert fb[g] == 0
                    # (opp_prior: the oracle's is the engine's options, opp_sets give obs's)
                    assert [k for k in got._fields if k != "opp_prior" and entry(_Bytes(getattr(got, k)), g, n) != entry(_Bytes(getattr(oracle, k)), g, n)] == [], (what, g)
            if what in ("points", "nature"):
                want = copy(env.observe_tensors(opp_sets=empty))
                assert list(env.last_opp_sets_fallbacks) == [0] * n
                for g in spoiled:
                    assert [k for k in got._fields if entry(_Bytes(getattr(got, k)), g, n) != entry(_Bytes(getattr(want, k)), g, n)] == [], (what, g)
            # whatever falls back, no feature is missing: the truth path fills every value
            for g in spoiled:
                v = _floats(entry(_Bytes(got.rows), g, n))
                w = len(v) // 6
                assert not [c for r in range(6) for c in MISSING_COLS if v[r * w + c] == -1.0], (what, g)
            checked[what] += len(spoiled)
        env.act(acts)
    say("bad sets: %s" % checked)
    assert all(v > 20 for v in checked.values()), checked


MISSING_COLS = sorted(c for f in cg.FEATURES.values() if f.missing and f.block == "rows" for c in f.columns())


def _transform_in_play(env, g):
    """Either active can Transform (Ditto, Imposter, the move Transform; a transformed Pokémon lists the
    copied moves): the named exception of the alignment."""
    for s in (0, 1):
        b = env.battle(g, s)
        for a in (b.active_pokemon, b.opponent_active_pokemon):
            if a is not None and (a.species == "ditto" or a.ability == "imposter" or any(m == "transform" for m, _ in a.moves)):
                return True
    return False


def _floats(b):
    import struct

    return struct.unpack("<%df" % (len(b) // 4), b)


def test_two_fills_align():
    """For the same decision of played games, every element where the player's view differs from the
    oracle's is -1 (a float the player cannot know), an id 0, or in a row or move slot the player's view
    leaves empty; named exceptions: item gone (F2-2) and a called move outside the set (`reveal` drops it).
    A transformed active needs none: both fills show the stats it copied where the player knows them. `mask`, `field`, `last`, `last_ids` and the preview arrays never differ; `opp_prior` is exact only
    with the truth and is not compared."""
    n = 48
    seen = {"decisions": 0, "differ": 0, "minus_one": 0, "empty_row": 0, "empty_slot": 0, "id0": 0, "item_gone": 0, "field_minus_one": 0}
    excused = 0
    gone = cg.FEATURES["F2-2"].offset
    slot0 = cg.FEATURES["F7-13"].offset
    for rbr in (False, True):
        env = cg.BatchEnv(None, n, seed=SEED + 1301 + rbr, replace_before_rows=rbr)
        for step in range(100):
            p = env.observe_tensors()
            pr, pi, pf = p.rows.tolist(), p.row_ids.tolist(), p.field.tolist()
            same = [k for k in ("mask", "last", "last_ids", "opp_preview", "opp_preview_seen", "seat", "kind", "decision")]
            plain = copy(p)
            o = env.observe_tensors(oracle=True)
            for k in same:
                assert getattr(o, k).tobytes() == getattr(plain, k), (k, step)
            orr, oi, of = o.rows.tolist(), o.row_ids.tolist(), o.field.tolist()
            for g in range(n):
                # the field differs only where the player's view is -1 (a setter's item, their trap or Mega)
                for c, (a, b) in enumerate(zip(pf[g], of[g])):
                    assert a == b or a == -1.0, (rbr, step, g, "field", c, a, b)
                    seen["field_minus_one"] += a != b
                seen["decisions"] += 1
                bad = []
                for r in range(6):
                    empty = not any(pr[g][r]) and not any(pi[g][r])
                    if empty:
                        seen["empty_row"] += pr[g][r] != orr[g][r]
                        continue
                    for j in range(len(pi[g][r])):
                        if pi[g][r][j] != oi[g][r][j]:
                            if pi[g][r][j] == 0:
                                seen["id0"] += 1
                            else:
                                bad.append(("id", r, j, pi[g][r][j], oi[g][r][j]))
                    for c in range(len(pr[g][r])):
                        a, b = pr[g][r][c], orr[g][r][c]
                        if a == b:
                            continue
                        seen["differ"] += 1
                        if a == -1.0:
                            seen["minus_one"] += 1
                        elif c == gone:
                            seen["item_gone"] += 1
                        elif MB <= c < MB + 4 * MS and pi[g][r][slot0 + (c - MB) // MS] == 0:
                            seen["empty_slot"] += 1
                        else:
                            bad.append(("row", r, c, a, b))
                if bad:
                    # a called move: the move ids differ in a slot the player's view filled
                    if any(x[0] == "id" and x[2] >= slot0 for x in bad):
                        excused += 1
                        continue
                    raise AssertionError((rbr, step, g, bad[:6]))
            env.act(pair_actions(env, SEED + 7 * step + rbr))
    say("alignment: %s; excused decisions %d" % (seen, excused))
    assert seen["decisions"] > 9000 and seen["minus_one"] > 10000 and seen["empty_row"] > 100
    assert excused <= seen["decisions"] // 200, excused


def test_without_numpy():
    """The same API with numpy blocked (memoryviews): a callable picker, shapes, `Labels.opp_sets`, and the
    true sets giving the oracle arrays with no fallback."""
    import subprocess

    code = (
        "import sys; sys.modules['numpy'] = None\n"
        "import champions_gym as cg\n"
        "assert cg.obs.np is None and cg.env.np is None\n"
        "pick = lambda b: [3, 1, 0]\n"
        "ahead, env = cg.BatchEnv(None, 12, seed=5, picker=pick), cg.BatchEnv(None, 12, seed=5, picker=pick)\n"
        "t = env.observe_tensors()\n"
        "assert isinstance(t.rows, memoryview) and t.rows.shape == (12, 6, 309) and t.mask.shape == (12, 14)\n"
        "assert t.opp_preview.shape == (12, 6) and t.opp_preview_seen.format == 'B'\n"
        "assert list(env.battle(0, 1).picks) == [3, 1, 0]\n"
        "o = cg.new_opp_sets(4); assert o.slot.tolist() == [[-1] * 3] * 4 and o.points.shape == (4, 3, 6)\n"
        "fed = 0\n"
        "for step in range(60):\n"
        "    seats = env.pending()[0].tolist(); dec = env.observe_tensors().decision.tolist()\n"
        "    oracle = [bytes(x) for x in [env.observe_tensors(oracle=True).rows]][0]\n"
        "    acts = ahead.builtin_actions('tower'); ahead.act(acts); lab = ahead.labels()\n"
        "    sets = lab.opp_sets(seats)\n"
        "    assert sets.moves.shape == (12, 3, 4) and sets.slot.format == 'b'\n"
        "    got = bytes(env.observe_tensors(opp_sets=sets).rows)\n"
        "    per = len(got) // 12\n"
        "    for g in range(12):\n"
        "        if lab.valid[g, seats[g]] and not lab.refused[g, seats[g]] and lab.decision[g, seats[g]] == dec[g]:\n"
        "            assert got[g * per:(g + 1) * per] == oracle[g * per:(g + 1) * per] and env.last_opp_sets_fallbacks[g] == 0\n"
        "            fed += 1\n"
        "    env.act(acts)\n"
        "print(fed)\n"
    )
    env = dict(os.environ, PYTHONPATH=os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."), PYTHONDONTWRITEBYTECODE="1")
    p = subprocess.run([sys.executable, "-c", code], capture_output=True, text=True, env=env, timeout=300)
    assert p.returncode == 0, p.stderr
    assert int(p.stdout) > 100, p.stdout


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
