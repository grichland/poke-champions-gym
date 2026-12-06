"""The lookahead built-in player through every by-name entry point: BuiltinPlayer, play_games,
builtin_actions (any thread count), act(opponent=...), a live Session; names with options; same seed, same
games. Plain-script mode: PYTHONPATH=python python python/tests/test_lookahead.py (no numpy needed).
CG_SEED=<n> changes the seeds."""

import json
import os
import random
import sys

import champions_gym as cg
from champions_gym.live import Session

TEAMS = cg.TEAMS
SEED = int(os.environ.get("CG_SEED", "0"))
DATA = os.path.join(os.path.dirname(os.path.abspath(__file__)), "data")


def _legal(mask, g):
    row = mask[g * cg.N_ACTIONS : (g + 1) * cg.N_ACTIONS]
    return [a for a in range(cg.N_ACTIONS) if row[a]]


def _raises(exc, f, *a, **k):
    try:
        f(*a, **k)
    except exc as e:
        return str(e)
    raise AssertionError("no %s from %s" % (exc.__name__, getattr(f, "__name__", f)))


def test_names():
    assert "lookahead" in cg.BUILTIN_PLAYERS and "lookahead2" not in cg.BUILTIN_PLAYERS
    # one name, its depth an option: the error for the old name says how to ask for two turns
    assert "lookahead@depth=2" in _raises(cg.CGError, cg.builtin_player, "lookahead2")
    assert not cg._cg.live_has_player("lookahead2")
    assert cg.BUILTIN_PLAYERS[:10] == ("random", "max_damage", "tower", "best_matchup_max_damage", "disciplined", "endgame",
                                       "pilot_encore", "pilot_weather", "pilot_hazard", "pilot_priority")
    for name in ("lookahead", "lookahead@depth=2", "lookahead@samples=2,replies=1", "lookahead@depth=2,seed=4,fill=1",
                 "lookahead@depth=5,width=2", "lookahead@discount=0.8,share=1,onehit=0", "lookahead@worlds=3",
                 "lookahead@megaonly=1", "lookahead@movefix=0"):
        assert cg.builtin_player(name, 1).name == name
        assert cg._cg.live_has_player(name)
    for bad in ("lookahead@depth=7", "lookahead@x=1", "lookahead@fill=0", "lookahead3", "lookahead@share=2",
                "lookahead@discount=0", "lookahead@worlds=3,sets=pool", "lookahead@megaonly=2", "lookahead@movefix=2"):
        _raises(cg.CGError, cg.builtin_player, bad)
        assert not cg._cg.live_has_player(bad)
    # the reason is in the error
    assert "share=2: need a number 0..1" in _raises(cg.CGError, cg.builtin_player, "lookahead@share=2")
    _raises(cg.CGError, cg.BatchEnv(TEAMS, 2, seed=1).builtin_actions, "lookahead@samples=99")


# one turn, one world: the mechanics tests' player (the default, depth 2 with five worlds, on a few games)
LA1 = "lookahead@depth=1,worlds=1"


def test_play_games_and_seed():
    r = cg.play_games("lookahead", "tower", 8, TEAMS, seed=SEED + 3, batch=8)
    assert len(r.games) == 8 and r.truncated == 0
    again = cg.play_games("lookahead", "tower", 8, TEAMS, seed=SEED + 3, batch=8)
    assert [(g.winner, g.turns) for g in r.games] == [(g.winner, g.turns) for g in again.games]
    r2 = cg.play_games("max_damage", "lookahead@depth=2,samples=2", 8, TEAMS, seed=SEED + 4, batch=8)
    assert len(r2.games) == 8 and r2.truncated == 0


def test_builtin_actions_any_threads():
    """builtin_actions equals BuiltinPlayer game by game and is the same for 1 and 6 threads, at
    turn and replace decisions."""
    kinds = {}
    for name, steps in ((LA1, 150), (LA1 + ",samples=2,replies=3", 150), ("lookahead", 8)):
        envs = [cg.BatchEnv(TEAMS, 40, seed=SEED + 21, threads=t) for t in (1, 6)]
        rng = random.Random(SEED)
        for step in range(steps):
            a = envs[0].builtin_actions(name, seed=SEED + step)
            b = envs[1].builtin_actions(name, seed=SEED + step)
            assert list(a) == list(b), (name, step)
            env = envs[0]
            seat, kind = env._e.pending()
            _, _, m = env._e.observe()
            for g in range(env.games):
                kinds[kind[g]] = kinds.get(kind[g], 0) + 1
                assert m[g * cg.N_ACTIONS + a[g]], (name, step, g, a[g])
                s = cg.mix_seed(cg.mix_seed(SEED + step, g), env.battle(g).decision)
                assert cg.BuiltinPlayer(name, s).action_for(env.battle(g)) == a[g]
            acts = [a[g] if rng.random() < 0.8 else rng.choice(_legal(m, g)) for g in range(env.games)]
            for e in envs:
                e.act(acts)
    assert kinds.get(cg.KIND_PREVIEW, 0) == 0 and kinds.get(cg.KIND_TURN, 0) > 500 and kinds.get(cg.KIND_REPLACE, 0) > 50, kinds


def test_act_with_opponent():
    n = 32
    agent = [g % 2 for g in range(n)]
    e1 = cg.BatchEnv(TEAMS, n, seed=SEED + 9, agent_seat=agent, threads=4)
    e2 = cg.BatchEnv(TEAMS, n, seed=SEED + 9, agent_seat=agent)
    rng = random.Random(SEED + 5)
    for _ in range(250):
        seat, _ = e1._e.pending()
        _, _, m = e1._e.observe()
        learner = [rng.choice(_legal(m, g)) if seat[g] == agent[g] else 999 for g in range(n)]
        e1.act(learner, opponent=LA1, opponent_seed=4)
        opp = e2.builtin_actions(LA1, seed=4)
        s2, _ = e2._e.pending()
        e2.act([learner[g] if s2[g] == agent[g] else opp[g] for g in range(n)])
        assert e1._e.observe() == e2._e.observe() and e1._e.results() == e2._e.results()
    assert e1.games_done > 20
    # the learner (random) rarely beats it
    assert e1.counters()[0] <= e1.decisions // 50


def test_live_session():
    """A recorded phone battle answered by lookahead: every reply an order or picks, no error."""
    s = Session(player="lookahead", seed=SEED + 1)
    assert s.player_name == "lookahead"
    replies = 0
    for line in open(os.path.join(DATA, "live-phone-battle.jsonl"), encoding="utf-8"):
        r = s.handle(json.loads(line))
        if r:
            assert "error" not in r, r
            assert r.get("picks") or r.get("order"), r
            replies += 1
    assert replies > 3
    s2 = Session(player="lookahead@depth=2,samples=2", seed=SEED + 1)
    assert s2.player_name == "lookahead@depth=2,samples=2"


def test_live_session_builds_file():
    """A builds file reaches a live Session as an option or as player_args, an absolute path included."""
    import tempfile
    d = tempfile.mkdtemp()
    path = os.path.join(d, "builds.json").replace("\\", "/")
    with open(path, "w", encoding="utf-8") as f:
        json.dump({"Garchomp": [{"count": 3, "item": "Choice Scarf", "ability": "Rough Skin", "nature": "Jolly",
                                 "moves": ["Earthquake", "Dragon Claw", "Stone Edge", "Fire Fang"]}]}, f)
    for s in (Session(player="lookahead@worlds=3,builds=" + path, seed=SEED), Session(player="lookahead@worlds=3", player_args={"builds": path}, seed=SEED)):
        assert s.player_name == "lookahead@worlds=3,builds=" + path, s.player_name
        replies = 0
        for line in open(os.path.join(DATA, "live-phone-battle.jsonl"), encoding="utf-8"):
            r = s.handle(json.loads(line))
            if r:
                assert "error" not in r, r
                replies += 1
        assert replies > 3
    _raises(TypeError, Session, player="lookahead@worlds=3", player_args={"other": 1})
    _raises(ValueError, Session, player="lookahead@worlds=3", player_args={"builds": os.path.join(d, "missing.json")})


def _search_replies(player, **kw):
    s = Session(player=player, seed=SEED + 2, **kw)
    out = []
    for line in open(os.path.join(DATA, "live-phone-battle.jsonl"), encoding="utf-8"):
        r = s.handle(json.loads(line))
        if r and "order" in r:
            json.dumps(r, allow_nan=False)  # valid JSON: no NaN or infinity
            out.append(r)
    return out


def test_live_search_notes():
    """A reply lookahead answers carries its search in notes.search (worlds, our actions, the matrix);
    other players' replies do not."""
    replies = _search_replies("lookahead")
    searched = [r for r in replies if "search" in r["notes"]]
    assert searched, replies
    for r in searched:
        n = r["notes"]["search"]
        assert n["chosen"] == r["notes"]["action"]
        assert n["depth"] == 2 and n["steps"] > 0 and n["ms"] >= 0
        assert n["world_count"] == len(n["worlds"]) >= 1
        legal = {a for a in r["notes"]["legal"]}
        assert {a["action"] for a in n["actions"]} == legal
        chosen = [a for a in n["actions"] if a["action"] == n["chosen"]]
        assert chosen and chosen[0]["order"] == r["order"]
        assert abs(sum(w["weight"] for w in n["worlds"]) - 1.0) < 1e-6
        for w in n["worlds"]:
            assert w["id"].startswith("c") and "-d" in w["id"] and "-r" in w["id"], w["id"]
            assert len(w["three"]) == 3 and len(w["matrix"]) == len(n["actions"]) == len(w["scores"])
            assert all(len(row) == len(w["theirs"]) for row in w["matrix"])
            for m in w["three"]:
                assert set(m) >= {"mon", "shown", "item", "ability", "nature", "points", "moves", "given", "passed_over", "reasons", "dropped"}
                assert set(m["reasons"]) == {"move", "item", "mega_stone", "ability", "item_clause", "choice_lock", "entry", "leftovers", "life_orb", "rocky_helmet", "sitrus_berry", "focus_sash", "speed", "damage"}
                assert isinstance(m["dropped"], list)
            for t in w["theirs"]:
                assert t is None or t["kind"] in ("move", "switch")
    assert all("search" not in r["notes"] for r in _search_replies("tower"))
    # one world: the same shape
    one = [r for r in _search_replies("lookahead@depth=1,worlds=1") if "search" in r["notes"]]
    assert one and all(r["notes"]["search"]["world_count"] == 1 for r in one)


def test_live_brings_file():
    """A brings file reaches a live Session as an option or as player_args."""
    import tempfile
    d = tempfile.mkdtemp()
    path = os.path.join(d, "brings.json").replace("\\", "/")
    with open(path, "w", encoding="utf-8") as f:
        json.dump({"garchomp": 0.9, "charizard": 0.2}, f)
    for s in (Session(player="lookahead@depth=1,brings=" + path, seed=SEED), Session(player="lookahead@depth=1", player_args={"brings": path}, seed=SEED)):
        assert s.player_name == "lookahead@depth=1,brings=" + path, s.player_name
    _raises(ValueError, Session, player="lookahead", player_args={"brings": os.path.join(d, "missing.json")})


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
