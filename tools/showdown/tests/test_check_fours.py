"""check_fours.py on made-up counts and rosters: the fractions against tables.py and by hand, the cases of a roster
and of a side, the errors, and the committed reference that the Rust weights are tested against."""

import json
from fractions import Fraction as F
from itertools import combinations

import pytest

import made_up  # noqa: F401  (puts the tools folder on the path)
import check_fours as cf
import tables as tb
from common import ROOT
from test_tables import game, sw, write_set

DATA = ROOT / "env" / "tests" / "data"
BRINGS = DATA / "doubles_fours_brings.json"
TEAMS = DATA / "doubles_fours_teams.json"
REFERENCE = DATA / "doubles_fours_reference.jsonl"


def fixture_set(folder):
    """A made-up set over the fixture's rosters: a fully seen side, three seen, a drag, more than four seen,
    leads not clear, and a roster with two members of one species."""
    rosters = [["Abomasnow", "Absol", "Aegislash", "Aerodactyl", "Altaria", "Annihilape"],
               ["Azumarill", "Absol", "Blastoise", "Abomasnow", "Altaria", "Aegislash"],
               ["Annihilape", "Blastoise", "Azumarill", "Aerodactyl", "Absol", "Altaria"],
               ["Absol", "Azumarill", "Absol", "Altaria", "Blastoise", "Aegislash"]]
    teams = [[{"species": x} for x in t] for t in rosters]
    games = [
        game([0, 1], ["Abomasnow", "Absol"], ["Azumarill", "Blastoise"],
             p1_later=["Aegislash", "Aerodactyl"], p2_later=["Altaria"]),
        game([2, 0], ["Annihilape", "Blastoise"], ["Altaria", "Annihilape"],
             p1_later=["Azumarill", "Aerodactyl", "Absol"], p2_later=[("drag", "Aegislash", None)]),
        game([3, 1], ["Absol", "Azumarill"], ["Abomasnow", "Aegislash"]),
    ]
    games.append(dict(games[0], lines=["|start", sw("p1a", "Abomasnow"), sw("p1b", "Absol"), sw("p2a", "Azumarill"),
                                       "|turn|1", sw("p2b", "Blastoise"), "|", "|win|p1"]))
    return write_set(folder, games, teams)


def run(tmp_path):
    out = tmp_path / "out" / "fours.jsonl"
    s = fixture_set(tmp_path / "set")
    assert cf.main(["--brings", str(BRINGS), "--set", str(s), "--teams", str(TEAMS), "--out", str(out)]) == 0
    return out


def lines_of(path):
    return [json.loads(x) for x in path.read_text(encoding="utf-8").splitlines()]


def fr(s):
    n, d = s.split("/")
    return F(int(n), int(d))


def test_committed_reference_is_current(tmp_path):
    got = run(tmp_path).read_text(encoding="utf-8")
    assert got == REFERENCE.read_text(encoding="utf-8").replace("\r\n", "\n")


def test_fractions_agree_with_tables(tmp_path):
    lines = lines_of(run(tmp_path))
    head, body = lines[0], lines[1:]
    brings = json.loads(BRINGS.read_text(encoding="utf-8"))
    assert head["rosters"] == 6 and head["sides"] == 8 and head["fours"][0] == [0, 1, 2, 3]
    rosters = [x for x in body if "side" not in x]
    assert [x["source"] for x in rosters] == ["set"] * 4 + ["doubles_fours_teams.json"] * 2
    for x in rosters:
        if "error" in x:
            continue
        r = x["species"]
        assert [fr(w) for w in x["product"]] == [w for _, w in tb.product_rule(brings, r)]
        assert [fr(w) for w in x["pair"]] == [w for _, w in tb.pair_rule(brings, r)]
        for f, ws in zip(cf.FOURS, x["lead"]):
            assert [fr(w) for w in ws] == [w for _, w in tb.lead_rule(brings, [r[i] for i in f])]
        assert len(x["cases"]) == 45
        assert [len(c["candidates"]) for c in x["cases"][:3]] == [6, 3, 1]
        for c in x["cases"]:
            assert sum(fr(w) for w in c["product"]) == 1 and sum(fr(w) for w in c["pair"]) == 1
            assert "product_no_lead" not in c
    for x in body:
        for c in x.get("cases", []) if "side" in x else []:
            for v in head["variants"]:
                assert "error" in c or sum(fr(w) for w in c[v]) == 1


def test_hand_values(tmp_path):
    x = lines_of(run(tmp_path))[5]
    assert x["species"][:3] == ["Abomasnow", "Absol", "Aegislash"]
    # rates 7/10, 3/10, 1/12, 1/2, 5/6, 1/2 (Annihilape is not in the file); shares 5/9, 2/5, 1, 1/2, 12/17, 1/2
    total = sum(fr(w) for w in x["product"])
    assert total == 1
    lead = dict(zip(map(tuple, cf.LEAD_PAIRS), map(fr, x["lead"][0])))
    assert lead[(0, 1)] == F(10, 97)
    by = {(tuple(c["seen"]), tuple(c["leads"])): c for c in x["cases"]}
    c = lines_of(run(tmp_path))[7]["cases"][0]  # the first side: the two leads of the first roster
    assert (c["seen"], c["leads"]) == ([0, 1], [0, 1])
    assert [fr(w) for w in c["product_no_lead"]] == [F(k, 128) for k in (1, 5, 1, 55, 11, 55)]
    c = by[((0, 1, 2), (0, 1))]
    assert c["candidates"] == [[0, 1, 2, 3], [0, 1, 2, 4], [0, 1, 2, 5]]
    assert [fr(w) for w in c["product"]] == [F(1957, 12159), F(8245, 12159), F(1957, 12159)]
    assert [fr(w) for w in by[((0, 1, 2, 3), (0, 1))]["pair"]] == [F(1)]


def test_the_pair_clip(tmp_path):
    x = lines_of(run(tmp_path))[5]
    brings = json.loads(BRINGS.read_text(encoding="utf-8"))
    r = x["species"]
    # Abomasnow|Absol 10/21 (inside), Abomasnow|Aegislash 12 (clipped to 4), Abomasnow|Altaria 12/700 (to 1/4)
    prod = dict(tb.product_rule(brings, r))
    raw = {f: prod[f] for f in cf.FOURS}
    for f in cf.FOURS:
        for i, j in combinations(f, 2):
            raw[f] *= {(0, 1): F(10, 21), (0, 2): F(4), (0, 4): F(1, 4)}.get((i, j), 1)
    total = sum(raw.values())
    assert [fr(w) for w in x["pair"]] == [raw[f] / total for f in cf.FOURS]


def test_side_cases_and_errors(tmp_path):
    lines = lines_of(run(tmp_path))
    sides = [x for x in lines[1:] if "side" in x]
    s = sides[0]
    assert s["roster"] == 0 and s["true_four"] == [0, 1, 2, 3]
    assert [(c["seen"], len(c["candidates"])) for c in s["cases"]] == [([0, 1], 6), ([0, 1, 2], 3), ([0, 1, 2, 3], 1)]
    assert "true_four" not in sides[1] and [len(c["candidates"]) for c in sides[1]["cases"]] == [6, 3]
    assert sides[2]["cases"][-1]["error"] == "more than four" and "candidates" not in sides[2]["cases"][-1]
    assert [len(c["candidates"]) for c in sides[3]["cases"]] == [6, 3]  # a drag counts as seen
    assert sides[4]["error"] == "two members of one species" and "cases" not in sides[4]
    assert sides[7]["cases"] == [{"seen": [0, 2], "leads": [], "error": "leads"}]
    assert lines[4]["error"] == "two members of one species"


def test_out_inside_the_work_tree_is_refused(tmp_path):
    with pytest.raises(SystemExit):
        cf.main(["--brings", str(BRINGS), "--teams", str(TEAMS), "--out", str(ROOT / "fours-reference.jsonl")])
