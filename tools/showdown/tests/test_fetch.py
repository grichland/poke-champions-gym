"""fetch.py against a fake replay site: no network."""

import json
import subprocess
import urllib.parse

import pytest

import fetch

FMT = "gen9testdoubles"
PAGE = 3


class FakeSite:
    """Search pages of PAGE rows, newest first, below `before`; replay JSON by id. Counts calls."""

    def __init__(self, n=7, fail_replays=(), missing=(), down=False, page=PAGE, junk=False, fmt=FMT):
        self.fmt, self.junk = fmt, junk
        self.rows = [{"id": "%s-88888880%02d" % (fmt, i), "uploadtime": 1000 + 10 * i, "format": fmt,
                      "players": ["ZZPLAYERA%d" % i, "ZZPLAYERB%d" % i], "rating": 0, "private": 0,
                      "password": None} for i in range(n)]
        self.rows.sort(key=lambda r: -r["uploadtime"])
        self.fail_replays = set(fail_replays)
        self.missing = set(missing)
        self.down = down
        self.page = page
        self.searches, self.replays, self.calls = [], [], 0

    def __call__(self, url, timeout):
        self.calls += 1
        if self.down:
            raise OSError("down")
        u = urllib.parse.urlparse(url)
        assert u.scheme == "https" and u.netloc == "replay.pokemonshowdown.com"
        if u.path == "/search.json":
            q = urllib.parse.parse_qs(u.query)
            assert q["format"] == [self.fmt]
            before = int(q["before"][0]) if "before" in q else None
            self.searches.append(before)
            page = [r for r in self.rows if before is None or r["uploadtime"] < before][:self.page]
            return json.dumps(page).encode()
        rid = u.path[1:-len(".json")]
        self.replays.append(rid)
        if rid in self.missing:
            raise fetch.NotFound()
        if rid in self.fail_replays:
            raise OSError("flaky")
        if self.junk:
            return b"<html>busy</html>"
        return json.dumps({"id": rid, "log": "|j|ZZPLAYER\n|win|ZZPLAYER", "players": ["ZZPLAYER", "x"]}).encode()


class Clock:
    def __init__(self):
        self.t = 0.0
        self.sleeps = []

    def sleep(self, s):
        self.sleeps.append(s)
        self.t += s

    def now(self):
        return self.t


def go(site, out, clock=None, formats=(FMT,), **kw):
    clock = clock or Clock()
    kw.setdefault("max_new", 100)
    return fetch.run(list(formats), out, opener=site, sleep=clock.sleep, clock=clock.now, wall=clock.now, **kw)


class TwoSites:
    """Routes requests to one fake site per format."""

    def __init__(self, *sites):
        self.sites = {s.fmt: s for s in sites}

    def __call__(self, url, timeout):
        u = urllib.parse.urlparse(url)
        if u.path == "/search.json":
            fmt = urllib.parse.parse_qs(u.query)["format"][0]
        else:
            fmt = u.path[1:].split("-")[0]
        return self.sites[fmt](url, timeout)


def files(out):
    return sorted(p.stem for p in (out / FMT).glob("*.json"))


def test_pages_backwards_with_before(tmp_path):
    site = FakeSite(7)
    assert go(site, tmp_path / "o") == 0
    assert files(tmp_path / "o") == sorted(r["id"] for r in site.rows)
    # pages of 3 rows: the next `before` is the upload time of the last row of a page; an empty page ends
    assert site.searches == [None, site.rows[2]["uploadtime"], site.rows[5]["uploadtime"],
                             site.rows[6]["uploadtime"]]
    index = json.loads((tmp_path / "o" / (FMT + "_index.json")).read_text(encoding="utf-8"))
    assert [r["id"] for r in index] == [r["id"] for r in site.rows]


def test_window(tmp_path):
    site = FakeSite(10)
    times = sorted(r["uploadtime"] for r in site.rows)
    assert go(site, tmp_path / "o", before=times[7], until=times[3]) == 0
    want = sorted(r["id"] for r in site.rows if times[3] <= r["uploadtime"] < times[7])
    assert files(tmp_path / "o") == want
    assert site.searches[0] == times[7]


def test_resume_and_merge(tmp_path):
    out = tmp_path / "o"
    site = FakeSite(7)
    assert go(site, out, max_new=3) == 0
    assert len(files(out)) == 3
    # an index row the site no longer lists is kept by the merge
    idx = out / (FMT + "_index.json")
    rows = json.loads(idx.read_text(encoding="utf-8"))
    rows.append({"id": FMT + "-8888888999", "uploadtime": 1, "players": ["a", "b"]})
    idx.write_text(json.dumps(rows), encoding="utf-8")
    site2 = FakeSite(7)
    assert go(site2, out) == 0
    assert files(out) == sorted(r["id"] for r in site2.rows)
    assert len(site2.replays) == 4  # the three on disk are not fetched again
    merged = json.loads(idx.read_text(encoding="utf-8"))
    assert len(merged) == 8 and merged[-1]["id"] == FMT + "-8888888999"
    log = [json.loads(x) for x in (out / "fetch-log.jsonl").read_text(encoding="utf-8").splitlines()]
    last = [x for x in log if x["event"] == "format"][-1]
    assert last["new"] == 4 and last["known"] == 3 and last["pages"] == 3


def test_failures_retry_then_stop_the_run(tmp_path):
    site = FakeSite(30, fail_replays={"%s-88888880%02d" % (FMT, i) for i in range(30)}, page=50)
    clock = Clock()
    assert go(site, tmp_path / "o", clock=clock) == 1
    # 1 search page, then 20 replays failing 5 tries each
    assert site.calls == 1 + 20 * fetch.TRIES
    backoff = [s for s in clock.sleeps if s >= fetch.FIRST_WAIT]
    assert backoff[:4] == [2.0, 4.0, 8.0, 16.0]
    log = (tmp_path / "o" / "fetch-log.jsonl").read_text(encoding="utf-8")
    assert '"event": "stopped"' in log


def test_not_found_is_one_try_and_counted(tmp_path):
    site = FakeSite(3, missing={"%s-8888888001" % FMT})
    assert go(site, tmp_path / "o") == 0
    assert site.replays.count("%s-8888888001" % FMT) == 1
    assert len(files(tmp_path / "o")) == 2


def test_delay_between_requests(tmp_path):
    clock = Clock()
    site = FakeSite(2)
    assert go(site, tmp_path / "o", clock=clock, delay=0.75) == 0
    assert clock.sleeps and all(abs(s - 0.75) < 1e-9 for s in clock.sleeps)
    with pytest.raises(ValueError):
        fetch.Client(site, delay=0.4)
    with pytest.raises(SystemExit):
        fetch.main(["--format", FMT, "--out", str(tmp_path / "x"), "--max-new", "1", "--delay", "0.4"])


def test_dry_run_saves_the_index_only(tmp_path, capsys):
    site = FakeSite(5)
    out = tmp_path / "o"
    assert go(site, out, dry_run=True, max_new=2) == 0
    assert site.replays == []
    assert not (out / FMT).exists()
    assert sorted(p.name for p in out.iterdir()) == sorted([FMT + "_index.json", "fetch-log.jsonl"])
    index = json.loads((out / (FMT + "_index.json")).read_text(encoding="utf-8"))
    assert [r["id"] for r in index] == [r["id"] for r in site.rows[:3]]
    rec = [json.loads(x) for x in capsys.readouterr().out.splitlines()]
    assert [x for x in rec if x["event"] == "format"][0]["new"] == 2
    # a later dry run merges into the same index
    assert go(FakeSite(5), out, dry_run=True, max_new=100) == 0
    index = json.loads((out / (FMT + "_index.json")).read_text(encoding="utf-8"))
    assert len(index) == 5


def test_max_new_counts_all_formats(tmp_path):
    other = "gen9othertestdoubles"
    a, b = FakeSite(4), FakeSite(4, fmt=other)
    out = tmp_path / "o"
    assert go(TwoSites(a, b), out, formats=(FMT, other), max_new=6) == 0
    assert len(list((out / FMT).glob("*.json"))) == 4
    assert len(list((out / other).glob("*.json"))) == 2
    assert go(TwoSites(FakeSite(4), FakeSite(4, fmt=other)), out, formats=(FMT, other), max_new=1) == 0
    assert len(list((out / other).glob("*.json"))) == 3
    # once the run has its new replays, later formats are not read
    c = FakeSite(4, fmt=other)
    assert go(TwoSites(FakeSite(6), c), out, formats=(FMT, other), max_new=2) == 0
    assert c.calls == 0


def test_unusable_answers_stop_the_run(tmp_path):
    site = FakeSite(30, junk=True, page=50)
    assert go(site, tmp_path / "o") == 1
    # 1 search page, then 20 replay answers that are not the replay asked for (each one try)
    assert site.calls == 1 + fetch.MAX_FAILURES_IN_A_ROW
    assert not list((tmp_path / "o" / FMT).glob("*.json"))
    log = (tmp_path / "o" / "fetch-log.jsonl").read_text(encoding="utf-8")
    assert '"event": "stopped"' in log


def test_an_error_names_no_replay_file(tmp_path, capsys, monkeypatch):
    def broken(*a, **kw):
        raise OSError(28, "No space left on device", str(tmp_path / FMT / (FMT + "-8888888001.json.part")))

    monkeypatch.setattr(fetch, "run", broken)
    assert fetch.main(["--format", FMT, "--out", str(tmp_path / "o"), "--max-new", "1"]) == 2
    text = capsys.readouterr()
    assert "8888888" not in text.out + text.err and "No space left on device" in text.err


def test_output_holds_no_id_or_name(tmp_path, capsys):
    site = FakeSite(5, missing={"%s-8888888002" % FMT})
    assert go(site, tmp_path / "o") == 0
    text = capsys.readouterr().out + (tmp_path / "o" / "fetch-log.jsonl").read_text(encoding="utf-8")
    assert "8888888" not in text and "ZZPLAYER" not in text


def test_out_must_be_ignored_inside_a_work_tree(tmp_path):
    repo = tmp_path / "repo"
    repo.mkdir()
    subprocess.run(["git", "init", "-q", str(repo)], check=True)
    (repo / ".gitignore").write_text("raw/\n", encoding="utf-8")
    with pytest.raises(SystemExit):
        go(FakeSite(2), repo / "tracked")
    assert not (repo / "tracked").exists()
    assert go(FakeSite(2), repo / "raw" / "replays") == 0


def test_user_agent_is_generic(monkeypatch):
    seen = {}

    class Resp:
        def __enter__(self):
            return self

        def __exit__(self, *a):
            return False

        def read(self):
            return b"[]"

    def fake_urlopen(req, timeout):
        seen["ua"] = req.get_header("User-agent")
        seen["url"] = req.full_url
        return Resp()

    monkeypatch.setattr(fetch.urllib.request, "urlopen", fake_urlopen)
    assert fetch.default_opener("https://replay.pokemonshowdown.com/search.json?format=x", 5) == b"[]"
    assert seen["ua"] == "champions-gym-replays"


def test_time_arguments():
    assert fetch.parse_time("1700000000") == 1700000000
    assert fetch.parse_time("1970-01-02T00:00:00") == 86400
