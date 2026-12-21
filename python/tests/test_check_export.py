"""tools/pools/check_export.py on a small fixture: a dated object team, a plain team, a duplicate of a shipped team
(its sets reordered) and an illegal team; accepted, rejected with the reason, warnings by kind, duplicates and
the date range, with nothing modified. Run with pytest, or as a plain script:
PYTHONPATH=python python python/tests/test_check_export.py"""

import copy
import importlib.util
import json
import os
import tempfile
from collections import Counter
from pathlib import Path

import champions_gym as cg

ROOT = Path(__file__).resolve().parents[2]


def _module():
    spec = importlib.util.spec_from_file_location("check_export", ROOT / "tools/pools/check_export.py")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


CE = _module()


def _fresh(team):
    """The team with one stat point of one set moved (still legal): a team not in the pool."""
    t = copy.deepcopy(team)
    for s in t[1:]:
        ev = s["evs"]
        a = next((k for k in ("hp", "def", "spd") if ev.get(k, 0) >= 2), None)
        b = next((k for k in ("hp", "def", "spd") if k != a and ev.get(k, 0) < 31), None)
        if a and b:
            ev[a] -= 1
            ev[b] = ev.get(b, 0) + 1
            return t
    raise AssertionError("no set to change")


def test_check_export_fixture():
    pool = json.loads(Path(cg.TEAMS).read_text(encoding="utf-8"))
    dated = {"date": "2026-12-04", "source": "pcsa-ladder", "id": "a", "team": _fresh(pool[0])}
    # A Modest Bellibolt with no Sp. Atk points (pool team 18 with its nature and stat points
    # contradicting its moves): not a set of the shipped pool, whose spreads are repaired.
    plain = _fresh(pool[18])
    assert plain[0]["species"] == "Bellibolt"
    plain[0] = dict(plain[0], nature="Modest", evs={"hp": 32, "atk": 0, "def": 2, "spa": 0, "spd": 32, "spe": 0})
    dup = {"date": "2026-12-05T01:34:08", "source": "pcsa-ladder", "id": "b", "team": list(reversed(pool[7]))}
    illegal = copy.deepcopy(pool[3])
    illegal[0]["evs"] = {"hp": 32, "atk": 32, "spe": 32}
    d = tempfile.mkdtemp()
    path = os.path.join(d, "2026-12-05.json")
    out = os.path.join(d, "summary.json")
    text = json.dumps([dated, plain, dup, illegal], indent=1)
    Path(path).write_text(text, encoding="utf-8")
    shipped = Path(cg.TEAMS).read_bytes()
    try:
        code = CE.main([path, "--json", out, "--show", "2"])
        assert code == 1  # a team is rejected
        assert Path(path).read_text(encoding="utf-8") == text and Path(cg.TEAMS).read_bytes() == shipped
        r = json.loads(Path(out).read_text(encoding="utf-8"))["files"][0]
        assert (r["teams"], r["accepted"], r["new_accepted"]) == (4, 3, 2), r
        assert [x["team"] for x in r["rejected"]] == [3] and "stat points total" in r["rejected"][0]["reason"]
        assert r["duplicates_of_pool"] == [{"team": 2, "id": "b", "pool_team": 7}], r["duplicates_of_pool"]
        assert r["repeated_in_files"] == []
        # the duplicate, and five sets of each other but the Bellibolt's team (four: its Bellibolt is not in the pool)
        assert r["sets_in_pool"] == 6 + 5 + 4 + 5 and r["sets"] == 24
        assert r["dates"]["dated"] == 2 and r["dates"]["undated"] == 1
        assert (r["dates"]["first"], r["dates"]["last"]) == ("2026-12-04", "2026-12-05T01:34:08")
        assert r["sources"] == {"pcsa-ladder": 2}
        # warnings: as team_problems gives them, the Bellibolt's among them, on the set it names
        probs = cg.team_problems(path, "regmd-singles")
        want = Counter(k for t in probs for k, _ in t if k.startswith("warning"))
        assert r["warnings_by_kind"] == dict(want) and want[CE.CT.K_RAISES_NO_POINTS] >= 1
        belli = [w for w in r["warnings"] if w["kind"] == CE.CT.K_RAISES_NO_POINTS and w["team"] == 1]
        assert len(belli) == 1 and plain[belli[0]["set"]]["species"] == "Bellibolt", belli
        # the same file twice: every team of the second is repeated
        code = CE.main([path, path, "--json", out])
        files = json.loads(Path(out).read_text(encoding="utf-8"))["files"]
        assert [x["team"] for x in files[1]["repeated_in_files"]] == [0, 1, 2, 3] and files[1]["new_accepted"] == 0
    finally:
        for p in (path, out):
            if os.path.exists(p):
                os.remove(p)
        os.rmdir(d)


if __name__ == "__main__":
    test_check_export_fixture()
    print("ok")
