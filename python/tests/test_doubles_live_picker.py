"""The doubles live session's built-in preview pickers from Python: each name is accepted, answers four distinct
indices with leads and bench in roster order, the same seed and tag give the same four, and given picks are
answered as given. Teams are made up."""

import pytest

import champions_gym as cg
from champions_gym import doubles_live as dl

RULESET = cg.DEFAULT_DOUBLES_RULESET


def _set(species, item, ability, moves, nature, points, stats, gender=None):
    keys = ("hp", "atk", "def", "spa", "spd", "spe")
    s = {"species": species, "item": item, "ability": ability, "moves": moves, "nature": nature, "points": dict(zip(keys, points)), "stats": dict(zip(keys, stats))}
    if gender:
        s["gender"] = gender
    return s


TEAM = [
    _set("incineroar", "sitrusberry", "intimidate", ["fakeout", "flareblitz", "throatchop", "partingshot"], "impish", [32, 0, 32, 0, 2, 0], [202, 135, 156, 90, 112, 80], "M"),
    _set("rillaboom", "miracleseed", "grassysurge", ["grassyglide", "fakeout", "woodhammer", "highhorsepower"], "adamant", [32, 32, 0, 0, 2, 0], [207, 194, 110, 72, 92, 105], "M"),
    _set("sinistcha", "kasibberry", "hospitality", ["matchagotcha", "lifedew", "ragepowder", "shadowball"], "bold", [29, 0, 14, 0, 23, 0], [175, 72, 154, 141, 123, 90]),
    _set("whimsicott", "focussash", "prankster", ["moonblast", "tailwind", "encore", "protect"], "timid", [2, 0, 0, 32, 0, 32], [137, 78, 105, 129, 95, 184], "M"),
    _set("kingambit", "lifeorb", "defiant", ["kowtowcleave", "suckerpunch", "swordsdance", "protect"], "adamant", [32, 32, 0, 0, 2, 0], [207, 205, 140, 72, 107, 70], "F"),
    _set("gengar", "gengarite", "cursedbody", ["protect", "perishsong", "shadowball", "sludgebomb"], "modest", [2, 0, 0, 32, 0, 32], [137, 76, 80, 200, 95, 162], "F"),
]
PREVIEW = ["garchomp", "ninetalesalola", "excadrill", "corviknight", "arcaninehisui", "glimmora"]


def msg(tag, typ, **kw):
    m = {"v": "0.1", "battle": tag, "type": typ}
    m.update(kw)
    return m


def picks(name, seed, tag, seat=0, given=None):
    s = cg.DoublesSession(ruleset=RULESET, picker=name, seed=seed)
    start = msg(tag, "battle_start", seat=seat, own_team=TEAM, opp_preview=PREVIEW)
    if given is not None:
        start["picks"] = list(given)
    assert s.handle(start) is None
    r = s.handle(msg(tag, "preview_request"))
    assert dl.check_reply(r) == "picks"
    return r


@pytest.mark.parametrize("name", ["random", "tower", "max_damage"])
def test_each_built_in_picker_answers_in_roster_order(name):
    for seed, tag, seat in [(1, "q-1", 0), (5, "q-2", 1), (9, "q-3", 0)]:
        r = picks(name, seed, tag, seat)
        p = r["picks"]
        assert len(set(p)) == 4 and all(0 <= x < 6 for x in p)
        assert p[0] < p[1] and p[2] < p[3]
        assert r["notes"]["given"] is False
        assert picks(name, seed, tag, seat)["picks"] == p


@pytest.mark.parametrize("name", ["random", "tower", "max_damage"])
def test_given_picks_are_answered_as_given(name):
    r = picks(name, 3, "q-4", given=[4, 1, 5, 0])
    assert r["picks"] == [4, 1, 5, 0] and r["notes"]["given"] is True


def test_an_unknown_name_is_refused():
    with pytest.raises(ValueError):
        cg.DoublesSession(ruleset=RULESET, picker="nobody")
