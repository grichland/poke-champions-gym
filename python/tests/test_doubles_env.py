"""Tests of the doubles environment (`champions_gym.DoublesEnv`). Run with pytest, or as a plain script:
PYTHONPATH=python python python/tests/test_doubles_env.py
They need no numpy (they read the raw bytes the extension returns)."""

import hashlib
import json
import os
import random
import struct
import sys
import tempfile

import champions_gym as cg

A = cg.DOUBLES_N_ACTIONS
T = cg.DOUBLES_N_TURN_ACTIONS


def random_actions(env, rng):
    """One uniformly random legal action per game, from the raw mask bytes."""
    m = env._e.masks()
    _, kind, _ = env._e.pending()
    out = []
    for g in range(env.games):
        row = m[g * A : (g + 1) * A]
        legal = [a for a in range(A) if row[a]]
        assert legal, "game %d has no legal action" % g
        if kind[g] != 0:
            assert all(a < T for a in legal), (g, legal)
        else:
            assert len(legal) == A
        out.append(rng.choice(legal))
    return out


def test_preview_round_trip():
    seen = set()
    for a in range(cg.DOUBLES_N_PREVIEW_ACTIONS):
        p = cg.doubles_preview_picks(a)
        assert len(set(p)) == 4 and all(0 <= x < 6 for x in p)
        assert p[0] < p[1] and p[2] < p[3]
        assert cg.doubles_preview_action(p) == a
        assert cg.doubles_preview_action((p[1], p[0], p[3], p[2])) == a
        seen.add((frozenset(p[:2]), frozenset(p[2:])))
    assert len(seen) == 90
    assert cg.doubles_preview_picks(0) == (0, 1, 2, 3)
    try:
        cg.doubles_preview_action((0, 0, 1, 2))
        raise AssertionError("repeated picks accepted")
    except cg.CGError:
        pass


def test_action_layout():
    assert cg.doubles_move_action(0, -2) == 0
    assert cg.doubles_move_action(1, 1) == 8
    assert cg.doubles_move_action(3, 2, mega=True) == 39
    assert cg.doubles_describe_action(1, 8) == "move 1 +1"
    assert cg.doubles_describe_action(1, 21) == "move 0 -1 mega"
    assert cg.doubles_describe_action(2, 43) == "switch 3"
    assert cg.doubles_describe_action(1, 44) == "pass"
    assert cg.doubles_describe_action(0, 89) == "lead 4,5 back 2,3"


def test_random_100k_decisions():
    env = cg.DoublesEnv(None, games=256, seed=11, threads=4, max_steps=400)
    rng = random.Random(1)
    done = 0
    while env.decisions < 100_000:
        env.act(random_actions(env, rng))
        d = env._e.results()[0]
        done += sum(d)
    c = env.counters()
    print("random: %d decisions, %d games, %d steps, refusals %d, auto %d, truncated %d, problems %s"
          % (env.decisions, c["games"], c["steps"], c["refusals"], c["auto"], c["truncated"], dict(c["problems"])))
    assert done == c["games"] and done > 1000
    assert c["engine_errors"] == 0, c["problems"]


def test_illegal_action_raises():
    env = cg.DoublesEnv(None, games=4, seed=3)
    env.act([0, 1, 2, 3])
    env.act([0, 1, 2, 3])
    m = env._e.masks()
    bad = [next(a for a in range(A) if not m[g * A + a]) for g in range(4)]
    before = env.decisions
    try:
        env.act(bad)
        raise AssertionError("illegal action accepted")
    except cg.CGError as e:
        assert "game 0" in str(e), e
    assert env.decisions == before


def _trace(threads, seed=21, games=64, steps=600):
    env = cg.DoublesEnv(None, games=games, seed=seed, threads=threads, max_steps=300)
    rng = random.Random(seed)
    h = hashlib.sha256()
    for _ in range(steps):
        acts = random_actions(env, rng)
        h.update(struct.pack("<%di" % games, *acts))
        env.act(acts)
        for b in env._e.results():
            h.update(b)
        h.update(env._e.team_ids())
    return h.hexdigest(), env.counters()["games"]


def test_same_seed_same_games_any_threads():
    a, n = _trace(1)
    b, _ = _trace(1)
    c, _ = _trace(4)
    d, _ = _trace(16)
    assert n > 100
    assert a == b == c == d
    assert _trace(1, seed=22)[0] != a


def test_builtin_same_for_threads():
    outs = []
    for threads in (1, 8):
        env = cg.DoublesEnv(None, games=96, seed=4, threads=threads)
        acts = []
        for _ in range(200):
            a = list(env.builtin_actions("max_damage", seed=9))
            acts.append(a)
            env.act(a)
        outs.append(acts)
    assert outs[0] == outs[1]


def test_max_damage_beats_random():
    games, slots = 2000, 250
    env = cg.DoublesEnv(None, games=slots, seed=31, threads=8, max_steps=300)
    episode = [0] * slots
    wins = finished = truncated = 0
    while finished < games:
        seat, _, _ = env._e.pending()
        md = env.builtin_actions("max_damage", seed=1)
        rnd = env.builtin_actions("random", seed=2)
        acts = [md[g] if seat[g] == (g + episode[g]) % 2 else rnd[g] for g in range(slots)]
        env.act(acts)
        done, winner, _, trunc, _, _ = env._e.results()
        for g in range(slots):
            if not done[g]:
                continue
            if finished < games:
                finished += 1
                truncated += trunc[g]
                w = struct.unpack("b", winner[g : g + 1])[0]
                wins += w == (g + episode[g]) % 2
            episode[g] += 1
    rate = wins / games
    print("max_damage vs random: %d games, max_damage won %.1f%%, truncated %d" % (games, 100 * rate, truncated))
    assert rate > 0.8, rate


def test_hidden_information_twins():
    r = cg.doubles_twin_check(games=600, seed=7)
    bad = {k: v for k, v in r["mismatches"].items() if not k.startswith("explained:")}
    print("twins: %d games, %d changed, %d decisions and %d steps compared, %d shown, mismatches %s"
          % (r["games"], r["changed"], r["decisions"], r["steps"], r["shown"], dict(r["mismatches"])))
    assert r["changed"] > 500 and r["decisions"] > 5000, r
    assert not bad, bad


def test_view_shows_what_is_known():
    env = cg.DoublesEnv(None, games=8, seed=5)
    v = env.view(0, 0)
    assert v["seat"] == 0 and len(v["own"]["mons"]) == 6 and len(v["opp"]["mons"]) == 6
    assert all(m["item"] is None and m["ability"] is None and m["moves"] == [] for m in v["opp"]["mons"])
    assert all(m["moves"] and m["ability"] for m in v["own"]["mons"])
    rng = random.Random(3)
    for _ in range(40):
        env.act(random_actions(env, rng))
    for g in range(8):
        for seat in (0, 1):
            v = env.view(g, seat)
            for m in v["opp"]["mons"]:
                assert len(m["moves"]) <= 4
                assert "hp" not in m
                if not m["brought"]:
                    assert m["position"] == -1 and m["moves"] == []
            on = [m for m in v["own"]["mons"] if m["position"] >= 0]
            assert len(on) <= 2


def _commander_teams():
    """Four teams with Dondozo and each Tatsugiri form, as a teams.json text."""
    def mon(sp, item, ab, moves):
        return {"species": sp, "item": item, "ability": ab, "moves": moves, "nature": "Adamant",
                "evs": {"hp": 32, "atk": 32, "def": 0, "spa": 0, "spd": 0, "spe": 2}, "level": 50, "gender": "M"}

    def tatsu(form, item):
        return mon(form, item, "Commander", ["Draco Meteor", "Muddy Water", "Icy Wind", "Protect"])

    def dozo(item):
        return mon("Dondozo", item, "Unaware", ["Order Up", "Wave Crash", "Earthquake", "Protect"])

    o = [mon("Incineroar", "Sitrus Berry", "Intimidate", ["Fake Out", "Flare Blitz", "Parting Shot", "Knock Off"]),
         mon("Garchomp", "Focus Sash", "Rough Skin", ["Earthquake", "Dragon Claw", "Rock Slide", "Protect"]),
         mon("Whimsicott", "Focus Sash", "Prankster", ["Tailwind", "Moonblast", "Encore", "Protect"]),
         mon("Kingambit", "Leftovers", "Defiant", ["Kowtow Cleave", "Iron Head", "Sucker Punch", "Swords Dance"])]
    return json.dumps([
        [tatsu("Tatsugiri", "Choice Scarf"), dozo("Leftovers"), o[0], o[1], o[2], o[3]],
        [dozo("Sitrus Berry"), tatsu("Tatsugiri-Droopy", "Focus Sash"), o[1], dozo("Leftovers"), o[2], o[0]],
        [tatsu("Tatsugiri-Stretchy", "Leftovers"), o[2], dozo("Leftovers"), tatsu("Tatsugiri", "Focus Sash"), o[0], o[3]],
        [o[3], dozo("Leftovers"), tatsu("Tatsugiri-Droopy", "Sitrus Berry"), o[1], o[0], o[2]],
    ])


def test_commander_games_have_no_problems():
    """Dondozo and Tatsugiri teams: the commanding position is passed by the environment, Commander shows in
    the views, and games of random and tower players end without engine problems."""
    with tempfile.TemporaryDirectory() as d:
        path = os.path.join(d, "teams.json")
        with open(path, "w", encoding="utf-8") as f:
            f.write(_commander_teams())
        env = cg.DoublesEnv(path, games=32, seed=4, threads=2, max_steps=300, ruleset=None, strict_teams=True)
    rng = random.Random(5)
    seen = 0
    for i in range(3000):
        acts = random_actions(env, rng) if i % 2 else list(env.builtin_actions("tower"))
        env.act(acts)
        seat, kind, pos = env._e.pending()
        for g in range(env.games):
            if kind[g] != 1:
                continue
            v = env.view(g, seat[g])
            me = v["own"]["at"][pos[g]]
            if me is not None:
                assert "commanding" not in v["own"]["mons"][me]["volatiles"], "a commanding position was asked"
            seen += sum("commanding" in m["volatiles"] for m in v["opp"]["mons"])
    c = env.counters()
    print("commander: %d games, truncated %d, problems %s, commanding foes seen %d" % (c["games"], c["truncated"], dict(c["problems"]), seen))
    assert c["games"] > 100 and seen > 100
    assert not c["problems"] and c["truncated"] == 0, c["problems"]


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
