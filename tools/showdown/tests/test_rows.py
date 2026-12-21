"""rows.py on a fake champions_gym (made-up games, small arrays): byte-identical files for the same input and for
any --chunk, shards that never split a game, the order by episode, the rewritten slot, cut on every row, every
row check failing on broken input with no file written, the manifest's keys, the refusals of --out, the fixed
zip date, --max-seconds; and, when the wheel and the bench tool are built, one run on a tiny set of engine
games."""

import json
import os
import subprocess
import sys
import types
import zipfile
from pathlib import Path
from typing import Any, NamedTuple

import pytest

np = pytest.importorskip("numpy")

import made_up  # noqa: F401,E402  (puts the tools folder on the path)
import rows as rw  # noqa: E402
from common import ROOT  # noqa: E402

S = 3  # single actions of the fake layout

OPEN_ARRAYS = [
    ("rows", (2, 3), "float32"), ("row_ids", (2, 2), "int32"), ("field", (4,), "float32"), ("positions", (4, 3), "float32"),
    ("pos_rows", (4,), "int32"), ("last", (2, 2), "float32"), ("last_ids", (2, 2), "int32"), ("context", (3,), "float32"),
    ("actions", (2, S, 2), "float32"), ("action_ids", (2, S), "int32"), ("pair_mask", (S, S), "uint8"),
    ("seat", (), "uint8"), ("kind", (), "uint8"), ("slot", (), "int32"), ("episode", (), "uint64"), ("decision", (), "int64"),
    ("turn", (), "uint16"), ("pending", (), "uint8"), ("has_decision", (), "uint8"),
]
LABELS = [("left_allowed", (S,), "uint8"), ("right_allowed", (S,), "uint8"), ("pair", (), "int32"), ("outcome", (), "int8"),
          ("forfeit", (), "uint8"), ("rating", (), "int16"), ("format", (), "uint8"), ("series_game", (), "uint8"),
          ("completed", (2,), "uint8"), ("team", (2,), "int32")]
FORBIDDEN_KEYS = ("rating", "name", "id", "replay", "time", "date", "path")


class CGError(RuntimeError):
    pass


DoublesOpenObs = NamedTuple("DoublesOpenObs", [(n, Any) for n, _, _ in OPEN_ARRAYS])
ReplayLabels = NamedTuple("ReplayLabels", [(n, Any) for n, _, _ in LABELS])


def made_up_game(seats, teams=(0, 1), winner=0, end=0, held_out=0, series=-1, cut=False, left=False, fmt=0, rating=(1300, -1)):
    """A made-up record: `seats` lists the pending seat of each asked decision; `lines` carries them for the fake."""
    lines = ["|d|%d" % s for s in seats] + (["|cut"] if cut else []) + (["|left"] if left else [])
    return {"lines": lines, "teams": list(teams), "format": fmt, "series": series, "series_game": 1 if series >= 0 else 0,
            "rating": list(rating), "winner": winner, "end": end, "held_out": held_out}


def write_set(folder, games, teams=6):
    folder = Path(folder)
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "games.jsonl").write_text("".join(json.dumps(g) + "\n" for g in games), encoding="utf-8")
    (folder / "teams.json").write_text(json.dumps([[{"species": "Absol"}] * 6] * teams), encoding="utf-8")
    (folder / "manifest.json").write_text(json.dumps({"ruleset": "made-up", "fill_rule": {"version": 1}, "stat_point_options": {},
                                                      "held_out_rule": {"version": 1}, "counts": {"left_out": {"no team sheets": 2}}}),
                                          encoding="utf-8")
    return folder


def default_games():
    return [
        made_up_game([0, 1, 0, 1, 0], teams=(0, 1), winner=0),
        made_up_game([1, 0, 1], teams=(2, 3), winner=1, end=1, cut=True),
        made_up_game([0], teams=(0, 1), winner=-1, left=True),
        made_up_game([0, 0, 1, 1], teams=(4, 5), winner=1, held_out=1, series=3),
        made_up_game([1, 1, 0], teams=(2, 3), winner=0, end=2, fmt=1),
    ]


class FakeReplays:
    """The interface-5.4 calls over the fake set: each decision's arrays are made from (episode, decision);
    `fake.BREAK` = (what, episode) breaks one game's rows."""

    def __init__(self, path, games=None, threads=1):
        self.mod = sys.modules["champions_gym"]
        recs = [json.loads(x) for x in (Path(path) / "games.jsonl").read_text(encoding="utf-8").splitlines() if x.strip()]
        self.recs = recs
        chosen = list(range(len(recs))) if games is None else list(games)
        self.left = [e for e in chosen if "|left" in recs[e]["lines"]]
        self.eps = [e for e in chosen if e not in self.left]
        self.seats = [[int(x.split("|")[2]) for x in recs[e]["lines"] if x.startswith("|d|")] for e in self.eps]
        self.at = [0] * len(self.eps)
        self.done = [0] * len(self.eps)

    @property
    def games(self):
        return len(self.eps)

    @property
    def episodes(self):
        return np.array(self.eps, dtype=np.uint64)

    @property
    def held_out(self):
        return np.array([self.recs[e]["held_out"] for e in self.eps], dtype=np.uint8)

    def live(self, g):
        return self.at[g] < len(self.seats[g])

    def pending(self):
        seat = np.array([self.seats[g][self.at[g]] if self.live(g) else 0 for g in range(self.games)], dtype=np.uint8)
        kind = np.array([1 + (self.at[g] % 3 == 2) if self.live(g) else 255 for g in range(self.games)], dtype=np.uint8)
        return seat, kind

    def broken(self, what, g):
        b = getattr(self.mod, "BREAK", None)
        return b is not None and b[0] == what and b[1] == self.eps[g]

    def observe_open(self, seat=None, out=None, threads=None):
        out = out or self.mod.new_doubles_open_obs(self.games)
        _, kind = self.pending()
        for g in range(self.games):
            for x in out:
                x[g] = 0
            if not self.live(g):
                out.kind[g] = 255
                continue
            e, d = self.eps[g], self.at[g]
            out.rows[g] = (e * 7 + d) % 5 / 4.0
            out.actions[g] = (e + d) % 3
            out.pair_mask[g] = 1
            out.pair_mask[g, S - 1, S - 1] = 0
            out.seat[g] = self.seats[g][d]
            out.kind[g] = kind[g] + (1 if self.broken("kind", g) else 0)
            out.context[g, 0 if kind[g] == 1 else 2] = 1
            out.slot[g] = g
            out.episode[g] = e
            out.decision[g] = d + (1 if self.broken("decision skip", g) and d >= 2 else 0) - (1 if self.broken("decision repeat", g) and d >= 2 else 0)
            out.turn[g] = 1 + d
            out.pending[g] = 0 if self.broken("pending", g) else 1
            out.has_decision[g] = 0 if self.broken("has_decision", g) else 1
            if self.broken("seat", g):
                out.seat[g] = 2
            if self.broken("open check", g):
                out.rows[g, 0, 0] = np.nan
        return out

    def labels(self, out=None):
        out = out or self.mod.new_replay_labels(self.games)
        for g in range(self.games):
            for x in out:
                x[g] = 0
            if not self.live(g):
                out.pair[g] = -1
                continue
            e, d = self.eps[g], self.at[g]
            r = self.recs[e]
            s = self.seats[g][d]
            if d % 2 == 0:
                lo, ro = (e + d) % (S - 1), (e + 2 * d) % S
                out.left_allowed[g, lo] = 1
                out.right_allowed[g, ro] = 1
                out.pair[g] = lo * S + ro
            else:
                out.left_allowed[g] = 1
                out.right_allowed[g] = 1
                out.pair[g] = -1
            w = r["winner"]
            out.outcome[g] = 1 if w == s else (0 if w == -1 else -1)
            out.forfeit[g] = int(r["end"] == 1)
            out.rating[g] = r["rating"][s] if 0 <= r["rating"][s] <= 32767 else -1
            out.format[g] = r["format"] + (d if self.broken("format", g) else 0)
            out.series_game[g] = r["series_game"]
            out.completed[g] = [e % 2, 0] if s == 0 else [0, e % 2]
            out.team[g] = [r["teams"][s], r["teams"][1 - s]]
            if self.broken("not swapped", g):
                out.team[g] = r["teams"]
            if self.broken("rating", g):
                out.rating[g] += d
            if self.broken("allowed value", g):
                out.left_allowed[g, 0] = 2
            if self.broken("allowed outside", g):
                out.left_allowed[g] = 0
                out.left_allowed[g, S - 1] = 1
                out.right_allowed[g] = 0
                out.right_allowed[g, S - 1] = 1
                out.pair[g] = -1
            if self.broken("pair", g):
                out.pair[g] = 0 if out.pair[g] != 0 else 1
            if self.broken("completed", g):
                out.completed[g, 0] = 2
        return out

    def step(self):
        self.done = [0] * self.games
        for g in range(self.games):
            if self.live(g):
                self.at[g] += 1
                self.done[g] = int(not self.live(g))

    def results(self):
        cut = np.array([int("|cut" in self.recs[e]["lines"]) for e in self.eps], dtype=np.uint8)
        return types.SimpleNamespace(cut=cut, forfeit=np.array([int(self.recs[e]["end"] == 1) for e in self.eps], dtype=np.uint8),
                                     done=np.array(self.done, dtype=np.uint8))

    def cut_causes(self):
        return ["label left" if "|cut" in self.recs[e]["lines"] else None for e in self.eps]

    def team_ids(self):
        return np.array([self.recs[e]["teams"] for e in self.eps], dtype=np.int32).reshape(self.games, 2)

    def report(self):
        c = [e for e in self.eps if "|cut" in self.recs[e]["lines"]]
        return {"version": "1", "fill_rules": [["rule", "made-up rule"]], "games_read": len(self.eps) + len(self.left),
                "games_kept": len(self.eps), "left_out": {"no_decision": list(self.left)} if self.left else {},
                "cut": {"label left": len(c)} if c else {}, "cut_before_first": {}, "cut_kinds": {}, "cut_before_first_kinds": {},
                "widened": 0, "last_step_failures": 0, "last_turn_empty": 0, "last_unplayed": 0, "forfeit_no_action": 0,
                "winner_differs": 0}

    def turn_check(self, samples=64, seed=0):
        n = sum(len(s) for s in self.seats)
        ep = np.array([e for e, s in zip(self.eps, self.seats) for _ in s], dtype=np.uint64)
        turn = np.array([d + 1 for s in self.seats for d in range(len(s))], dtype=np.uint32)
        out = np.array([[0, 4, 10][(d + e) % 3] for e, s in zip(self.eps, self.seats) for d in range(len(s))], dtype=np.uint8)
        return {"game": np.zeros(n, dtype=np.int32), "episode": ep, "step": turn, "turn": turn, "kind": np.zeros(n, dtype=np.uint8),
                "outcome": out, "hp_no_interval": np.zeros(n, dtype=np.uint16), "outcomes": {0: "inside", 4: "hp", 10: "skip_last"}}


def doubles_open_check(obs):
    if np.isnan(np.asarray(obs.rows)).any():
        raise CGError("doubles_open_check: rows")


def fake_module():
    m = types.ModuleType("champions_gym")
    m.CGError = CGError
    m.DoublesOpenObs = DoublesOpenObs
    m.ReplayLabels = ReplayLabels
    m.BREAK = None
    m.doubles_open_spec = lambda: {"interface": "D2", "hash": "0123456789abcdef", "vocab": [("species", 9)],
                                   "arrays": {n: (s, d, 0, 1, "") for n, s, d in OPEN_ARRAYS}}
    m.new_doubles_open_obs = lambda g: DoublesOpenObs(*(np.zeros((g,) + s, dtype=d) for _, s, d in OPEN_ARRAYS))
    m.new_replay_labels = lambda g: ReplayLabels(*(np.zeros((g,) + s, dtype=d) for _, s, d in LABELS))
    m.doubles_open_check = doubles_open_check
    m.DoublesReplays = FakeReplays
    return m


@pytest.fixture
def fake(monkeypatch):
    m = fake_module()
    monkeypatch.setitem(sys.modules, "champions_gym", m)
    return m


def run(set_dir, out, *extra):
    return rw.checked_main(["--set", str(set_dir), "--out", str(out)] + [str(x) for x in extra])


def folder_bytes(folder):
    return {p.name: p.read_bytes() for p in sorted(Path(folder).iterdir())}


def test_same_input_twice_and_any_chunk(fake, tmp_path):
    s = write_set(tmp_path / "set", default_games())
    assert run(s, tmp_path / "a") == 0
    assert run(s, tmp_path / "b") == 0
    assert run(s, tmp_path / "c", "--chunk", 1, "--threads", 3) == 0
    a = folder_bytes(tmp_path / "a")
    assert a == folder_bytes(tmp_path / "b") == folder_bytes(tmp_path / "c")
    assert "rows-00000.npz" in a and "manifest.json" in a


def test_shards_order_slot_and_cut(fake, tmp_path):
    s = write_set(tmp_path / "set", default_games())
    assert run(s, tmp_path / "o", "--max-rows", 6, "--chunk", 2) == 0
    m = json.loads((tmp_path / "o" / "manifest.json").read_text(encoding="utf-8"))
    assert [f["rows"] for f in m["files"]] == [5, 3, 4, 3]
    sizes = {0: 5, 1: 3, 3: 4, 4: 3}
    eps = []
    for f in m["files"]:
        a = rw.read_npz(tmp_path / "o" / f["name"])
        assert len(a["episode"]) == f["rows"] <= 6
        e = a["episode"].tolist()
        eps += e
        for ep in set(e):
            assert e.count(ep) == sizes[ep]  # a game is never split
        assert (a["slot"] == a["episode"].astype(np.int32)).all()
        assert ((a["cut"] == 1) == (a["episode"] == 1)).all()
        assert (a["held_out"] == (a["episode"] == 3)).all()
    assert eps == sorted(eps)
    assert [g["episode"] for g in m["games"]] == [0, 1, 3, 4]
    assert m["games"][1]["cut"] == 1 and m["games"][1]["cut_cause"] == "label left"
    assert m["left_out_episodes"] == {"no_decision": [2]}
    assert m["left_out"]["no team sheets"] == 2 and m["slot"] == rw.SLOT_MEANING


def test_game_above_max_rows_is_an_error(fake, tmp_path):
    s = write_set(tmp_path / "set", default_games())
    assert run(s, tmp_path / "o", "--max-rows", 4) == 1
    assert not (tmp_path / "o" / "manifest.json").exists()


@pytest.mark.parametrize("what", ["kind", "pending", "seat", "has_decision", "completed", "allowed value", "allowed outside",
                                  "pair", "decision skip", "decision repeat", "format", "rating", "not swapped", "open check"])
def test_each_check_fails_and_writes_nothing(fake, tmp_path, what, capsys):
    s = write_set(tmp_path / "set", default_games())
    fake.BREAK = (what, 0)
    assert run(s, tmp_path / "o") == 1
    assert "episode %d" % fake.BREAK[1] in capsys.readouterr().err
    assert not list((tmp_path / "o").glob("rows-*")) and not (tmp_path / "o" / "manifest.json").exists()


def test_cut_on_the_first_row_only_fails(fake, tmp_path):
    s = write_set(tmp_path / "set", default_games())
    assert run(s, tmp_path / "o") == 0
    a = rw.read_npz(tmp_path / "o" / "rows-00000.npz")
    spec = rw.array_spec(fake)
    assert rw.first_fault(rw.faults(a, spec)) is None
    first = int(np.flatnonzero(a["episode"] == 1)[0])
    a["cut"][:] = 0
    a["cut"][first] = 1
    f = rw.first_fault(rw.faults(a, spec))
    assert f == ("cut differs within a game", first + 1)


def test_manifest_keys(fake, tmp_path):
    s = write_set(tmp_path / "set", default_games())
    assert run(s, tmp_path / "o") == 0
    m = json.loads((tmp_path / "o" / "manifest.json").read_text(encoding="utf-8"))
    for k in ("tool", "tool_version", "interface", "spec_hash", "vocab", "ingest", "set", "teams", "arrays", "slot", "files",
              "games", "counts", "left_out", "left_out_episodes", "cut_by_cause"):
        assert k in m
    for part in (m, m["counts"], *m["games"]):
        assert not set(part) & set(FORBIDDEN_KEYS)
    assert m["tool"] == "tools/showdown/rows.py" and m["teams"] == 6
    assert m["counts"]["rows"] == 15 and m["counts"]["games_kept"] == 4 and m["counts"]["games_cut"] == 1
    assert m["counts"]["decisions_by_kind"]["turn"] + m["counts"]["decisions_by_kind"]["replace_end"] + m["counts"]["decisions_by_kind"]["replace_mid"] == 15
    assert m["games"][2]["series"] == 3 and m["games"][3]["end"] == 2
    text = (tmp_path / "o" / "manifest.json").read_text(encoding="utf-8")
    assert str(tmp_path) not in text and text.endswith("}\n")


def test_out_refusals(fake, tmp_path):
    s = write_set(tmp_path / "set", default_games())
    repo = tmp_path / "repo"
    (repo / ".git").mkdir(parents=True)
    with pytest.raises(SystemExit):
        run(s, repo / "out")
    assert run(s, tmp_path / "o") == 0
    with pytest.raises(SystemExit):
        run(s, tmp_path / "o")
    keep = tmp_path / "o" / "other.txt"
    keep.write_text("x", encoding="utf-8")
    assert run(s, tmp_path / "o", "--replace") == 0
    assert keep.exists()


def test_writer_fixed_date_and_format(fake, tmp_path):
    arrays = {"b": np.arange(6, dtype=">i4").reshape(2, 3), "a": np.ones((2, 2), dtype=np.float32)}
    rw.write_npz(tmp_path / "x.npz", arrays)
    with zipfile.ZipFile(tmp_path / "x.npz") as z:
        infos = z.infolist()
        assert [i.filename for i in infos] == ["a.npy", "b.npy"]
        for i in infos:
            assert i.date_time == rw.FIXED_DATE and i.compress_type == zipfile.ZIP_DEFLATED
            assert z.read(i)[6:8] == b"\x01\x00"
    back = rw.read_npz(tmp_path / "x.npz")
    assert back["b"].dtype == np.dtype("<i4") and back["b"].tolist() == [[0, 1, 2], [3, 4, 5]]
    assert not (tmp_path / "x.npz.part").exists()


def test_max_seconds_stops(fake, tmp_path, capsys):
    s = write_set(tmp_path / "set", default_games())
    assert run(s, tmp_path / "o", "--max-seconds", 1e-9) == 2
    assert "stopped" in capsys.readouterr().out
    assert not (tmp_path / "o" / "manifest.json").exists()


# --------------------------------------------------------------------------------------------- the real wheel

def tool_path():
    exe = ROOT / "target" / "release" / ("doubles_replay_check.exe" if os.name == "nt" else "doubles_replay_check")
    return exe if exe.exists() else None


def real_set(folder, games=6):
    """A tiny set of engine games written by the bench tool, or None (and the reason)."""
    tool = tool_path()
    if tool is None:
        return None, "the bench tool doubles_replay_check is not built"
    try:
        import champions_gym  # noqa: F401
    except ImportError:
        return None, "the champions_gym wheel is not on the path"
    teams = ROOT / "python" / "champions_gym" / "data" / "teams_doubles.json"
    r = subprocess.run([str(tool), "--games", str(games), "--teams", str(teams), "--hp", "public", "--write-set", str(folder)],
                       capture_output=True, text=True, timeout=300)
    if not (Path(folder) / "games.jsonl").exists():
        return None, "the bench tool wrote no set (exit %d)" % r.returncode
    return Path(folder), ""


def test_real_wheel(tmp_path):
    s, why = real_set(tmp_path / "set")
    if s is None:
        pytest.skip(why)
    saved = sys.modules.get("champions_gym")
    if getattr(saved, "DoublesReplays", None) in (None, FakeReplays):
        pytest.skip("the champions_gym wheel is not the real one")
    assert run(s, tmp_path / "a", "--threads", 2) == 0
    assert run(s, tmp_path / "b", "--chunk", 2) == 0
    assert folder_bytes(tmp_path / "a") == folder_bytes(tmp_path / "b")
