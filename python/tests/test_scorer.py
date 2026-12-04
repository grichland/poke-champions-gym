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
    p = Checked(Script(history=4))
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


def test_material_plays_games():
    p = ScorerPlayer("lookahead", scorer=Material(history=15))
    r = cg.play_games(p, "tower", 30, seed=5, batch=10)
    c = p.counts()
    assert len(r.games) == 30 and not p.errors and c["scorer_errors"] == 0
    assert c["scorer_calls"] == c["scorer_decisions"] == c["search"] + c["search_replace"]
    assert c["scorer_history"] > 0 and c["scorer_replaced"] > 0 and c["fallback"] * 50 <= c["decisions"]


def test_depth_and_scorer_refused():
    try:
        ScorerPlayer("lookahead@depth=2", scorer=Material())
    except cg.CGError as e:
        assert "depth" in str(e)
    else:
        raise AssertionError("depth=2 with a scorer must be refused")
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
    searched = [r for r in orders if "search" in r["notes"]]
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
