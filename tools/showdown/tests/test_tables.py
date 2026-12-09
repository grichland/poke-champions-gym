"""tables.py on made-up sets: the build table, the bring counts, the weights and the held-out measurement."""

import gzip
import json
import math
import subprocess
from fractions import Fraction as F

import pytest

import made_up  # noqa: F401  (puts the tools folder on the path)
import tables as tb

M = ["Protect", "Tackle", "Growl", "Rest"]
S = ["Protect", "Sing", "Growl", "Rest"]


def mon(species, item="Leftovers", ability="Pressure", nature="Bold", moves=M, gender="", spe=0):
    return {"species": species, "item": item, "ability": ability, "moves": list(moves), "nature": nature,
            "evs": {"hp": 32, "atk": 0, "def": 0, "spa": 0, "spd": 34 - spe, "spe": spe}, "level": 50,
            "gender": gender}


def sw(pos, species, kind="switch", form=None):
    return "|%s|%s: %s|%s, L50|100/100" % (kind, pos, species, form or species)


def game(teams, p1, p2, held_out=0, p1_later=(), p2_later=()):
    """A game: each side's two leads, then later switch-ins (species, or (kind, species, form))."""
    lines = ["|start", sw("p1a", p1[0]), sw("p1b", p1[1]), sw("p2a", p2[0]), sw("p2b", p2[1]), "|turn|1"]
    for side, later in (("p1", p1_later), ("p2", p2_later)):
        for x in later:
            kind, sp, form = x if isinstance(x, tuple) else ("switch", x, None)
            lines += [sw(side + "a", sp, kind, form), "|"]
    lines += ["|upkeep", "|turn|2", "|", "|win|p1"]
    return {"lines": lines, "teams": list(teams), "format": 0, "series": -1, "series_game": 0,
            "rating": [-1, -1], "winner": 0, "end": 0, "held_out": held_out}


def write_set(folder, games, teams):
    folder.mkdir(parents=True, exist_ok=True)
    text = "".join(json.dumps(g) + "\n" for g in games)
    (folder / "games.jsonl.gz").write_bytes(gzip.compress(text.encode("utf-8"), mtime=0))
    (folder / "teams.json").write_text(json.dumps(teams), encoding="utf-8")
    manifest = {"counts": {"kept": len(games), "held_out_games": sum(g["held_out"] for g in games),
                           "teams": len(teams)}}
    (folder / "manifest.json").write_text(json.dumps(manifest), encoding="utf-8")
    return folder


def files(out):
    return {p.name: p.read_bytes() for p in sorted(out.iterdir())}


# ---- builds


def test_builds_count_distinct_teams_and_sort_moves(tmp_path):
    teams = [[mon("A", gender="F"), mon("B"), mon("C"), mon("D"), mon("E"), mon("G")],
             [mon("A", moves=M[::-1], gender="M"), mon("B"), mon("C"), mon("D"), mon("E"), mon("H")],
             [mon("A", item="Choice Scarf"), mon("B"), mon("C"), mon("D"), mon("E"), mon("G")]]
    # team 0 plays twice: still one team
    games = [game([0, 1], "AB", "AB"), game([0, 2], "AB", "AB"), game([1, 0], "AB", "AB")]
    out = tmp_path / "t"
    assert tb.main(["build", "--set", str(write_set(tmp_path / "set", games, teams)), "--out", str(out),
                    "--split", "all"]) == 0
    b = json.loads((out / tb.BUILDS_FILE).read_text(encoding="utf-8"))
    assert list(b) == ["A", "B", "C", "D", "E", "G", "H"]
    assert [(r["item"], r["count"]) for r in b["A"]] == [("Leftovers", 2), ("Choice Scarf", 1)]
    assert b["A"][0]["moves"] == sorted(M) and b["A"][0]["gender"] == "F"
    assert b["B"][0]["count"] == 3 and b["G"][0]["count"] == 2
    assert list(b["A"][0]) == ["species", "item", "ability", "moves", "nature", "evs", "level", "gender", "count"]
    meta = json.loads((out / tb.META_FILE).read_text(encoding="utf-8"))
    assert meta["split"] == "all" and meta["counts"]["teams"] == 3 and meta["counts"]["builds"] == 8


def test_builds_ties_by_text_and_points_make_a_build():
    teams = [[mon("A", item="Zoom Lens")], [mon("A", item="Air Balloon")], [mon("A", spe=2)], [mon("A")]]
    rows = tb.builds_table(teams, [0, 1, 2, 3])["A"]
    assert [r["count"] for r in rows] == [1, 1, 1, 1]
    assert [tb.entry_text(r) for r in rows] == sorted(tb.entry_text(r) for r in rows)
    assert len(rows) == 4


def test_same_bytes_and_game_order_does_not_matter(tmp_path):
    teams = [[mon("A"), mon("B", gender="F"), mon("C"), mon("D"), mon("E"), mon("F")],
             [mon("A", item="Choice Scarf"), mon("B", gender="M"), mon("C"), mon("D"), mon("G"), mon("H")]]
    games = [game([0, 1], "AB", "GH", p1_later="CD", p2_later="AB"),
             game([1, 0], "AG", "EF", p1_later="H", p2_later="AB")]
    s1 = write_set(tmp_path / "s1", games, teams)
    s2 = write_set(tmp_path / "s2", games[::-1], teams)
    # the team list in the other order too: only the gender of B changes
    swapped = [dict(g, teams=[1 - t for t in g["teams"]]) for g in games[::-1]]
    s3 = write_set(tmp_path / "s3", swapped, teams[::-1])
    outs = []
    for i, s in enumerate([s1, s1, s2, s3]):
        outs.append(tmp_path / ("o%d" % i))
        assert tb.main(["build", "--set", str(s), "--out", str(outs[-1]), "--split", "all"]) == 0
    a, b, c, d = (files(o) for o in outs)
    assert a == b and a[tb.BUILDS_FILE] == c[tb.BUILDS_FILE] and a[tb.BRINGS_FILE] == c[tb.BRINGS_FILE]
    assert a[tb.BRINGS_FILE] == d[tb.BRINGS_FILE]
    ab, db = (json.loads(x[tb.BUILDS_FILE]) for x in (a, d))
    assert ab["B"][0]["gender"] == "F" and db["B"][0]["gender"] == "M"
    db["B"][0]["gender"] = "F"
    assert ab == db


# ---- sides and bring counts


def test_sides_leads_seen_mega_drag_replace():
    teams = [[mon(x) for x in "ABCDEF"], [mon(x) for x in "GHIJKL"]]
    g = game([0, 1], "AB", "GH", p1_later=["C", ("switch", "A", "A-Mega"), ("switch", "A", "A-Mega"),
                                           ("drag", "D", None)],
             p2_later=[("replace", "I", None)])
    s1, s2 = tb.read_sides(g, 0, teams)
    assert s1["leads"] == (0, 1) and s1["seen"] == ["A", "B", "C", "D"]
    assert s1["kinds"] == ["switch", "switch", "switch", "drag"]
    assert s2["leads"] == (0, 1) and s2["seen"] == ["G", "H", "I"]


def test_brings_counts_three_seen_and_unclear_leads():
    teams = [[mon(x) for x in "ABCDEF"], [mon(x) for x in "ABCDGH"]]
    games = [game([0, 1], "AB", "AB", p1_later="CD", p2_later="G"),   # p2 shows three
             game([0, 1], "AC", "AB", p1_later="EF", p2_later="CD")]
    games[1]["lines"].insert(3, sw("p1a", "D"))  # a third switch-in before turn 1: leads not clear
    sides = [s for i, g in enumerate(games) for s in tb.read_sides(g, i, teams)]
    b = tb.brings_table(sides)
    assert b["sides"] == {"read": 4, "fully_seen": 2, "three_seen": 1, "two_or_fewer_seen": 0,
                          "more_than_four": 1, "leads_not_clear": 1, "more_than_four_by_kind": {"switch": 1}}
    # roster/brought: fully seen sides only (game 0 p1, game 1 p2)
    assert b["per_species"]["A"] == {"roster": 2, "brought": 2, "led_roster": 3, "led": 3}
    assert b["per_species"]["G"] == {"roster": 1, "brought": 0, "led_roster": 2, "led": 0}
    assert b["per_species"]["E"] == {"roster": 1, "brought": 0, "led_roster": 1, "led": 0}
    assert b["per_pair"] == {}  # every pair has a roster count under 5


def test_pairs_kept_from_five():
    sides = [{"roster": list("ABCDEF"), "seen": list("ABCD"), "kinds": ["switch"] * 4, "leads": (0, 1)}] * 4 + \
            [{"roster": list("ABCDEF"), "seen": list("ABEF"), "kinds": ["switch"] * 4, "leads": (0, 1)}]
    b = tb.brings_table(sides)
    assert b["per_pair"]["A|B"] == {"roster": 5, "brought_both": 5}
    assert b["per_pair"]["C|D"] == {"roster": 5, "brought_both": 4}
    assert b["per_pair"]["E|F"] == {"roster": 5, "brought_both": 1}
    assert len(b["per_pair"]) == 15


def test_ident_off_the_roster_stops_without_the_line(tmp_path, capsys):
    teams = [[mon(x) for x in "ABCDEF"], [mon(x) for x in "GHIJKL"]]
    games = [game([0, 1], "AB", "GH"), game([0, 1], "AB", "GH", p1_later=["G"])]
    with pytest.raises(tb.TableError, match="game 1"):
        tb.sides_of(games, teams, [0, 1])
    with pytest.raises(SystemExit) as e:
        tb.main(["build", "--set", str(write_set(tmp_path / "set", games, teams)), "--out", str(tmp_path / "o"),
                 "--split", "all"])
    assert "game 1" in str(e.value) and "|" not in str(e.value)


# ---- weights


def brings(per_species=None, per_pair=None):
    return {"format": 1, "per_species": per_species or {}, "per_pair": per_pair or {}, "sides": {}}


def test_product_rule_by_hand():
    # rates: A, B 9/10; C, D 1/2 (D from counts, C absent); E, F 1/10
    b = brings({"A": {"roster": 8, "brought": 8}, "B": {"roster": 8, "brought": 8},
                "D": {"roster": 2, "brought": 1}, "E": {"roster": 8, "brought": 0},
                "F": {"roster": 8, "brought": 0}})
    rows = dict(tb.product_rule(b, list("ABCDEF")))
    assert len(rows) == 15 and sum(rows.values()) == 1
    assert rows[(0, 1, 2, 3)] == F(6561, 9919)
    assert rows[(0, 1, 2, 4)] == F(729, 9919)
    assert rows[(2, 3, 4, 5)] == F(1, 9919)
    assert tb.rank_of(list(rows.items()), (0, 1, 2, 4)) == 5  # four tie at 729, behind 6561


def test_pair_rule_clip():
    b = brings({"A": {"roster": 98, "brought": 0}, "B": {"roster": 98, "brought": 0},
                "C": {"roster": 98, "brought": 98}, "D": {"roster": 98, "brought": 98}},
               {"A|B": {"roster": 98, "brought_both": 98},     # 9900 -> 4
                "C|D": {"roster": 98, "brought_both": 0},      # about 0.01 -> 1/4
                "E|F": {"roster": 6, "brought_both": 3}})      # 2, inside the clip
    roster = list("ABCDEF")
    base = tb.product_rule(b, roster)
    want = []
    for four, w in base:
        names = {roster[i] for i in four}
        w *= (4 if {"A", "B"} <= names else 1) * (F(1, 4) if {"C", "D"} <= names else 1) * \
            (2 if {"E", "F"} <= names else 1)
        want.append((four, w))
    total = sum(w for _, w in want)
    assert tb.pair_rule(b, roster) == [(f, w / total) for f, w in want]


def test_lead_rule_by_hand():
    b = brings({"A": {"roster": 10, "brought": 0, "led_roster": 10, "led": 10},   # share above 1 -> 1
                "C": {"roster": 4, "brought": 4, "led_roster": 4, "led": 0}})     # 3/16; B, D absent: 1/2
    rows = dict(tb.lead_rule(b, list("ABCD")))
    assert rows == {(0, 1): F(4, 13), (0, 2): F(3, 26), (0, 3): F(4, 13), (1, 2): F(3, 52), (1, 3): F(2, 13),
                    (2, 3): F(3, 52)}
    assert tb.rank_of(list(rows.items()), (0, 1)) == 2 and tb.rank_of(list(rows.items()), (1, 3)) == 3


# ---- measurement


def measure_set():
    """Three train teams, two held-out teams; every number of the report is worked out in the tests."""
    teams = [
        [mon("A", item="Choice Scarf"), mon("B"), mon("C"), mon("D", item="Zoom Lens"), mon("E"), mon("F")],
        [mon("A"), mon("B"), mon("C"), mon("D", item="Air Balloon"), mon("G"), mon("H")],
        [mon("A"), mon("B"), mon("C", moves=S), mon("D", item="Life Orb"), mon("G"), mon("H")],
        # held out: index 3 shows moves from the fourth sorted move on, index 4 from the first
        [mon("A", item="Choice Scarf"), mon("B", nature="Calm"), mon("C", moves=S), mon("D", item="Air Balloon"),
         mon("E", spe=2), mon("X")],
        [mon("G"), mon("H"), mon("B"), mon("C"), mon("D", item="Zoom Lens"), mon("F")],
    ]
    games = [game([0, 1], "AB", "GH", p1_later="CD", p2_later="AB"),
             game([0, 2], "EF", "CD", p1_later="AB", p2_later="GH"),
             game([3, 4], "CD", "GB", held_out=1, p1_later="AB", p2_later="HC"),
             game([3, 4], "AB", "GH", held_out=1, p1_later="C")]
    return games, teams


def test_measure_by_hand(tmp_path):
    games, teams = measure_set()
    pool = [teams[4][::-1], [dict(s, evs=dict(s["evs"], hp=0, spd=32)) for s in teams[3]], teams[0]]
    (tmp_path / "pool.json").write_text(json.dumps(pool), encoding="utf-8")
    m = tb.measure(games, teams, "x", {"kept": 4, "held_out_games": 2, "teams": 5}, tmp_path / "pool.json")
    s = m["set"]
    assert (s["train_teams"], s["test_teams"], s["held_out_games"], s["matches_manifest"]) == (3, 2, 2, True)
    assert m["tables"]["species"] == 8 and m["tables"]["builds"] == 12

    a, t = m["builds"]["all_members"], m["builds"]["species_in_table"]
    assert a["units"] == 12 and a["species_absent"] == 1 and t["units"] == 11
    count = lambda e, k: e[k]["count"]  # noqa: E731
    assert [count(a, k) for k in ("exact", "exact_within_1", "exact_within_3", "exact_within_10",
                                  "item_and_ability", "four_moves")] == [10, 6, 10, 10, 11, 11]
    assert a["stat_points_differ"] == 1 and t["exact"]["count"] == 10
    assert a["exact"]["share"] == round(10 / 12, 6)
    assert a["exact"]["margin"] == round(2 * math.sqrt((10 / 12) * (2 / 12) / 12), 6)
    shown = a["moves_shown"]
    assert [shown["0"][k]["count"] for k in ("exact", "within_1", "within_3")] == [10, 6, 10]
    assert shown["0"]["mean_candidates"] == 1.5 and t["moves_shown"]["0"]["mean_candidates"] == round(18 / 11, 6)
    # one move shown: C of team 3 shows Sing, which leaves its own build alone at rank 1
    assert [shown["1"][k]["count"] for k in ("exact", "within_1", "within_3")] == [10, 7, 10]
    assert shown["1"]["mean_candidates"] == round(17 / 12, 6)
    assert shown["2"]["within_1"]["count"] == 7

    f = m["fours"]
    assert f["units"] == 2
    p = f["product_rule"]
    # ranks 6 (six fours tie at 4/41) and 3 (three tie at 18/125)
    assert p["mean_rank"]["mean"] == 4.5
    assert [p["within_%d" % k]["count"] for k in (1, 3, 5, 8)] == [0, 1, 1, 2]
    assert p["mean_weight"]["mean"] == round((4 / 41 + 18 / 125) / 2, 6)
    assert p["mean_log_weight"]["mean"] == round((math.log(4 / 41) + math.log(18 / 125)) / 2, 6)
    assert f["pair_rule"]["mean_rank"] == p["mean_rank"]  # no pair reaches a roster count of 5
    assert f["uniform"]["within_3"] == 0.2 and f["uniform"]["mean_weight"] == round(1 / 15, 6)

    ld = m["leads"]
    # leads C, D rank 1 of their four; leads G, B rank 5
    assert ld["units"] == 2 and ld["lead_rule"]["mean_rank"]["mean"] == 3.0
    assert [ld["lead_rule"]["within_%d" % k]["count"] for k in (1, 2, 3)] == [1, 1, 1]
    assert ld["lead_rule"]["mean_weight"]["mean"] == round((49 / 253 + 12 / 78.5) / 2, 6)
    assert m["test_sides"]["fully_seen"] == 2 and m["not_scored"]["sides_not_fully_seen"] == 2
    assert m["test_sides"]["three_seen"] == 1 and m["test_sides"]["two_or_fewer_seen"] == 1
    assert m["also_pool"]["test_teams_in_pool"] == 1 and m["also_pool"]["test_teams_in_pool_stat_points_aside"] == 2


def test_measure_builds_stat_points_and_item_with_ability():
    teams = [[mon("A", spe=2)]] * 3 + [[mon("A")]] + [[mon("A", item="Choice Scarf")]] * 2 + \
            [[mon("B")], [mon("B", item="Life Orb", ability="Levitate")]] + \
            [[mon("A"), mon("B", ability="Levitate")]]
    builds = tb.builds_table(teams, range(8))
    assert [r["count"] for r in builds["A"]] == [3, 2, 1]
    a = tb.measure_builds(builds, teams, {8})["all_members"]
    # A: two candidates match, the one with its stat points too has count 1, so rank 3 and no stat point miss;
    # B: item only on one candidate, ability only on the other
    assert a["stat_points_differ"] == 0
    assert [a[k]["count"] for k in ("exact", "exact_within_1", "exact_within_3", "item_and_ability",
                                    "four_moves")] == [1, 0, 1, 1, 2]
    assert [a["moves_shown"]["0"][k]["count"] for k in ("within_1", "within_3")] == [0, 1]


def test_measure_cli_writes_report(tmp_path):
    games, teams = measure_set()
    out = tmp_path / "o"
    assert tb.main(["measure", "--set", str(write_set(tmp_path / "set", games, teams)), "--out", str(out)]) == 0
    assert sorted(p.name for p in out.iterdir()) == ["measure.json", "measure.md"]
    md = (out / "measure.md").read_text(encoding="utf-8")
    assert "agree with" in md and "10 of 12" in md


def test_measure_stops_when_a_team_is_on_both_sides():
    games, teams = measure_set()
    games.append(game([0, 3], "AB", "AB", held_out=1, p1_later="CD", p2_later="CD"))
    with pytest.raises(tb.TableError, match="both sides"):
        tb.measure(games, teams)


def test_measure_stops_on_a_reordered_copy_across_the_split():
    games, teams = measure_set()
    teams.append(teams[0][::-1])
    games.append(game([5, 4], "AB", "GH", held_out=1, p1_later="CD", p2_later="BC"))
    with pytest.raises(tb.TableError, match="both sides"):
        tb.measure(games, teams)
    # moves in another order and another gender: the same six builds, so stopped too
    teams[5] = [dict(s, moves=s["moves"][::-1], gender="F") for s in teams[0]]
    with pytest.raises(tb.TableError, match="both sides"):
        tb.measure(games, teams)
    # one move apart: another team
    teams[5] = [dict(teams[0][0], moves=S)] + teams[0][1:]
    assert tb.measure(games, teams)["set"]["test_teams_with_train_builds"] == 0
    # only the level apart: not stopped, but counted by the build table's key
    teams[5] = [dict(s, level=49) for s in teams[0]]
    assert tb.measure(games, teams)["set"]["test_teams_with_train_builds"] == 1
    assert tb.measure(*measure_set())["set"]["test_teams_with_train_builds"] == 0


def test_out_inside_a_git_work_tree_must_be_ignored(tmp_path):
    repo = tmp_path / "repo"
    repo.mkdir()
    subprocess.run(["git", "init", "-q", str(repo)], check=True)
    (repo / ".gitignore").write_text("private/\n", encoding="utf-8")
    games, teams = measure_set()
    s = write_set(tmp_path / "set", games, teams)
    with pytest.raises(SystemExit):
        tb.main(["build", "--set", str(s), "--out", str(repo / "public" / "t")])
    assert not (repo / "public").exists()
    assert tb.main(["build", "--set", str(s), "--out", str(repo / "private" / "t")]) == 0
