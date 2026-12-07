"""lookahead with a Python scorer (champions_gym.scorer, contracts/SCORER.md). Plain-script mode:
PYTHONPATH=python python python/tests/test_scorer.py"""

import hashlib
import json
import os
import sys

import champions_gym as cg
from champions_gym import _cg
from champions_gym.live import Session
from champions_gym.neural import ModelMismatch
from champions_gym.scorer import Material, ScorerPlayer

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

try:
    import numpy as np
except ImportError:  # the tests run with or without numpy
    np = None


def script_value(our_action, their_action, world):
    return 0.1 * our_action - 0.02 * their_action + 0.001 * world


def script_odds(world):
    if world % 3 == 2:  # nothing on a choice: all equal
        return [1.0 if k >= 11 else 0.0 for k in range(14)]
    return [float(k + 1) for k in range(14)]  # 13, never a choice, is dropped


class Script:
    """Answers that make the scores computable: a leaf's value from our action, their action and the world,
    0.5 at roots; odds per world (`script_odds`). Keeps a digest of every batch."""

    scale = (-1.0, 1.0)

    def __init__(self, history=0):
        self.history = history
        self.batches = []
        self.digests = []

    def score(self, b):
        n = b.n
        values = []
        odds = []
        for i in range(n):
            w = int(b.world[i])
            values.append(0.5 if b.root[i] or b.history[i] or b.between[i] else script_value(int(b.our_action[i]), int(b.their_action[i]), w))
            odds.append(script_odds(w))
        self.batches.append(b)
        h = hashlib.sha256(json.dumps([b.battle_key, b.turn, b.worlds]).encode())
        for k in ("world", "root", "root_index", "ours", "theirs", "our_action", "their_action", "history", "after", "between", "prev"):
            h.update(bytes(memoryview(b[k])))
        for k in cg.Tensors._fields:
            h.update(bytes(memoryview(b[k])))
        self.digests.append(h.hexdigest())
        return values, odds, {"n": n}


class Checked(ScorerPlayer):
    """Checks every searched decision's notes against the scores by hand."""

    def __init__(self, scorer, name="lookahead"):
        super().__init__(name, scorer=scorer)
        self.checked = self.uniform = self.dropped = 0

    def choose_move(self, battle):
        before = len(self.scorer.batches)
        a = super().choose_move(battle)
        if len(self.scorer.batches) == before:
            return a
        assert len(self.scorer.batches) == before + 1, "one call per decision"
        b = self.scorer.batches[-1]
        n = self.search_notes()
        sc = n["scorer"]
        assert sc["positions"] == b.n and sc["notes"] == {"n": b.n} and sc["value"] == 0.5
        assert sc["history"] == sum(int(x) for x in b.history)
        assert b.worlds == [w["id"] for w in n["worlds"]]
        totals = [[0.0, 0.0] for _ in n["actions"]]
        for wi, w in enumerate(n["worlds"]):
            assert len(w["odds"]) == len(w["theirs"]) == len(w["opp_actions"])
            assert w["value"] == 0.5
            o = script_odds(wi)
            ent = w["opp_actions"]
            raw = [o[e] / ent.count(e) for e in ent]
            s = sum(raw)
            want = [x / s for x in raw] if s > 0 else [1.0 / len(raw)] * len(raw)
            self.uniform += s == 0
            self.dropped += s > 0
            assert all(abs(x - y) < 1e-6 for x, y in zip(w["odds"], want)), (w["odds"], want)
            for i, act in enumerate(n["actions"]):
                row = w["matrix"][i]
                for j, m in enumerate(row):
                    if m is not None:
                        v = script_value(act["action"], ent[j], wi)
                        assert abs(m - v) < 1e-6 or m in (-1.0, 0.0, 1.0), (m, v)
                ok = [j for j, m in enumerate(row) if m is not None]
                if not ok:
                    assert w["scores"][i] is None
                    continue
                pw = sum(want[j] for j in ok)
                mean = sum(want[j] * row[j] for j in ok) / pw
                s_i = 0.8 * mean + 0.2 * min(row[j] for j in ok)
                assert abs(w["scores"][i] - s_i) < 1e-6
                totals[i][0] += s_i * w["weight"]
                totals[i][1] += w["weight"]
        for i, act in enumerate(n["actions"]):
            if totals[i][1] > 0:
                assert abs(act["score"] - totals[i][0] / totals[i][1]) < 1e-6
        self.checked += 1
        return a


def test_hand_computable_scores():
    # the scores by hand are the scorer's values alone: `rewardmix` off (its default is 0.1 since 0.9.0.dev15)
    p = Checked(Script(history=4), name="lookahead@rewardmix=0")
    r = cg.play_games(p, "tower", 12, seed=21, batch=4)
    assert len(r.games) == 12 and not p.errors
    assert p.checked > 80 and p.uniform > 20 and p.dropped > 50, (p.checked, p.uniform, p.dropped)
    # at most 4 history positions per world, before its root
    b = p.scorer.batches[-1]
    for w in range(len(b.worlds)):
        idx = [i for i in range(b.n) if int(b.world[i]) == w]
        h = [i for i in idx if b.history[i]]
        assert len(h) <= 4 and h == idx[: len(h)] and b.root[idx[len(h)]]
        rest = idx[len(h) + 1 :]
        assert all(int(b.kind[i]) in (1, 3) for i in rest if not b.between[i]), "no leaf at a replace request"
        assert all(int(b.kind[i]) == 2 for i in rest if b.between[i]), "a between position is our replace request"
        assert all(b.between[int(b.prev[i])] and int(b.prev[i]) < i for i in rest if int(b.prev[i]) >= 0)


class PreviewRec:
    """Keeps every batch; at a team preview the value rises with our option, so the last one wins."""

    scale = (-1.0, 1.0)

    def __init__(self):
        self.batches = []

    def score(self, b):
        self.batches.append(b)
        v = [0.01 * int(b.ours[i]) if b.preview else 0.0 for i in range(b.n)]
        return v, [[1.0] * 14 for _ in range(b.n)]


def test_the_preview_asks_the_scorer_once():
    """0.9.0.dev7 (contracts/SCORER.md section 2.2): `ScorerPlayer.teampreview` sends one batch marked
    `preview`, one position per our option and their world (our first turn request), and its notes say what
    was asked and chosen."""
    sc = PreviewRec()
    # the owner's preview rules off (CG 0.9.0.dev14, 7 Dec 2026): every one of their 60 worlds
    p = ScorerPlayer("lookahead@previewmega=0,theirlead=none", scorer=sc)
    got = []
    orig = p.teampreview

    def tp(battle):
        k = orig(battle)
        got.append((list(k), p.search_notes(), len(sc.batches)))
        return k

    p.teampreview = tp
    cg.play_games(p, "tower", 3, seed=8, batch=1)
    assert got
    for k, n, nb in got:
        b = sc.batches[nb - 1]
        assert b.preview and b["preview"] and b.call == 1 and b.offset == 0
        assert b.n == len(n["options"]) * n["world_count"] == n["scorer"]["positions"] == 3600, (b.n, len(n["options"]), n["world_count"])
        assert list(b.worlds) == [w["id"] for w in n["worlds"] if w["used"]]
        assert all(int(x) == 1 for x in b.root) and all(int(x) == 1 for x in b.kind) and all(int(x) == 0 for x in b.level)
        assert [int(x) for x in b.ours[:60]] == list(range(60)) and all(int(x) == 0 for x in b.world[:60])
        assert n["preview"] and n["answered_by"] == "scorer" and n["chosen"] == len(n["options"]) - 1
        assert n["picks"] == k == n["options"][-1]["picks"]
    assert sum(1 for b in sc.batches if b.preview) == len(got)
    c = p.counts()
    assert c["scorer_previews"] == len(got) and c["preview_fallback"] == 0 and c["scorer_preview_positions"] == 3600 * len(got)
    assert c["scorer_calls"] == c["scorer_decisions"], "the turn counts are the turns' alone"
    st = p.status()
    assert st["previews"] == len(got) and st["preview_fallback"] == 0 and st["preview_errors"] == 0


class PlayoutRec:
    """At team preview: section 2.2's call valued by our option; in the playouts (calls 2 and up) our odds 1
    on the highest legal action (a dict with "ours"), their odds 1 on 0..3, values 0. `fail`: the playouts'
    calls raise."""

    scale = (-1.0, 1.0)

    def __init__(self, fail=False):
        self.batches = []
        self.fail = fail

    def score(self, b):
        self.batches.append((b.call, b.offset, b.n, bool(b.preview)))
        if b.preview and b.call >= 2 and self.fail:
            raise RuntimeError("scripted playout failure")
        values = [0.01 * int(b.ours[i]) if b.preview and b.call == 1 else 0.0 for i in range(b.n)]
        ours = []
        for i in range(b.n):
            legal = [k for k in range(14) if b.mask[i][k]]
            ours.append([1.0 if legal and k == legal[-1] else 0.0 for k in range(14)])
        return {"values": values, "odds": [[1.0] * 4 + [0.0] * 10 for _ in range(b.n)], "ours": ours}


def _previews(p, games, seed):
    got = []
    orig = p.teampreview

    def tp(battle):
        k = orig(battle)
        got.append((list(k), p.search_notes()))
        return k

    p.teampreview = tp
    cg.play_games(p, "tower", games, seed=seed, batch=1)
    return got


def test_preview_by_playouts():
    """contracts/SCORER.md section 2.3: with `previewplayouts=1` section 2.2's call comes first, then one
    call per playout turn (`preview` true, `call` 2 and up, `offset` following on), every playout of a round
    in its first call; our odds given, so none missing; the notes say the rounds and the choice."""
    sc = PlayoutRec()
    p = ScorerPlayer("lookahead@previewplayouts=1,previewms=0,previewturns=6,onemega=1", scorer=sc)
    got = _previews(p, 1, 12)
    assert got
    # the first preview: its batches up to the next preview's section 2.2 call
    k, n = got[0]
    x = n["playouts"]
    pv = [b for b in sc.batches if b[3]]
    assert pv[0][0] == 1 and pv[0][2] == n["scorer"]["positions"]
    pv = pv[: 1 + next((i for i, b in enumerate(pv[1:]) if b[0] == 1), len(pv) - 1)]
    rest = pv[1:]
    assert len(rest) == x["calls"] and sum(b[2] for b in rest) == x["positions"] > 0
    off = pv[0][2]
    for c, b in enumerate(rest):
        assert b[0] == min(c + 2, 255) and b[1] == off, (b, c, off)
        off += b[2]
    r0 = x["rounds"][0]
    assert rest[0][2] == r0["playouts"] == r0["options"] * r0["worlds_per_option"]
    assert x["ours_missing"] == 0 and x["failed"] == 0 and x["previewturns"] == 6
    assert x["turn_cap_hits"] + x["ended"] + x["cut"] == x["playouts"]
    assert n["answered_by"] == "scorer" and n["picks"] == k and n["chosen"] == x["chosen"]
    assert x["chosen"] in x["left"]
    assert len(x["options"]) == len(n["options"])
    c = p.counts()
    assert c["scorer_playout_previews"] == len(got) and c["scorer_playout_calls"] == sum(g[1]["playouts"]["calls"] for g in got)
    assert c["scorer_playout_positions"] == sum(g[1]["playouts"]["positions"] for g in got)
    assert c["preview_fallback"] == 0 and not p.errors


def test_preview_playouts_that_fail_keep_section_2_2s_pick():
    """A scorer that raises in the playouts: section 2.2's pick answers, counted as a preview fallback with
    its cause."""
    q = ScorerPlayer("lookahead@previewms=0,onemega=1", scorer=PlayoutRec())
    want = _previews(q, 1, 12)
    p = ScorerPlayer("lookahead@previewplayouts=1,previewms=0,onemega=1", scorer=PlayoutRec(fail=True))
    got = _previews(p, 1, 12)
    assert got and [g[0] for g in got] == [w[0] for w in want]
    for _, n in got:
        assert n["answered_by"] == "fallback" and n["reason"].startswith("preview: playouts: scorer: RuntimeError: scripted playout failure"), n["reason"]
        assert n["playouts"]["stop"] == "scorer_error" and n["chosen"] == n["playouts"]["turn_one_chosen"]
    c = p.counts()
    assert c["preview_fallback"] == c["scorer_preview_errors"] == len(got) and p.error_count == c["fallback"] + len(got)
    assert any(e.startswith("preview: playouts: scorer:") for e in p.errors)


def test_material_plays_games():
    p = ScorerPlayer("lookahead", scorer=Material(history=15))
    r = cg.play_games(p, "tower", 30, seed=5, batch=10)
    c = p.counts()
    assert len(r.games) == 30 and not p.errors and c["scorer_errors"] == 0
    assert c["scorer_calls"] == c["scorer_decisions"] == c["search"] + c["search_replace"]
    assert c["scorer_history"] > 0 and c["scorer_replaced"] > 0 and c["fallback"] * 50 <= c["decisions"]


def test_depth_and_scorer_refused():
    try:
        ScorerPlayer("lookahead@depth=5", scorer=Material())
    except cg.CGError as e:
        assert "depth=5" in str(e) and "depth 1..4" in str(e)
    else:
        raise AssertionError("depth=5 with a scorer must be refused")
    for bad in ("rootkeep=0", "keeptheirs=15", "mass=0", "keepours=12", "budget_ms=x"):
        try:
            ScorerPlayer("lookahead@" + bad, scorer=Material())
        except cg.CGError as e:
            assert bad.split("=")[0] in str(e)
        else:
            raise AssertionError(bad)
    for bad in [object(), type("NoScale", (), {"score": lambda self, b: None})()]:
        try:
            ScorerPlayer("lookahead", scorer=bad)
        except TypeError:
            pass
        else:
            raise AssertionError("refused")

    class Wrong(Material):
        info = {"contract": "0.6", "layout_hash": "x", "shapes": {}, "vocab": {}}

    try:
        ScorerPlayer("lookahead", scorer=Wrong())
    except ModelMismatch as e:
        assert "contract" in str(e)
    else:
        raise AssertionError("a scorer for another contract must be refused")


class Deep:
    """Material's values and odds, keeping every batch; with `ours` (a function of the action) our odds too,
    returned in a dict."""

    scale = (-1.0, 1.0)

    def __init__(self, ours=None):
        self.m = Material()
        self.ours = ours
        self.batches = []

    def score(self, b):
        v, o = self.m.score(b)
        self.batches.append(b)
        if self.ours is None:
            return v, o
        q = [[float(self.ours(a)) for a in range(14)] for _ in range(b.n)]
        return {"values": v, "odds": o, "ours": q, "notes": {"call": b.call}}


class Noted(ScorerPlayer):
    """Keeps every searched decision's notes and the batches of its calls."""

    def __init__(self, name, scorer):
        super().__init__(name, scorer=scorer)
        self.seen = []

    def choose_move(self, battle):
        before = len(self.scorer.batches)
        a = super().choose_move(battle)
        if len(self.scorer.batches) > before:
            self.seen.append((self.search_notes(), self.scorer.batches[before:], a))
        return a


def _check_levels(n, batches, depth):
    sc = n["scorer"]
    assert sc["depth"] == depth and sc["calls"] == len(batches) <= sc["depth_reached"] == n["depth"] <= depth
    assert sc["level_positions"] == [b.n for b in batches] and sc["positions"] == sum(b.n for b in batches)
    off = 0
    for c, b in enumerate(batches):
        assert b.call == c + 1 and b.offset == off
        for i in range(b.n):
            lv, par = int(b.level[i]), int(b.parent[i])
            if c == 0:
                assert par == -1 and lv == (0 if b.root[i] or b.history[i] else 1)
            else:
                prev = batches[c - 1]
                assert lv == c + 1 and prev.offset <= par < off and int(prev.level[par - prev.offset]) == c
        off += b.n


def test_deeper_without_our_odds():
    """A scorer returning (values, odds) only: depth 2 asks two calls a decision, depth 3 ranks our actions by
    the built-in worst case (counted and noted as missing)."""
    for depth in (2, 3):
        p = Noted("lookahead@depth=%d,worlds=1,budget_ms=0" % depth, Deep())
        cg.play_games(p, "tower", 1, seed=8, batch=1)
        assert p.seen and not p.errors
        for n, batches, _ in p.seen:
            _check_levels(n, batches, depth)
        c = p.counts()
        assert c["scorer_levels"] >= c["scorer_calls"] > c["scorer_decisions"]
        if depth == 3:
            assert c["scorer_ours_missing"] > 0 and sum(n["scorer"]["ours_missing"] for n, _, _ in p.seen) == c["scorer_ours_missing"]


def test_deeper_with_our_odds():
    """Our odds given (a dict with "ours"): no fallback, and below the root only the two best by them are
    searched: here the two highest legal actions of each parent position. Only kept root actions are chosen."""
    p = Noted("lookahead@depth=3,worlds=1,budget_ms=0", Deep(ours=lambda a: a + 1))
    cg.play_games(p, "tower", 1, seed=9, batch=1)
    assert p.seen and not p.errors and p.counts()["scorer_ours_missing"] == 0
    parents = 0
    for n, batches, a in p.seen:
        _check_levels(n, batches, 3)
        assert n["scorer"]["notes"] == {"call": len(batches)}
        acts = [x["action"] for x in n["actions"]]
        if n["answered_by"] == "scorer":
            assert n["scorer"]["kept"][acts.index(a)] is True
        for c in range(1, len(batches)):
            b, prev = batches[c], batches[c - 1]
            by = {}
            for i in range(b.n):
                by.setdefault(int(b.parent[i]), set()).add(int(b.our_action[i]))
            for par, got in by.items():
                legal = [k for k in range(14) if prev.mask[par - prev.offset][k]]
                want = set(legal[-2:]) if legal else {-1}
                assert got <= want, (got, legal)
                parents += 1
    assert parents > 20


def selfplay(seed):
    rec, _ = _cg.live_selfplay(cg.TEAMS, seed, "tower", "max_damage", True)
    return [json.loads(x) for x in rec]


def test_live_session_with_a_scorer():
    """A Session named with the scorer by path answers with notes.search: per world the odds lined up with
    `theirs`, the root's value, the positions asked and the time."""
    ms = [m for m in selfplay(41) if "type" in m]
    s = Session("lookahead", player_args={"scorer": "test_scorer:Script", "scorer_args": {"history": 15}})
    replies = [s.handle(m) for m in ms]
    orders = [r for r in replies if r and "order" in r]
    # a decision with one legal choice is answered without a search (notes {"answered_by": "single"})
    assert all(r["notes"]["search"]["answered_by"] in ("scorer", "single") for r in orders if "search" in r["notes"])
    searched = [r for r in orders if "search" in r["notes"] and r["notes"]["search"]["answered_by"] == "scorer"]
    assert len(orders) > 5 and len(searched) > 3 and not s.anomalies, s.anomalies
    for r in searched:
        n = r["notes"]["search"]
        for w in n["worlds"]:
            assert len(w["odds"]) == len(w["theirs"]) and abs(sum(w["odds"]) - 1) < 1e-6 and w["value"] == 0.5
        sc = n["scorer"]
        assert sc["positions"] > 0 and sc["value"] == 0.5 and sc["obs_ms"] >= 0 and sc["scorer_ms"] >= 0 and sc["notes"]["n"] == sc["positions"]
        assert "history" in sc and "replaced" in sc and n["depth"] == 1


def _session_batches(sent):
    sc_path = {"scorer": "test_scorer:Script", "scorer_args": {"history": 15}}
    s = Session("lookahead", player_args=sc_path)
    replies = [s.handle(m) for m in sent]
    return s, replies


def test_restart_gives_the_same_batches():
    """A Session restarted mid-battle (a new process: the earlier requests replayed with `played`) gives its
    scorer the same batches from then on as one that never restarted: the history is rebuilt from the
    replayed requests."""
    compared = with_history = 0
    for seed in (31, 33, 39, 44):
        ms = [m for m in selfplay(seed) if "type" in m]
        a, ra = _session_batches(ms)
        da = a._player.scorer.digests
        orders = {r["seq"]: r["order"] for r in ra if r and "order" in r}
        picks = next(r["picks"] for r in ra if r and "picks" in r)
        reqs = [i for i, m in enumerate(ms) if m["type"] == "decision_request"]
        cut = reqs[len(reqs) // 2]
        sent = []
        for i, m in enumerate(ms):
            m = dict(m)
            if i < cut:
                if m["type"] == "battle_start":
                    m["picks"] = picks
                elif m["type"] == "preview_request":
                    m["replay"] = True
                elif m["type"] == "decision_request":
                    m["played"] = orders[m["seq"]]
            sent.append(m)
        b, rb = _session_batches(sent)
        db = b._player.scorer.digests
        assert 0 < len(db) < len(da), (seed, len(db), len(da))
        assert db == da[len(da) - len(db) :], "seed %d: the batches after the restart differ" % seed
        assert [r["order"] for r in rb[cut:] if r and "order" in r] == [r["order"] for r in ra[cut:] if r and "order" in r]
        compared += len(db)
        with_history += sum(1 for x in b._player.scorer.batches if any(int(h) for h in x.history))
    assert compared >= 8 and with_history == compared, (compared, with_history)


def test_without_numpy():
    """The batch as memoryviews and the answers as plain lists: the material scorer plays without numpy."""
    import subprocess

    code = "\n".join(
        [
            "import sys; sys.modules['numpy'] = None",
            "import champions_gym as cg",
            "from champions_gym.scorer import ScorerPlayer, Material",
            "assert cg.obs.np is None",
            "p = ScorerPlayer('lookahead@worlds=2', scorer=Material(history=3))",
            "r = cg.play_games(p, 'tower', 2, seed=1, batch=2)",
            "c = p.counts(); assert not p.errors and c['scorer_calls'] > 5 and c['scorer_history'] > 0, (p.errors, c)",
            "print(c['scorer_calls'])",
        ]
    )
    env = dict(os.environ, PYTHONPATH=os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."), PYTHONDONTWRITEBYTECODE="1")
    p = subprocess.run([sys.executable, "-c", code], capture_output=True, text=True, env=env, timeout=300)
    assert p.returncode == 0, p.stderr[-2000:]
    assert int(p.stdout.strip()) > 5


class Flaky(Script):
    """Fails every third call; gives an `info` with a model id."""

    info = None

    def __init__(self, history=0):
        super().__init__(history)
        self.calls = 0
        self.info = {"model_id": "flaky-1", "model_hash": "abc"}

    def score(self, b):
        self.calls += 1
        if self.calls % 3 == 0:
            raise RuntimeError("flaky scorer failed on call %d" % self.calls)
        return super().score(b)


def test_status_and_who_answered():
    """`player_status` carries the scorer's info as given, its history and scale, the blend and the running
    counts; every reply says who answered (`notes.search.answered_by`), with the error when max damage did."""
    from champions_gym import neural

    orig = neural.check_info
    neural.check_info = lambda info: []  # the test's info names no layout
    try:
        s = Session("lookahead@blend=0.7", player_args={"scorer": "test_scorer:Flaky", "scorer_args": {"history": 5}})
    finally:
        neural.check_info = orig
    replies = []
    for seed in (31, 33):
        replies += [s.handle(m) for m in selfplay(seed) if "type" in m]
    orders = [r for r in replies if r and "order" in r]
    by = [r["notes"]["search"]["answered_by"] for r in orders]
    fell = [r for r in orders if r["notes"]["search"]["answered_by"] == "fallback"]
    assert set(by) <= {"scorer", "single", "fallback"} and "scorer" in by and fell, by
    assert all("flaky scorer failed" in r["notes"]["search"]["reason"] for r in fell)
    assert all(r["notes"]["search"]["reason"] is None for r in orders if r["notes"]["search"]["answered_by"] != "fallback")
    st = s.handle({"type": "status"})["status"]["player_status"]
    assert st["info"] == {"model_id": "flaky-1", "model_hash": "abc"} and st["history"] == 5 and st["scale"] == [-1.0, 1.0]
    assert st["blend"] == 0.7 and st["scorer_errors"] == len(fell) == st["fallback"] and st["scorer_calls"] == st["searched"]
    assert "flaky scorer failed" in st["last_error"]


class Odd(Script):
    """Answers in odd ways, by `mode`."""

    def __init__(self, mode, history=0):
        super().__init__(history)
        self.mode = mode
        self.calls = 0

    def score(self, b):
        self.calls += 1
        v, o, _ = super().score(b)
        if self.mode == "notes":
            if np is None:
                return v, o, {"a": 0.5, "b": [0, 1, 2], "c": float("nan"), "d": [2, float("inf")]}
            return v, o, {"a": np.float32(0.5), "b": np.arange(3), "c": float("nan"), "d": [np.int64(2), float("inf")]}
        if self.mode == "bad_notes":
            return v, o, {"x": object()}
        if self.mode == "cyclic_notes":
            d = {}
            d["self"] = d
            return v, o, d
        if self.mode == "deep_notes":
            d = []
            for _ in range(100000):
                d = [d]
            return v, o, d
        if self.mode == "transposed":
            if np is None:
                return v, [list(r) for r in zip(*o)]
            return np.asarray(v, dtype=np.float32), np.asarray(o, dtype=np.float32).T
        if self.mode == "interrupt" and self.calls == 2:
            raise KeyboardInterrupt()
        if self.mode == "fail":
            raise ValueError("always")
        return v, o


def _first_notes(mode):
    p = ScorerPlayer("lookahead@worlds=2", scorer=Odd(mode))
    seen = []

    class P(type(p)):
        pass

    orig = p.choose_move

    def choose(battle):
        a = orig(battle)
        n = p.search_notes()
        if n and n.get("answered_by") != "single":
            seen.append(n)
        return a

    p.choose_move = choose
    cg.play_games(p, "tower", 1, seed=3, batch=1)
    return p, seen


def test_scorer_notes_never_fail_a_decision():
    """RV-3: numpy numbers and arrays become plain numbers, non-finite ones null; notes that cannot be
    written are replaced by a short text and the decision keeps the scorer's answer."""
    p, seen = _first_notes("notes")
    n = seen[0]
    assert n["answered_by"] == "scorer" and n["scorer"]["notes"] == {"a": 0.5, "b": [0, 1, 2], "c": None, "d": [2, None]}, n["scorer"]
    p, seen = _first_notes("bad_notes")
    assert seen[0]["answered_by"] == "scorer" and seen[0]["scorer"]["notes"].startswith("notes not serialisable")
    assert not p.errors
    # a cycle or very deep nesting (RecursionError)
    for mode in ("cyclic_notes", "deep_notes"):
        p, seen = _first_notes(mode)
        assert seen[0]["answered_by"] == "scorer" and seen[0]["scorer"]["notes"].startswith("notes not serialisable"), (mode, seen[0])
        assert not p.errors


def test_odds_of_the_wrong_shape_are_refused():
    """RV-7: odds [14, N] are not read as [N, 14]."""
    p, seen = _first_notes("transposed")
    # the team preview's call fails too (0.9.0.dev7): its matchup preview answers, counted apart
    c, st = p.counts(), p.status()
    assert c["preview_fallback"] == c["scorer_preview_errors"] == st["preview_fallback"] == st["previews"] >= 1, (c, st)
    assert all(n["answered_by"] == "fallback" and "shape" in n["reason"] for n in seen) and p.error_count == len(seen) + c["preview_fallback"] > 1
    assert c["scorer_errors"] == c["fallback"] == len(seen) and "shape" in st["last_error"], (c, st)
    assert any(e.startswith("preview: scorer: ValueError: scorer odds: shape") for e in p.errors), p.errors


def test_an_interrupt_goes_through_and_failures_are_bounded():
    """RV-8: KeyboardInterrupt inside score() reaches the caller. RV-9: the failures kept are the last 100,
    with the count of all."""
    p = ScorerPlayer("lookahead@worlds=2", scorer=Odd("interrupt"))
    try:
        cg.play_games(p, "tower", 2, seed=3, batch=1)
    except KeyboardInterrupt:
        pass
    else:
        raise AssertionError("KeyboardInterrupt swallowed")
    c = p.counts()
    assert p.error_count == 0 and not p.errors and c["scorer_errors"] == 0 and c["fallback"] == 0, (p.errors, c)
    p = ScorerPlayer("lookahead@worlds=1", scorer=Odd("fail"))
    cg.play_games(p, "tower", 16, seed=4, batch=16)
    c = p.counts()
    assert len(p.errors) == 100 and p.error_count > 100 and c["fallback"] + c["preview_fallback"] == p.error_count and c["preview_fallback"] >= 16


def test_counts_from_another_thread_during_a_decision():
    """RV-4: counts and errors read from another thread while a decision runs wait for it, no error."""
    import threading

    got, threads = [], []

    class Reader(Script):
        def score(self, b):
            t = threading.Thread(target=lambda: got.append((sorted(player.counts()), player.errors, player.status()["searched"])))
            t.start()
            threads.append(t)
            return super().score(b)

    player = ScorerPlayer("lookahead@worlds=1", scorer=Reader())
    cg.play_games(player, "tower", 1, seed=5, batch=1)
    for t in threads:
        t.join(30)
    assert threads and len(got) == len(threads)


def test_preview_and_seed_in_a_session():
    """RV-5: a team preview reply carries no search notes of the last battle: since 0.9.0.dev7 it carries
    its own preview's (contracts/SCORER.md section 2.2). RV-6: the Session's seed reaches the scorer player."""
    s = Session("lookahead", seed=7, player_args={"scorer": "test_scorer:Script"})
    assert s._player._core.seed == 7
    replies = []
    for seed in (31, 33):
        replies += [s.handle(m) for m in selfplay(seed) if "type" in m]
    picks = [r for r in replies if r and "picks" in r]
    assert len(picks) == 2, picks
    for r in picks:
        n = r["notes"]["search"]
        assert n["preview"] is True and n["answered_by"] == "scorer" and n["reason"] is None and n["picks"] == r["picks"], n
        assert len(n["options"]) * n["world_count"] == n["scorer"]["positions"] and "actions" not in n


class Big(Material):
    """Material declaring a large memory per position (`memory_per_position`, SCORER.md 0.7.1 section 2.1 step 10),
    its batches kept."""

    memory_per_position = 256 << 10

    def __init__(self):
        super().__init__()
        self.batches = []

    def score(self, b):
        self.batches.append(b)
        return super().score(b)


def test_the_memory_bound():
    """`memory_mb` with a Python scorer: its `memory_per_position` counts, a level that would not fit is dropped
    and the notes and counts say so; 0 is no bound; a bad `memory_per_position` is refused."""
    p = Noted("lookahead@depth=3,worlds=4,budget_ms=0,memory_mb=64", Big())
    cg.play_games(p, "tower", 1, seed=8, batch=1)
    assert p.seen and not p.errors
    cut = [n for n, _, _ in p.seen if n["budget"]["cut_reason"] == "memory"]
    assert cut and p.counts()["scorer_memory"] == len(cut)
    for n, _, _ in p.seen:
        b = n["budget"]
        assert b["memory_mb"] == 64 and b["memory_estimated_mb"] <= 64, b
    p = Noted("lookahead@depth=3,worlds=4,budget_ms=0,memory_mb=0", Big())
    cg.play_games(p, "tower", 1, seed=8, batch=1)
    assert all(n["budget"]["cut_reason"] is None and n["budget"]["memory_mb"] == 0 for n, _, _ in p.seen)
    assert p.counts()["scorer_memory"] == 0

    class Bad(Material):
        memory_per_position = -1

    try:
        ScorerPlayer("lookahead@depth=2", scorer=Bad())
    except Exception as e:
        assert "memory_per_position" in str(e)
    else:
        raise AssertionError("a negative memory_per_position was taken")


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
