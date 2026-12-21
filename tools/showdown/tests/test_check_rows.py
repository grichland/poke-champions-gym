"""check_rows.py on the fake champions_gym of test_rows.py: a good folder passes, and each of the eight counts is
triggered by a broken made-up folder; --max-seconds and --turns."""

import json
import shutil
from pathlib import Path

import pytest

np = pytest.importorskip("numpy")

import made_up  # noqa: F401,E402  (puts the tools folder on the path)
import check_rows as cr  # noqa: E402
import rows as rw  # noqa: E402
from test_rows import default_games, fake, made_up_game, run, write_set  # noqa: E402,F401


def check(set_dir, *folders, extra=()):
    args = ["--set", str(set_dir)]
    for f in folders:
        args += ["--rows", str(f)]
    return cr.main(args + [str(x) for x in extra])


def counts_of(out: str) -> dict:
    c = {}
    for line in out.splitlines():
        for i, name in enumerate(cr.COUNTS, 1):
            if line.startswith("%d. %s: " % (i, name)):
                c[name] = int(line.split(": ", 1)[1].split()[0])
    return c


def made(tmp_path, games=None):
    s = write_set(tmp_path / "set", games or default_games())
    assert run(s, tmp_path / "a") == 0
    assert run(s, tmp_path / "b", "--chunk", 1) == 0
    return s, tmp_path / "a", tmp_path / "b"


def rewrite(folder: Path, change) -> None:
    p = folder / "rows-00000.npz"
    a = rw.read_npz(p)
    change(a)
    rw.write_npz(p, a)


def test_good_folders_pass(fake, tmp_path, capsys):
    s, a, b = made(tmp_path)
    assert check(s, a, b, extra=["--ratings"]) == 0
    out = capsys.readouterr().out
    assert set(counts_of(out).values()) == {0} and len(counts_of(out)) == 8
    assert "PASS" in out and "1200 to 1399" in out


def broken(tmp_path, capsys, how, games=None, second=True):
    s, a, b = made(tmp_path, games)
    how(s, a, b)
    code = check(s, a, *( [b] if second else []))
    return code, counts_of(capsys.readouterr().out)


def test_count_1_same_set_twice(fake, tmp_path, capsys):
    code, c = broken(tmp_path, capsys, lambda s, a, b: rewrite(b, lambda x: x["rows"].__setitem__((0, 0, 0), 0.5)))
    assert code == 1 and c["same set twice"] == 1 and c["environment equals files"] == 0


def test_count_2_environment_equals_files(fake, tmp_path, capsys):
    code, c = broken(tmp_path, capsys, lambda s, a, b: rewrite(a, lambda x: x["actions"].__setitem__(3, 9.0)), second=False)
    assert code == 1 and c["environment equals files"] == 1


def test_count_2_slot_not_rewritten(fake, tmp_path, capsys):
    def how(s, a, b):
        rewrite(a, lambda x: x.__setitem__("slot", np.zeros_like(x["slot"])))
    code, c = broken(tmp_path, capsys, how, second=False)
    assert code == 1 and c["environment equals files"] > 0


def test_count_3_open_check(fake, tmp_path, capsys):
    code, c = broken(tmp_path, capsys, lambda s, a, b: rewrite(a, lambda x: x["rows"].__setitem__((2, 0, 0), np.nan)), second=False)
    assert code == 1 and c["open check"] == 1


def test_count_4_row_checks(fake, tmp_path, capsys):
    def skip(x):
        x["decision"][2] += 1
    code, c = broken(tmp_path, capsys, lambda s, a, b: rewrite(a, skip), second=False)
    assert code == 1 and c["row checks"] >= 1


def test_count_4_cut_on_the_first_row_only(fake, tmp_path, capsys):
    def first_only(x):
        rows = np.flatnonzero(x["episode"] == 1)
        x["cut"][rows[1:]] = 0
    code, c = broken(tmp_path, capsys, lambda s, a, b: rewrite(a, first_only), second=False)
    assert code == 1 and c["row checks"] == 2


def test_count_5_manifest(fake, tmp_path, capsys):
    def how(s, a, b):
        m = json.loads((a / "manifest.json").read_text(encoding="utf-8"))
        m["counts"]["rows"] += 1
        m["games"][0]["row_start"] = 1
        (a / "manifest.json").write_text(json.dumps(m), encoding="utf-8")
    code, c = broken(tmp_path, capsys, how, second=False)
    assert code == 1 and c["manifest equals files"] == 2


def test_count_6_forbidden(fake, tmp_path, capsys):
    def how(s, a, b):
        m = json.loads((a / "manifest.json").read_text(encoding="utf-8"))
        m["date"] = "x"
        m["games"][0]["rating"] = 1
        (a / "manifest.json").write_text(json.dumps(m), encoding="utf-8")
    code, c = broken(tmp_path, capsys, how, second=False)
    assert code == 1 and c["forbidden words"] == 2


def test_count_7_held_out(fake, tmp_path, capsys):
    games = default_games()
    games[3] = made_up_game([0, 0, 1, 1], teams=(0, 5), winner=1, held_out=1, series=3)
    games.append(made_up_game([0, 1], teams=(6 - 6, 2), series=3))
    code, c = broken(tmp_path, capsys, lambda s, a, b: None, games=games, second=False)
    assert code == 1 and c["held out"] == 2


def test_count_8_game_labels(fake, tmp_path, capsys):
    def how(s, a, b):
        rewrite(a, lambda x: x["rating"].__setitem__(np.flatnonzero(x["episode"] == 0), 7))
    code, c = broken(tmp_path, capsys, how, second=False)
    assert code == 1 and c["game labels"] == 5


def test_count_8_forfeit_is_an_explicit_forfeit_only(fake, tmp_path, capsys):
    def how(s, a, b):
        rewrite(a, lambda x: x["forfeit"].__setitem__(np.flatnonzero(x["episode"] == 4), 1))
    code, c = broken(tmp_path, capsys, how, second=False)
    assert code == 1 and c["game labels"] == 3


def test_max_seconds_stops(fake, tmp_path, capsys):
    s, a, _ = made(tmp_path)
    assert check(s, a, extra=["--max-seconds", 1e-9]) == 2
    assert "stopped" in capsys.readouterr().out


def test_turns_too_few_and_a_verdict(fake, tmp_path, capsys):
    s, a, _ = made(tmp_path)
    assert check(s, a, extra=["--turns", 4]) == 0
    out = capsys.readouterr().out
    assert "too few tested turns" in out and "no verdict" in out and "proposed" in out
    assert check(s, a, extra=["--turns", 4, "--min-tested", 1]) == 0
    out = capsys.readouterr().out
    assert "verdict:" in out and "no verdict" not in out


def test_cuts_lists_the_cut_games_only(fake, tmp_path, capsys):
    from test_rows import FakeReplays

    class WithPlaces(FakeReplays):
        def cut_places(self):
            return [(2 + e, 4 + e, None, "label left") if "|cut" in self.recs[e]["lines"] else None for e in self.eps]

    games = default_games()
    games[3] = made_up_game([0, 1, 0], teams=(4, 5), winner=1, cut=True)
    s, a, _ = made(tmp_path, games)
    capsys.readouterr()
    fake.DoublesReplays = WithPlaces
    assert check(s, a, extra=["--cuts"]) == 0
    out = capsys.readouterr().out.splitlines()
    assert out == ["cut games 2", "cut: index 1, step 3, kind none, turn 5, cause label left",
                   "cut: index 3, step 5, kind none, turn 7, cause label left"]
