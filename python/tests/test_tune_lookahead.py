"""The tuning harness's bookkeeping (bench/python/tune_lookahead.py): specs, pairing and mirroring, resume and
the summary's math. No torch: its two games use CG's Material scorer. Plain-script mode:
PYTHONPATH=python python python/tests/test_tune_lookahead.py"""

import json
import math
import os
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(os.path.dirname(os.path.dirname(HERE)), "bench", "python"))

import tune_lookahead as tl  # noqa: E402


def test_specs():
    r = tl.resolve("pcsa", 400, 1000)
    base, o = tl.parse_opts(r["name"])
    assert r["kind"] == "scorer" and base == "lookahead"
    assert o["budget_ms"] == "400" and o["previewplayouts"] == "0" and o["previewms"] == "1000"
    assert o["depth"] == "3" and o["worlds"] == "24" and o["blend"] == "0.5" and o["previewdraws"] == "3"
    o2 = tl.parse_opts(tl.resolve("pcsa+depth=2,keeptheirs=4,previewplayouts=1", 400, 1000)["name"])[1]
    assert o2["depth"] == "2" and o2["keeptheirs"] == "4" and o2["previewplayouts"] == "1" and o2["budget_ms"] == "400"
    o3 = tl.parse_opts(tl.resolve("lookahead@depth=2,budget_ms=900", 400, 1000, {"builds": "C:/x/b.json"})["name"])[1]
    assert o3["budget_ms"] == "900" and o3["builds"] == "C:/x/b.json"
    assert tl.resolve("tower", 1, 1) == {"kind": "builtin", "name": "tower", "spec": "tower"}
    assert tl.resolve("plain", 1, 1)["name"] == "lookahead"
    assert tl.resolve("builtin:max_damage", 1, 1)["name"] == "max_damage"
    # every scorer player builds on one thread (players side by side), even when the spec names more
    assert o["threads"] == "1" and o2["threads"] == "1" and o3["threads"] == "1"
    assert tl.parse_opts(tl.resolve("pcsa+threads=4", 400, 1000)["name"])[1]["threads"] == "1"
    assert tl.parse_opts(tl.resolve("lookahead@threads=8,depth=2", 400, 1000)["name"])[1]["threads"] == "1"


def test_grid():
    pts = tl.parse_grid("blend=0.2,0.5,0.8;depth=2,3")
    assert len(pts) == 6 and pts[0] == {"blend": "0.2", "depth": "2"}
    specs = tl.grid_specs("blend=0.2,0.5,0.8;depth=2,3", "pcsa")
    assert len(specs) == 5 and "pcsa+blend=0.5,depth=3" not in specs  # the live point is the baseline


def test_pairs_and_mirrors():
    accepted = list(range(0, 40, 2))
    pairs = tl.draw_pairs(accepted, 5, 11)
    assert pairs == tl.draw_pairs(accepted, 5, 11) and pairs != tl.draw_pairs(accepted, 5, 12)
    assert all(x != y and x in accepted and y in accepted for x, y in pairs)
    a, b, c = tl.resolve("pcsa", 300, 1000), tl.resolve("pcsa+blend=0.8", 300, 1000), tl.resolve("tower", 300, 1000)
    jobs = tl.make_jobs([(a, b, 300), (a, c, 300)], pairs, 11, "run")
    assert len(jobs) == 5 * 2 * 2 and len({j["key"] for j in jobs}) == len(jobs)
    for i, (x, y) in enumerate(pairs):
        js = [j for j in jobs if j["pair"] == i]
        assert {(j["team_x"], j["team_y"]) for j in js} == {(x, y)}  # same teams for every matchup
        assert len({j["seed"] for j in js}) == 1  # and the same battle seed
        assert sorted(j["a_seat"] for j in js) == [0, 0, 1, 1] and all(j["a_seat"] == j["mirror"] for j in js)
    assert [j["pair"] for j in jobs] == sorted(j["pair"] for j in jobs)  # pair-major
    # the same matchup listed twice is played once
    assert len(tl.make_jobs([(a, b, 300), (a, b, 300)], pairs, 11, "run")) == 10


def _rec(pair, mirror, score, key=None, error=None, ms=100.0, dec=10):
    side = {"decisions": dec, "ms": ms * dec, "ms_max": ms, "over_budget": 0, "late": 0, "fallback": 0, "preview_ms": 0.0,
            "depth": {"3": dec - 1, "2": 1}, "cut": {"none": dec - 1, "dropped_level_3": 1}, "answered_by": {"scorer": dec}}
    r = {"kind": "game", "key": key or "k%d.%d" % (pair, mirror), "a": {"name": "A", "spec": "a", "kind": "scorer"},
         "b": {"name": "B", "spec": "b", "kind": "scorer"}, "budget": 300, "pair": pair, "mirror": mirror, "score_a": score,
         "turns": 20, "truncated": False, "wall_s": 3.0, "a_stats": side, "b_stats": dict(side, ms=2 * ms * dec)}
    if error:
        r["error"] = error
    return r


def test_summary_math():
    assert tl.a_score(0, 0) == 1.0 and tl.a_score(1, 0) == 0.0 and tl.a_score(-1, 1) == 0.5 and tl.a_score(0, 1) == 0.0
    # pairs: (1, 1), (1, 0), (0, 0), (1, 0.5)
    recs = [_rec(0, 0, 1.0), _rec(0, 1, 1.0), _rec(1, 0, 1.0), _rec(1, 1, 0.0), _rec(2, 0, 0.0), _rec(2, 1, 0.0), _rec(3, 0, 1.0), _rec(3, 1, 0.5)]
    s = tl.score_stats(recs)
    assert s["games"] == 8 and s["pairs"] == 4 and abs(s["score"] - 4.5 / 8) < 1e-12
    means = [1.0, 0.5, 0.0, 0.75]
    mu = sum(means) / 4
    sd = math.sqrt(sum((m - mu) ** 2 for m in means) / 3)
    assert abs(s["pair_sd"] - sd) < 1e-12
    assert abs(s["ci"][0] - (4.5 / 8 - 1.96 * sd / 2)) < 1e-12 and abs(s["ci"][1] - (4.5 / 8 + 1.96 * sd / 2)) < 1e-12
    lo, hi = tl.wilson(4.5, 8)
    assert 0 < lo < 4.5 / 8 < hi < 1 and s["wilson"] == [lo, hi]
    assert s["wins"] == 4 and s["losses"] == 3 and s["ties"] == 1
    rows = tl.summarize([tl._flat(r) for r in recs + [_rec(9, 0, 1.0, error="boom")]])
    assert len(rows) == 1 and rows[0]["games"] == 8  # the failed game is not counted
    sa, sb = rows[0]["side_a"], rows[0]["side_b"]
    assert sa["ms_per_decision"] == 100.0 and sb["ms_per_decision"] == 200.0 and sa["decisions"] == 80
    assert abs(sa["depth_mean"] - (3 * 72 + 2 * 8) / 80) < 1e-12 and abs(sa["cut_share"] - 0.1) < 1e-12
    assert "| a | b | 300 | 8 (4) | 56.2 |" in tl.summary_table(rows)


def test_resume_skips_finished_games():
    with tempfile.TemporaryDirectory() as d:
        out = os.path.join(d, "g.jsonl")
        with open(out, "w", encoding="utf-8") as f:
            f.write(json.dumps(_rec(0, 0, 1.0, key="x")) + "\n" + json.dumps(_rec(0, 1, 1.0, key="y", error="E")) + "\n{cut")
        recs = tl.load_records(out)
        assert len(recs) == 2 and tl.done_keys(recs) == {"x"}  # a failed game and a cut line are played again
        argv = ["compare", "--a", "lookahead@depth=1,worlds=1", "--b", "tower", "--pairs", "1", "--budgets", "50",
                "--previewms", "200", "--scorer", "material", "--workers", "0", "--max-steps", "400", "--out", out]
        assert tl.main(argv) == 0
        games = [r for r in tl.load_records(out) if r["key"] not in ("x", "y")]
        assert len(games) == 2 and not any(g.get("error") for g in games), [g.get("traceback") for g in games]
        assert sorted(g["a_seat"] for g in games) == [0, 1] and all(g["teams_check"] == [True, True] for g in games)
        assert all(g["a_stats"]["decisions"] > 0 and g["b_stats"]["decisions"] > 0 for g in games)
        assert tl.main(argv) == 0  # a rerun plays nothing new
        assert len(tl.load_records(out)) == 4  # x, y and the two games; the cut line stays unread
        assert os.path.exists(out + ".summary.md") and os.path.exists(out + ".summary.json")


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
