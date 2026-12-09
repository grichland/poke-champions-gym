"""sheets.py: sheets to teams, stat points, the team list and its reasons."""

import json
from types import SimpleNamespace

import pytest

import made_up as mu
import sheets as sh
from common import to_id

RULESET = mu.doubles_ruleset()
TEAMS = mu.pool_teams()


@pytest.fixture(scope="module")
def plain():
    return sh.Sheets([], RULESET)


def test_sheet_becomes_a_team_in_sheet_order(plain):
    team, sources = plain.team(mu.packed(TEAMS[0]), {})
    assert [s["species"] for s in team] == [s["species"] for s in TEAMS[0]]
    assert [s["moves"] for s in team] == [s["moves"] for s in TEAMS[0]]
    assert all(s["level"] == 50 and sum(s["evs"].values()) == 66 for s in team)
    assert all(x.startswith("rule:") for x in sources)
    assert plain.refusals(team) == []


def test_same_sheet_same_points(plain):
    a, _ = plain.team(mu.packed(TEAMS[1]), {})
    b, _ = sh.Sheets([], RULESET).team(mu.packed(TEAMS[1]), {})
    assert sh.team_text(a) == sh.team_text(b)


def test_gender_from_poke_line_when_sheet_has_none(plain):
    t = [dict(s, gender="") for s in TEAMS[2]]
    poke = {to_id(s["species"]): "F" for s in t}
    team, _ = plain.team(mu.packed(t), poke)
    fixed = {to_id(s["species"]): plain.names.gender.get(to_id(s["species"]), "") for s in t}
    for s in team:
        assert s["gender"] == (fixed[to_id(s["species"])] or "F")


def test_usage_spread_used_when_clear(tmp_path):
    s0 = TEAMS[0][0]
    nature = s0["nature"]
    chaos = {"data": {s0["species"]: {"Spreads": {nature + ":32/0/0/0/2/32": 500.0,
                                                 nature + ":32/0/2/0/0/32": 10.0}}}}
    p = tmp_path / "usage.json"
    p.write_text(json.dumps(chaos), encoding="utf-8")
    team, sources = sh.Sheets([p], RULESET).team(mu.packed(TEAMS[0]), {})
    assert sources[0] == "usage"
    assert team[0]["evs"] == {"hp": 32, "atk": 0, "def": 0, "spa": 0, "spd": 2, "spe": 32}


def test_same_nature_spreads_of_weight_zero_fall_to_the_rule(tmp_path, plain):
    s0 = TEAMS[0][0]
    nature = s0["nature"]
    spreads = {nature + ":32/0/0/0/2/32": 0.0, nature + ":32/0/2/0/0/32": 0.0}
    opts = SimpleNamespace(**sh.USAGE_OPTIONS)
    ev, info = sh.ss.usage_spread({to_id(s0["species"]): spreads}, to_id(s0["species"]), to_id(nature),
                                  sh.ss.stat_uses(plain.names, s0), opts)
    assert ev is None and info.startswith("no clear share")
    # also with every threshold at zero: a weight of zero is never a clear share
    zero = SimpleNamespace(min_weight=0.0, min_share=0.0, lead=0.0)
    assert sh.ss.usage_spread({"x": spreads}, "x", to_id(nature), {}, zero)[0] is None
    p = tmp_path / "usage.json"
    p.write_text(json.dumps({"data": {s0["species"]: {"Spreads": spreads}}}), encoding="utf-8")
    team, sources = sh.Sheets([p], RULESET).team(mu.packed(TEAMS[0]), {})
    assert sources[0].startswith("rule:")
    assert team[0]["evs"] == plain.team(mu.packed(TEAMS[0]), {})[0][0]["evs"]


def test_name_that_does_not_resolve(plain):
    bad = [dict(TEAMS[0][0], item="Zzfakeitem")] + TEAMS[0][1:]
    with pytest.raises(sh.Refused) as e:
        plain.team(mu.packed(bad), {})
    assert e.value.args[0] == sh.R_NAME


def test_ruleset_refuses_two_of_one_species(plain):
    twin = [TEAMS[0][0], dict(TEAMS[0][0], item="Leftovers")] + TEAMS[0][2:]
    team, _ = plain.team(mu.packed(twin), {})
    assert plain.refusals(team)


def test_team_numbers_do_not_depend_on_order(plain):
    teams = [plain.team(mu.packed(t), {}) for t in TEAMS[:5]]
    a, b = sh.TeamList(), sh.TeamList()
    for t, s in teams:
        a.add(t, s)
    for t, s in reversed(teams):
        b.add(t, s)
    assert sh.pool_text(a.as_list()) == sh.pool_text(b.as_list())
    assert a.numbers() == b.numbers()
    assert sorted(a.numbers().values()) == list(range(5))


def test_same_sets_in_another_order_share_a_key(plain):
    t, _ = plain.team(mu.packed(TEAMS[3]), {})
    u, _ = plain.team(mu.packed(TEAMS[3][::-1]), {})
    assert sh.team_hash(t) != sh.team_hash(u)
    assert sh.same_sets_key(t) == sh.same_sets_key(u)


def test_teams_that_differ_in_gender_alone(plain):
    # two teams, one key of "the same six sets"
    t, _ = plain.team(mu.packed([dict(s, gender="") for s in TEAMS[2]]), {to_id(s["species"]): "F" for s in TEAMS[2]})
    u, _ = plain.team(mu.packed([dict(s, gender="") for s in TEAMS[2]]), {to_id(s["species"]): "M" for s in TEAMS[2]})
    assert sh.team_hash(t) != sh.team_hash(u)
    assert sh.same_sets_key(t) == sh.same_sets_key(u)


def test_moves_in_another_order_share_a_key_but_not_a_number(plain):
    t, _ = plain.team(mu.packed(TEAMS[3]), {})
    u, _ = plain.team(mu.packed([TEAMS[3][0], dict(TEAMS[3][1], moves=TEAMS[3][1]["moves"][::-1])] + TEAMS[3][2:]),
                      {})
    assert u[1]["moves"] == TEAMS[3][1]["moves"][::-1]
    assert sh.team_hash(t) != sh.team_hash(u)
    assert sh.same_sets_key(t) == sh.same_sets_key(u)
    other = next(m for x in TEAMS for s in x if s["species"] == TEAMS[3][1]["species"]
                 for m in s["moves"] if m not in TEAMS[3][1]["moves"])
    v, _ = plain.team(mu.packed([TEAMS[3][0], dict(TEAMS[3][1], moves=TEAMS[3][1]["moves"][:3] + [other])]
                                + TEAMS[3][2:]), {})
    assert sh.same_sets_key(t) != sh.same_sets_key(v)


def test_cli_counts_only(tmp_path, capsys):
    raw = tmp_path / "raw"
    mu.write_replays(raw, [mu.replay(mu.game_lines(TEAMS[0], TEAMS[1]), 1),
                           mu.replay(mu.game_lines(TEAMS[0], TEAMS[2], sheets=(True, False)), 2)])
    (raw / (mu.FORMAT + "-7777777003.json")).mkdir()  # unreadable: counted, never named
    out = tmp_path / "teams.json"
    assert sh.main(["--raw", str(raw), "--ruleset", RULESET, "--out", str(out)]) == 0
    printed = capsys.readouterr()
    for m in mu.MARKERS:
        assert m.lower() not in (printed.out + printed.err).lower()
    rec = json.loads(printed.out)
    assert rec["teams"] == 2 and rec["counts"]["an unreadable file"] == 1
    assert len(json.loads(out.read_text(encoding="utf-8"))) == 2
