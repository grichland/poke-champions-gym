"""Rulesets in the gym: the Rust team check agrees with tools/data/check_team.py team by team, rulesets load by
name or path, and the environments check their teams and game type. Run with pytest, or as a plain script:
PYTHONPATH=python python python/tests/test_rulesets.py
CG_EXTRA_RULESETS: a folder of further ruleset files (for example regmb-singles.json generated into a scratch
folder by tools/data/gen_ruleset.js) to compare on the same pools, the Reg M-D pools included."""

import copy
import importlib.util
import json
import os
import sys
import tempfile
import warnings
from collections import Counter
from pathlib import Path

import champions_gym as cg

ROOT = Path(__file__).resolve().parents[2]
SINGLES = [ROOT / "python/champions_gym/data/teams.json", ROOT / "tools/rig/data/teams.json"]
DOUBLES = [ROOT / "tools/rig/data/doubles/teams.json", ROOT / "python/champions_gym/data/teams_doubles.json"]
# the rig's generated coverage teams for M-D's new content (tools/rig/gen/doubles_teams.py --focus md)
SINGLES_MD = ROOT / "tools/rig/data/coverage_teams.json"
DOUBLES_MD = ROOT / "tools/rig/data/doubles/coverage_teams.json"
# what Reg M-D added: team species (Showdown ids), items, Mega stones
MD_SPECIES = ["cobalion", "cryogonal", "dondozo", "flamigo", "flygon", "grafaiai", "greninjabond", "grumpig", "heatran",
              "kecleon", "latias", "latios", "porygonz", "regice", "regidrago", "regieleki", "regigigas", "regirock",
              "registeel", "seviper", "tatsugiri", "tatsugiridroopy", "tatsugiristretchy", "terrakion", "virizion",
              "zangoose"]
MD_ITEMS = ["Adrenaline Orb", "Assault Vest", "Choice Band", "Choice Specs", "Flame Orb", "Mirror Herb", "Toxic Orb",
            "Weakness Policy", "Heatranite", "Latiasite", "Latiosite", "Tatsugirinite"]


def _checker():
    spec = importlib.util.spec_from_file_location("check_team", ROOT / "tools/data/check_team.py")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


CT = _checker()


def _py_ruleset(name):
    return CT.Ruleset(name, ROOT / "data/ids.json")


def _load(p):
    with open(p, encoding="utf-8") as f:
        return json.load(f)


def _write(obj):
    fd, path = tempfile.mkstemp(suffix=".json")
    with os.fdopen(fd, "w", encoding="utf-8") as f:
        json.dump(obj, f)
    return path


def _raises(exc, f, *a, **k):
    try:
        f(*a, **k)
    except exc as e:
        return str(e)
    raise AssertionError("%s not raised" % exc.__name__)


def _compare(teams, ruleset):
    """Team by team: the same problem kinds (with counts) from both checkers. Returns (teams failing, warned)."""
    py = _py_ruleset(ruleset)
    text = json.dumps(teams)
    rust = cg.team_problems(text, ruleset)
    assert len(rust) == len(teams)
    fail = warned = 0
    for i, (t, r) in enumerate(zip(teams, rust)):
        p = py.check_team(t)
        assert Counter(k for k, _ in p) == Counter(k for k, _ in r), (ruleset, i, p, r)
        bad = any(not k.startswith("warning") for k, _ in p)
        fail += bad
        warned += any(k.startswith("warning") for k, _ in p)
    return fail, warned


def _broken(pool, ruleset):
    """Teams of the pool with one fault each (every kind the checkers know)."""
    py = _py_ruleset(ruleset)
    base = pool[:40]
    out = []

    def add(i, f):
        t = copy.deepcopy(base[i % len(base)])
        r = f(t)  # a new team, or None / a tuple when f changed t in place
        out.append(r if isinstance(r, (list, dict)) else t)

    ids = _load(ROOT / "data/ids.json")
    legal_moves = set(py.r["legal"]["moves"])
    move_names = {v: k for k, v in ids["moves"].items()}
    # a legal move the first set's species cannot learn
    def unlearnable(t):
        sid = ids["species"][CT.to_id(t[0]["species"])]
        learn = py.learn[sid]
        m = next(move_names[x] for x in sorted(legal_moves) if x not in learn)
        t[0]["moves"][-1] = m

    add(0, lambda t: t[1].update(species="Meloetta-Pirouette"))
    add(1, lambda t: t[1].update(species="Garchomp-Mega"))
    add(2, lambda t: t[2].update(species="Notamon"))
    add(3, lambda t: t[3].update(item="Not An Item"))
    add(4, lambda t: t[3].update(ability="Levitate" if CT.to_id(t[3]["ability"]) != "levitate" else "Intimidate"))
    add(5, lambda t: t[3].update(ability=""))
    add(6, lambda t: t[0].update(moves=t[0]["moves"][:1] + ["Not A Move"]))
    add(7, unlearnable)
    add(8, lambda t: t[0].update(moves=[t[0]["moves"][0]] * 2))
    add(9, lambda t: t[0].update(moves=(t[0]["moves"] * 5)[:5]))
    add(10, lambda t: t[0].update(moves=[]))
    add(11, lambda t: t[0].update(evs={"hp": 33}))
    add(12, lambda t: t[0].update(evs={"hp": 32, "atk": 32, "spe": 3}))
    add(13, lambda t: t[0].update(evs={"hp": -1, "luck": 2}))
    add(14, lambda t: t[0].update(ivs={"atk": 0}))
    add(15, lambda t: t[0].update(level=0))
    add(16, lambda t: t[0].update(nature="Grumpy"))
    add(17, lambda t: t.__setitem__(1, copy.deepcopy(t[0])))
    add(18, lambda t: t[1].update(item=t[0]["item"]))
    add(19, lambda t: (t[0].update(name="Same"), t[1].update(name="Same")))
    add(20, lambda t: t[:5])
    add(21, lambda t: t + [copy.deepcopy(t[0])])
    add(22, lambda t: t[:5] + ["Pikachu"])
    add(23, lambda t: {"sets": t})
    # several faults at once, and harmless changes
    add(24, lambda t: (t[0].update(evs={"atk": 40}), t[1].update(item="Not An Item"), t[2].update(species="Ogerpon-Teal-Tera")))
    add(25, lambda t: (t[0].update(level=50, ivs={}, name="A"), t[1].update(item="")))
    return out


def test_pools_agree():
    # warned: 25 teams with a Mega's ability Showdown rewrites, and the teams with a set coherence warning
    # (env/src/coherence.rs; bench/results/2026-12-06-pool-coherence.md for the shipped pool: 95 of its 874 plain
    # teams, 1 of its 352 dated pcsa-ladder teams, 7 of its 26 op.gg teams (0.9.0.dev15; the 153 ladder teams of
    # 0.9.0.dev13 added none); 132 warned teams before 0.9.0.dev13 repaired 42 sets in 40 teams, 37 of them now
    # unwarned: bench/results/2026-12-06-pool-repairs.md). The ladder teams of 0.9.0.dev20 add one and those of
    # 0.9.0.dev21 three more, Scolipede builds with Adamant and no physical move: 107 warned (104 on 0.9.0.dev20's
    # pool, 103 on 0.9.0.dev17's)
    for path, n, warned in zip(SINGLES, (1885, 430), (107, 131)):
        teams = _load(path)
        assert len(teams) == n
        assert _compare(teams, "regmd-singles") == (0, warned), path
        assert cg.check_teams(str(path), ruleset="regmd-singles") == (n, [])
    # the shipped pool is the rig's 430 teams, in order, with natures and stat points repaired
    # (tools/pools/repair_spreads.py), item names spelled out and members of fewer than four moves (not Ditto)
    # completed (moves added, an item where none was held), then 442 more teams, 990 dated ladder teams (pcsa's
    # O format; 655 in 0.9.0.dev20's pool of 1,550 teams, 490 in 0.9.0.dev17's pool of 1,385 teams)
    # and 26 dated op.gg teams; 0.9.0.dev17 dropped three of the 430 (the rig's 38, 148 and 164, so
    # 427 of them) and two of the 444 more of 0.9.0.dev15 (five incoherent plain teams)
    def kept(rig, shipped):
        return (rig["species"], rig["ability"], rig["gender"]) == (shipped["species"], shipped["ability"], shipped["gender"])             and CT.to_id(rig["item"]) in ("", CT.to_id(shipped["item"])) and set(rig["moves"]) <= set(shipped["moves"])             and (len(rig["moves"]) == 4) <= (rig["moves"] == shipped["moves"])
    shipped = _load(SINGLES[0])[:427]
    rig = [t for i, t in enumerate(_load(SINGLES[1])) if i not in (38, 148, 164)]
    assert len(rig) == 427 and all(kept(r, s) for a, b in zip(rig, shipped) for r, s in zip(a, b))
    for path, n in zip(DOUBLES, (300, 2500)):
        teams = _load(path)
        assert len(teams) == n
        fail, _ = _compare(teams, "regmd-doubles")
        assert fail == 0, path
        assert cg.check_teams(str(path), ruleset="regmd-doubles") == (n, [])


def test_md_pools():
    """The rig's generated coverage teams pass both checkers, with no warning but set coherence ones (their natures,
    points and items are drawn at random), and hold every Pokémon, item and Mega stone M-D added in several teams;
    the doubles file has Commander teams (Dondozo with a Commander Tatsugiri)."""
    for path, rs, n in ((SINGLES_MD, "regmd-singles", 430), (DOUBLES_MD, "regmd-doubles", 300)):
        teams = _load(path)
        assert len(teams) == n
        assert _compare(teams, rs)[0] == 0, path
        kinds = {k for t in cg.team_problems(str(path), rs) for k, _ in t}
        assert kinds <= set(CT.COHERENCE_KINDS), (path, kinds)
        assert cg.check_teams(str(path), ruleset=rs) == (n, [])
        species = [{CT.to_id(s["species"]) for s in t} for t in teams]
        for x in MD_SPECIES:
            assert sum(x in ids for ids in species) >= 10, (path, x)
        for x in MD_ITEMS:
            assert sum(any(s["item"] == x for s in t) for t in teams) >= 10, (path, x)
    teams = _load(DOUBLES_MD)
    commander = [t for t in teams if any(CT.to_id(s["species"]) == "dondozo" for s in t)
                 and any(CT.to_id(s["species"]).startswith("tatsugiri") and s["ability"] == "Commander" for s in t)]
    assert len(commander) >= 45, len(commander)
    forms = Counter(CT.to_id(s["species"]) for t in commander for s in t
                    if CT.to_id(s["species"]).startswith("tatsugiri"))
    assert set(forms) == {"tatsugiri", "tatsugiridroopy", "tatsugiristretchy"}, forms
    assert cg.DoublesEnv(str(DOUBLES_MD), 2).team_count == 300


def test_broken_teams_agree():
    for pool, rs in ((SINGLES[0], "regmd-singles"), (DOUBLES[0], "regmd-doubles")):
        broken = _broken(_load(pool), rs)
        fail, _ = _compare(broken, rs)
        # all but the harmless last one fail
        assert fail == len(broken) - 1, (rs, fail, len(broken))
        n, errs = cg.check_teams(json.dumps(broken), ruleset=rs)
        assert n == 1 and [i for i, _ in errs] == list(range(len(broken) - 1)), (n, errs)
        # read-only: only the faults of the set format
        n0, _ = cg.check_teams(json.dumps(broken), ruleset=None)
        assert n0 > n


def test_extra_rulesets_agree():
    """Ruleset files from CG_EXTRA_RULESETS (none by default): both checkers agree on every pool."""
    d = os.environ.get("CG_EXTRA_RULESETS")
    if not d:
        return
    for f in sorted(Path(d).glob("*.json")):
        r = _load(f)
        pools = SINGLES + [SINGLES_MD] if r["game_type"] == "singles" else DOUBLES + [DOUBLES_MD]
        for path in pools:
            teams = _load(path)
            fail, _ = _compare(teams, str(f))
            n, errs = cg.check_teams(str(path), ruleset=str(f))
            assert n == len(teams) - fail, (f, path, n, fail)
            print("  %s on %s: %d of %d fail" % (f.name, path.relative_to(ROOT), fail, len(teams)))


def test_ruleset_names_and_paths():
    assert cg.RULESETS == ["regmd-singles", "regmd-doubles"]
    path = str(ROOT / "data/rulesets/regmd-singles.json")
    assert cg.check_teams(str(SINGLES[0]), ruleset=path) == (1885, [])
    assert "regmd-singles" in _raises(ValueError, cg.check_teams, str(SINGLES[0]), ruleset="regzz-singles")
    # a field the engine cannot apply is refused, naming it
    r = _load(path)
    r["overrides"] = [{"table": "moves", "id": 506, "key": "wish", "field": "basePower", "base": 0, "value": 40}]
    bad = _write(r)
    try:
        msg = _raises(ValueError, cg.check_teams, str(SINGLES[0]), ruleset=bad)
        assert "moves.basePower of wish" in msg, msg
    finally:
        os.remove(bad)


def test_environments_take_a_ruleset():
    # singles: no ruleset check unless asked for
    env = cg.BatchEnv(None, 2)
    assert env.ruleset is None and env.team_count == 1885 and env.team_warnings == []
    env = cg.BatchEnv(None, 2, ruleset="regmd-singles")
    # one warning per warned team: 25 with a Mega's ability Showdown rewrites, the others set coherence warnings
    assert env.ruleset == "regmd-singles" and env.team_count == 1885 and len(env.team_warnings) == 107
    msg = _raises(ValueError, cg.BatchEnv, None, 2, ruleset="regmd-doubles")
    assert "doubles" in msg and "singles" in msg, msg
    d = cg.DoublesEnv(None, 2)
    assert d.ruleset == "regmd-doubles" and d.team_count == 2500
    msg = _raises(ValueError, cg.DoublesEnv, None, 2, ruleset="regmd-singles")
    assert "singles" in msg and "doubles" in msg, msg
    # teams failing the ruleset take the team errors path
    teams = _load(SINGLES[0])[:3]
    teams[1][0]["evs"] = {"hp": 32, "atk": 32, "spe": 32}
    path = _write(teams)
    try:
        with warnings.catch_warnings(record=True) as w:
            warnings.simplefilter("always")
            env = cg.BatchEnv(path, 2, ruleset="regmd-singles")
        assert len(w) == 1 and env.team_count == 2
        assert env.team_errors[0][0] == 1 and "stat points total" in env.team_errors[0][1], env.team_errors
        assert "stat points total" in _raises(ValueError, cg.BatchEnv, path, 2, strict_teams=True, ruleset="regmd-singles")
        assert cg.BatchEnv(path, 2).team_count == 3
        assert cg.check_teams(path) == (3, [])
        assert cg.check_teams(path, ruleset="regmd-singles")[0] == 2
    finally:
        os.remove(path)


def test_doubles_pp_override():
    """A doubles ruleset with Reg M-B's PP changes plays; the singles environment refuses it."""
    r = _load(ROOT / "data/rulesets/regmd-doubles.json")
    r["name"] = "pp-test"
    r["overrides"] = [
        {"table": "moves", "id": 506, "key": "wish", "field": "pp", "base": 5, "value": 10},
        {"table": "moves", "id": 506, "key": "wish", "field": "max_pp", "base": 8, "value": 12},
    ]
    path = _write(r)
    try:
        d = cg.DoublesEnv(None, 4, ruleset=path)
        assert d.ruleset == "pp-test"
        r["game_type"], r["active_per_side"], r["team"]["bring"] = "singles", 1, 3
        with open(path, "w", encoding="utf-8") as f:
            json.dump(r, f)
        msg = _raises(ValueError, cg.BatchEnv, None, 2, ruleset=path)
        assert "max_pp of wish" in msg or "pp of wish" in msg, msg
    finally:
        os.remove(path)



def test_defaults_and_dropped_doubles_teams():
    """The default ruleset names come from the engine; DoublesEnv warns when it drops teams."""
    assert cg.DEFAULT_DOUBLES_RULESET == "regmd-doubles" and cg.DEFAULT_SINGLES_RULESET == "regmd-singles"
    assert {cg.DEFAULT_DOUBLES_RULESET, cg.DEFAULT_SINGLES_RULESET} <= set(cg.RULESETS)
    with warnings.catch_warnings(record=True) as w:
        warnings.simplefilter("always")
        d = cg.DoublesEnv(None, 2)
    assert d.ruleset == cg.DEFAULT_DOUBLES_RULESET and not w, [str(x.message) for x in w]
    teams = _load(DOUBLES[0])[:3]
    teams[1][0]["evs"] = {"hp": 32, "atk": 32, "spe": 32}
    path = _write(teams)
    try:
        with warnings.catch_warnings(record=True) as w:
            warnings.simplefilter("always")
            d = cg.DoublesEnv(path, 2)
        assert len(w) == 1 and "1 of 3 teams not accepted" in str(w[0].message), [str(x.message) for x in w]
        assert d.team_count == 2 and d.team_errors[0][0] == 1
    finally:
        os.remove(path)


def test_ruleset_made_against_other_tables_is_refused():
    r = _load(ROOT / "data/rulesets/regmd-doubles.json")
    assert r["changed_handlers"] == [] and len(r["tables_hash"]) == 16
    r["tables_hash"] = "0" * 16
    path = _write(r)
    try:
        msg = _raises(ValueError, cg.DoublesEnv, None, 2, ruleset=path)
        assert "tables_hash" in msg, msg
    finally:
        os.remove(path)


def test_singles_counts_unimplemented_effects():
    env = cg.BatchEnv(None, 64, seed=3)
    import random

    rng = random.Random(3)
    while env.games_done < 100:
        m = env.masks()
        env.act([rng.choice([a for a in range(cg.N_ACTIONS) if m[g, a]]) for g in range(env.games)])
    u = env.unimplemented()
    assert u == {"games": 0, "steps": 0, "effects": {}}, u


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


def test_set_coherence_warnings():
    """team_problems reports the set coherence warnings (env/src/coherence.rs) as warnings: the team is accepted,
    by check_teams, BatchEnv (team_warnings) and both checkers alike."""
    pool = _load(SINGLES[0])
    # pcsa's Bellibolt (team 18): Modest with no Sp. Atk points on a bulky spread, Leftovers, Sucker Punch and Volt
    # Switch; an Umbreon with Attack points and Foul Play (team 539; 542 until 0.9.0.dev17 dropped
    # three teams before it), given a Choice Scarf with its status moves.
    # Both as shipped before 0.9.0.dev13 repaired their natures and stat points
    # (bench/results/2026-12-06-pool-repairs.md)
    belli = dict(next(s for s in pool[18] if s["species"] == "Bellibolt"), nature="Modest",
                 evs={"hp": 32, "atk": 0, "def": 2, "spa": 0, "spd": 32, "spe": 0})
    umb = dict(next(s for s in pool[539] if s["species"] == "Umbreon"), item="Choice Scarf", nature="Naive",
               evs={"hp": 2, "atk": 32, "def": 0, "spa": 0, "spd": 0, "spe": 32})
    held = {CT.to_id(x["item"]) for x in (belli, umb)}
    probs = cg.team_problems(json.dumps(pool), "regmd-singles")
    base = next(t for t, p in zip(pool, probs) if not p and not held & {CT.to_id(s["item"]) for s in t[2:]}
                and not {"bellibolt", "umbreon"} & {CT.to_id(s["species"]) for s in t[2:]})
    clean = cg.team_problems(json.dumps([base]), "regmd-singles")
    assert clean == [[]], clean
    team = [belli, umb] + copy.deepcopy(base[2:])
    got = cg.team_problems(json.dumps([team]), "regmd-singles")[0]
    kinds = sorted(k for k, _ in got)
    assert kinds == sorted([CT.K_RAISES_NO_POINTS, CT.K_CHOICE_STATUS, CT.K_POINTS_UNUSED]), got
    assert all(k.startswith("warning") for k in kinds)
    assert dict(got)[CT.K_RAISES_NO_POINTS].startswith("bellibolt Modest")
    assert dict(got)[CT.K_POINTS_UNUSED].startswith("umbreon atk=32")
    assert Counter(k for k, _ in _py_ruleset("regmd-singles").check_team(team)) == Counter(kinds)
    # warnings do not reject: the team is accepted, and an environment keeps it with one warning
    path = _write([team, base])
    try:
        assert cg.check_teams(path, ruleset="regmd-singles") == (2, [])
        env = cg.BatchEnv(path, 2, ruleset="regmd-singles", strict_teams=True)
        assert env.team_count == 2 and [i for i, _ in env.team_warnings] == [0], env.team_warnings
    finally:
        os.remove(path)
