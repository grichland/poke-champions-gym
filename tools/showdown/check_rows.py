"""Checks row files against their clean set (docs/doubles-interface.md section 5.6, third check), and with
--turns runs the one-turn check (the second).

usage: python tools/showdown/check_rows.py --set SET_DIR --rows DIR [--rows DIR2] [--ratings] [--turns SAMPLES]
       [--stop-overall X] [--stop-turn1 X] [--stop-reading X] [--min-tested N] [--threads N] [--max-seconds S]
       [--cuts]

Eight counts, each must be 0:

1. same set twice: with two --rows folders, files whose SHA-256 differ, manifests that differ, names in one only;
2. the environment equals the files: `DoublesReplays` stepped to the end, every row it gives against the row
   at the same game and decision in the files (every array, floats by bit pattern); rows missing, extra,
   different;
3. `doubles_open_check` on each file: failing files;
4. the row checks of rows.py, re-derived from the arrays: failing rows;
5. the manifest equals the files: rows, games and SHA-256 per file, each game's entry, the counts;
6. a forbidden word as a key of the manifest, a game entry or the counts, or as a word of a file name;
7. held out: teams in both a held-out and another game, series with games on both sides;
8. the game-level labels against the set's own records: differing rows.

--ratings prints the sides of the games in the files by rating band, to the console only. --turns prints the
one-turn check's rates by turn and by cause; the stop numbers are proposed, and under --min-tested tested turns
there is no verdict. --max-seconds stops between files or between chunks of 64 games: the finished counts and
"stopped" are printed and the exit is 2, not a pass. Exit 1 when a count is not 0.

--cuts lists, instead of the counts, every cut game of the first --rows folder's manifest, read again to its cut:
its index in the set, the first step dropped, the kind (the line kind or the builder's error class, "none" for
other causes), the turn and the cause word; nothing else.

Standard library and numpy; it needs the champions_gym wheel of this repository.
"""

import argparse
import json
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from common import run_guarded, sha256_file  # noqa: E402
import rows as rw  # noqa: E402

COUNTS = ("same set twice", "environment equals files", "open check", "row checks", "manifest equals files",
          "forbidden words", "held out", "game labels")
TURN_CHUNK = 64
ENV_CHUNK = 512
READING = ("kind", "faint", "condition", "field")
BANDS = ((0, 999, "0 to 999"), (1000, 1199, "1000 to 1199"), (1200, 1399, "1200 to 1399"), (1400, 10**9, "1400 and up"))


class Stopped(Exception):
    pass


def files_of(folder: Path) -> list:
    return sorted(p.name for p in folder.glob("rows-*.npz"))


def load_manifest(folder: Path) -> dict:
    with open(folder / "manifest.json", encoding="utf-8") as f:
        return json.load(f)


# --------------------------------------------------------------------------------------------- 1

def same_twice(a: Path, b: Path) -> dict:
    fa, fb = set(files_of(a)), set(files_of(b))
    out = {"names in one only": len(fa ^ fb), "files different": 0, "manifests different": 0}
    for n in sorted(fa & fb):
        out["files different"] += sha256_file(a / n) != sha256_file(b / n)
    ma, mb = a / "manifest.json", b / "manifest.json"
    if ma.exists() != mb.exists():
        out["names in one only"] += 1
    elif ma.exists():
        out["manifests different"] = int(ma.read_bytes() != mb.read_bytes())
    return out


# --------------------------------------------------------------------------------------------- 2

def env_rows(cg, set_dir, games, threads, spec, file_arrays, index, diff, seen):
    """Steps one environment over `games` and compares every row with the files: `index` maps (episode,
    decision) to (file, row). Returns the environment's report and the extra rows."""
    np = rw.np_module()
    rep = cg.DoublesReplays(str(set_dir), games=games, threads=threads)
    n = rep.games
    eps = np.asarray(rep.episodes, dtype=np.uint64)
    held = np.asarray(rep.held_out, dtype=np.uint8)
    obs = lab = None
    extra = 0
    names_obs, names_lab = list(cg.DoublesOpenObs._fields), list(cg.ReplayLabels._fields)
    rows_of = {}
    while n:
        _, kind = rep.pending()
        live = np.flatnonzero(np.asarray(kind) != 255)
        if live.size == 0:
            break
        obs = rep.observe_open(out=obs)
        lab = rep.labels(out=lab)
        got = {k: np.asarray(x)[live] for k, x in zip(names_obs, obs)}
        got.update({k: np.asarray(x)[live] for k, x in zip(names_lab, lab)})
        got["held_out"] = held[live]
        got["slot"] = eps[live].astype(np.int32)
        by_file = {}
        for i, g in enumerate(live):
            key = (int(eps[g]), int(got["decision"][i]))
            where = index.get(key)
            if where is None:
                extra += 1
                continue
            seen.add(key)
            rows_of.setdefault(int(g), []).append(where)
            by_file.setdefault(where[0], ([], []))
            by_file[where[0]][0].append(i)
            by_file[where[0]][1].append(where[1])
        for f, (ii, rr) in by_file.items():
            fa = file_arrays[f]
            for k, x in got.items():
                mine = np.ascontiguousarray(x[ii]).view(np.uint8).reshape(len(ii), -1)
                theirs = np.ascontiguousarray(fa[k][rr]).view(np.uint8).reshape(len(rr), -1)
                c = len(ii) if mine.shape != theirs.shape else int((mine != theirs).any(axis=1).sum())
                if c:
                    diff[k] = diff.get(k, 0) + c
        rep.step()
    cut = np.asarray(rep.results().cut)
    for g, wh in rows_of.items():
        for f, r in wh:
            if int(file_arrays[f]["cut"][r]) != int(cut[g]):
                diff["cut"] = diff.get("cut", 0) + 1
    return rep.report(), extra


# --------------------------------------------------------------------------------------------- 5

def recount(arrays: list, spec: dict) -> dict:
    """The manifest's counts the files show by themselves, game entries from the rows."""
    np = rw.np_module()
    if arrays:
        a = {k: np.concatenate([x[k] for x in arrays]) for k in spec}
    else:
        a = {k: np.zeros((0,) + s, dtype=d) for k, (s, d) in spec.items()}
    starts, gid = rw._starts(a["episode"])
    ng = len(starts)

    def any_game(x):
        out = np.zeros(ng, dtype=bool)
        np.logical_or.at(out, gid, x)
        return out

    games = []
    for i, s in enumerate(starts):
        games.append({"held_out": int(a["held_out"][s]), "cut": int(a["cut"][s]), "forfeit": int(a["forfeit"][s]),
                      "completed": [int(x) for x in a["completed"][s]]})
    c = rw.counts_from_arrays(a, games)
    c["no_winner_games"] = int(any_game(a["outcome"] == 0).sum())
    return c


def manifest_diffs(folder: Path, m: dict, arrays: list, names: list, spec: dict, report: dict) -> dict:
    np = rw.np_module()
    d = {}

    def bad(k, n=1):
        d[k] = d.get(k, 0) + n

    files = m.get("files") or []
    if [f.get("name") for f in files] != names:
        bad("file list")
    for i, f in enumerate(files):
        if i >= len(arrays):
            break
        a = arrays[i]
        if f.get("rows") != len(a["episode"]):
            bad("file rows")
        if f.get("games") != len(np.unique(a["episode"])):
            bad("file games")
        if f.get("sha256") != sha256_file(folder / names[i]):
            bad("file sha256")
    games = m.get("games") or []
    seen = {}
    for fi, a in enumerate(arrays):
        starts, gid = rw._starts(a["episode"])
        ends = list(starts[1:]) + [len(a["episode"])]
        for s, e in zip(starts, ends):
            seen[int(a["episode"][s])] = (fi, int(s), int(e - s), a, int(s))
    if [g.get("episode") for g in games] != sorted(seen):
        bad("game list")
    for g in games:
        x = seen.get(g.get("episode"))
        if x is None:
            continue
        fi, start, n, a, r = x
        seat = int(a["seat"][r])
        comp = [int(v) for v in a["completed"][r]]
        team = [int(v) for v in a["team"][r]]
        want = {"file": fi, "row_start": start, "decisions": n, "cut": int(a["cut"][r]), "held_out": int(a["held_out"][r]),
                "forfeit": int(a["forfeit"][r]), "format": int(a["format"][r]), "series_game": int(a["series_game"][r]),
                "completed": comp if seat == 0 else comp[::-1], "teams": team if seat == 0 else team[::-1]}
        for k, v in want.items():
            if g.get(k) != v:
                bad("game " + k)
        if (g.get("cut_cause") is None) != (want["cut"] == 0):
            bad("game cut_cause")
    c = m.get("counts") or {}
    got = recount(arrays, spec)
    for k, v in got.items():
        mv = c.get(k)
        if isinstance(v, dict):
            mv = {kk: (mv or {}).get(kk) for kk in v}
        if mv != v:
            bad("counts " + k)
    from_report = {"widened": report.get("widened", 0), "games_read": report.get("games_read", 0),
                   "last_step_failures": report.get("last_step_failures", 0), "last_turn_empty_games": report.get("last_turn_empty", 0),
                   "last_decision_unplayed_games": report.get("last_unplayed", 0),
                   "forfeit_no_action_games": report.get("forfeit_no_action", 0), "winner_differs_games": report.get("winner_differs", 0)}
    for k, v in from_report.items():
        mv = (c.get("label_classes") or {}).get(k) if k == "widened" else c.get(k)
        if mv != v:
            bad("counts " + k + " (environment)")
    lo = {k: sorted(v) for k, v in (report.get("left_out") or {}).items()}
    if (m.get("left_out_episodes") or {}) != lo:
        bad("left out (environment)")
    if (m.get("cut_by_cause") or {}) != (report.get("cut") or {}):
        bad("cut by cause (environment)")
    return d


# --------------------------------------------------------------------------------------------- 6

def forbidden(m: dict, names: list) -> int:
    n = 0
    for part in (m, (m.get("counts") or {})):
        n += sum(1 for k in part if k in rw.FORBIDDEN)
    for g in m.get("games") or []:
        n += sum(1 for k in g if k in rw.FORBIDDEN)
    import re

    for name in names + ["manifest.json"]:
        n += sum(1 for w in re.split(r"[^a-z0-9]+", name.lower()) if w in rw.FORBIDDEN)
    return n


# --------------------------------------------------------------------------------------------- 7, 8

def held_out_straddle(arrays: list, m: dict) -> dict:
    np = rw.np_module()
    held, train = set(), set()
    for a in arrays:
        h = a["held_out"].astype(bool)
        held.update(int(x) for x in np.unique(a["team"][h]))
        train.update(int(x) for x in np.unique(a["team"][~h]))
    sides = {}
    for g in m.get("games") or []:
        s = g.get("series", -1)
        if s is not None and s != -1:
            sides.setdefault(s, set()).add(int(g.get("held_out", 0)))
    return {"teams": len(held & train), "series": sum(1 for v in sides.values() if len(v) > 1)}


def game_label_diffs(arrays: list, records: list) -> dict:
    np = rw.np_module()
    d = {}
    for a in arrays:
        ep = a["episode"].astype(np.int64)
        seat = a["seat"].astype(np.int64)
        n = len(ep)
        want = {k: np.zeros(n, dtype=np.int64) for k in ("outcome", "forfeit", "rating", "format", "series_game", "held_out")}
        team = np.zeros((n, 2), dtype=np.int64)
        for i in range(n):
            r = records[ep[i]]
            s = seat[i]
            w = r["winner"]
            want["outcome"][i] = 1 if w == s else (0 if w == -1 else -1)
            want["forfeit"][i] = int(r["end"] == 1)
            x = r["rating"][s]
            want["rating"][i] = x if 0 <= x <= 32767 else -1
            want["format"][i] = r["format"]
            want["series_game"][i] = r["series_game"]
            want["held_out"][i] = int(bool(r["held_out"]))
            team[i] = (r["teams"][s], r["teams"][1 - s])
        for k, v in want.items():
            c = int((a[k].astype(np.int64) != v).sum())
            if c:
                d[k] = d.get(k, 0) + c
        c = int((a["team"].astype(np.int64) != team).any(axis=1).sum())
        if c:
            d["team"] = d.get("team", 0) + c
    return d


# --------------------------------------------------------------------------------------------- turns

def bucket(t: int) -> str:
    return "10+" if t >= 10 else str(max(t, 1))


def turn_tables(cg, set_dir, records, samples, threads, t0, max_seconds) -> tuple:
    """The one-turn check over the whole set, chunk by chunk; (tables, stopped)."""
    np = rw.np_module()
    by_turn, skipped, causes, cause_turn, first_fail, by_format = {}, {}, {}, {}, {}, {}
    hp_none = 0
    names = None
    stopped = False
    for c0 in range(0, len(records), TURN_CHUNK):
        if max_seconds > 0 and time.perf_counter() - t0 >= max_seconds:
            stopped = True
            break
        rep = cg.DoublesReplays(str(set_dir), games=list(range(c0, min(len(records), c0 + TURN_CHUNK))), threads=threads)
        t = rep.turn_check(samples, 0)
        names = t["outcomes"]
        ep, turn, out, hp = (np.asarray(t[k]) for k in ("episode", "turn", "outcome", "hp_no_interval"))
        hp_none += int(hp.sum())
        failed_games = {}
        for i in range(len(out)):
            w = names[int(out[i])]
            b = bucket(int(turn[i]))
            fmt = int(records[int(ep[i])]["format"])
            if w.startswith("skip_"):
                skipped[w] = skipped.get(w, 0) + 1
                continue
            row = by_turn.setdefault(b, [0, 0])
            frow = by_format.setdefault(fmt, [0, 0, 0])
            row[0] += 1
            frow[0] += 1
            if w == "inside":
                row[1] += 1
                frow[1] += 1
            else:
                causes[w] = causes.get(w, 0) + 1
                cause_turn.setdefault(w, {}).setdefault(b, 0)
                cause_turn[w][b] += 1
                failed_games.setdefault(int(ep[i]), w)
        for e, w in failed_games.items():
            first_fail[w] = first_fail.get(w, 0) + 1
            by_format.setdefault(int(records[e]["format"]), [0, 0, 0])[2] += 1
    return {"by_turn": by_turn, "skipped": skipped, "causes": causes, "cause_turn": cause_turn, "first_fail": first_fail,
            "by_format": by_format, "hp_no_interval": hp_none}, stopped


def print_turns(tb: dict, a) -> None:
    keys = [str(i) for i in range(1, 10)] + ["10+"]
    tested = sum(v[0] for v in tb["by_turn"].values())
    inside = sum(v[1] for v in tb["by_turn"].values())
    rate = lambda i, n: (i / n) if n else 0.0  # noqa: E731
    print("one-turn check: tested %d, inside %d, rate %.4f" % (tested, inside, rate(inside, tested)))
    for k in keys:
        v = tb["by_turn"].get(k, [0, 0])
        print("  turn %s: tested %d, inside %d, rate %.4f" % (k, v[0], v[1], rate(v[1], v[0])))
    print("  skipped: %s" % (", ".join("%s %d" % kv for kv in sorted(tb["skipped"].items())) or "none"))
    print("  shown HP with no interval (not compared): %d" % tb["hp_no_interval"])
    print("  failing turns by cause: %s" % (", ".join("%s %d" % kv for kv in sorted(tb["causes"].items())) or "none"))
    for w in sorted(tb["cause_turn"]):
        print("    %s by turn: %s" % (w, ", ".join("%s %d" % (k, tb["cause_turn"][w].get(k, 0)) for k in keys)))
    print("  failing games by the cause of their first failing turn: %s" % (", ".join("%s %d" % kv for kv in sorted(tb["first_fail"].items())) or "none"))
    for f in sorted(tb["by_format"]):
        v = tb["by_format"][f]
        print("  format %d: tested %d, inside %d, rate %.4f, failing games %d" % (f, v[0], v[1], rate(v[1], v[0]), v[2]))
    t1 = tb["by_turn"].get("1", [0, 0])
    reading = sum(tb["causes"].get(w, 0) for w in READING)
    print("  stop numbers (proposed): overall %.2f, turn 1 %.2f, reading causes %.2f, at least %d tested turns" % (
        a.stop_overall, a.stop_turn1, a.stop_reading, a.min_tested))
    if tested < a.min_tested:
        print("  too few tested turns (%d of %d): no verdict" % (tested, a.min_tested))
        return
    held = [rate(inside, tested) >= a.stop_overall, rate(t1[1], t1[0]) >= a.stop_turn1, rate(reading, tested) <= a.stop_reading]
    print("  verdict: overall %s, turn 1 %s, reading causes %s" % tuple("holds" if h else "does not hold" for h in held))


# --------------------------------------------------------------------------------------------- cuts

def cut_lines(cg, set_dir, m: dict, threads: int) -> list:
    """(index in the set, step, kind, turn, cause) of every cut game of manifest `m`, its games read again to
    their end."""
    np = rw.np_module()
    eps = [int(g["episode"]) for g in (m.get("games") or []) if g.get("cut")]
    if not eps:
        return []
    rep = cg.DoublesReplays(str(set_dir), games=eps, threads=threads)
    while rep.games:
        _, kind = rep.pending()
        if (np.asarray(kind) == 255).all():
            break
        rep.step()
    out = []
    for e, p in zip(np.asarray(rep.episodes).tolist(), rep.cut_places()):
        if p is not None:
            step, turn, kind, cause = p
            out.append((int(e), int(step), kind or "none", int(turn), cause))
    return out


def print_cuts(lines: list) -> None:
    print("cut games %d" % len(lines))
    for e, step, kind, turn, cause in lines:
        print("cut: index %d, step %d, kind %s, turn %d, cause %s" % (e, step, kind, turn, cause))


# --------------------------------------------------------------------------------------------- main

def parse(argv):
    p = argparse.ArgumentParser(prog="check_rows.py", description="Checks row files against their clean set.")
    p.add_argument("--set", required=True, dest="set_dir")
    p.add_argument("--rows", required=True, action="append")
    p.add_argument("--ratings", action="store_true")
    p.add_argument("--turns", type=int, default=0)
    p.add_argument("--stop-overall", type=float, default=0.80)
    p.add_argument("--stop-turn1", type=float, default=0.90)
    p.add_argument("--stop-reading", type=float, default=0.03)
    p.add_argument("--min-tested", type=int, default=5000)
    p.add_argument("--threads", type=int, default=1)
    p.add_argument("--max-seconds", type=float, default=0.0)
    p.add_argument("--cuts", action="store_true")
    a = p.parse_args(argv)
    if len(a.rows) > 2:
        p.error("--rows: one or two folders")
    if a.threads < 1:
        p.error("--threads: at least 1")
    return a


def print_counts(c: dict, details: dict) -> None:
    for i, name in enumerate(COUNTS, 1):
        v = c.get(name)
        extra = details.get(name)
        what = "not run" if v is None else str(v)
        if extra:
            what += " (%s)" % ", ".join("%s %d" % kv for kv in sorted(extra.items()))
        print("%d. %s: %s" % (i, name, what))


def main(argv=None) -> int:
    a = parse(argv)
    t0 = time.perf_counter()
    np = rw.np_module()
    cg = rw.load_cg()
    set_dir = Path(a.set_dir)
    folder = Path(a.rows[0])
    records = rw.read_records(set_dir)
    spec = rw.array_spec(cg)
    m = load_manifest(folder)
    if a.cuts:
        print_cuts(cut_lines(cg, set_dir, m, a.threads))
        return 0
    names = files_of(folder)
    counts, details = {}, {}
    if len(a.rows) == 2:
        details[COUNTS[0]] = same_twice(folder, Path(a.rows[1]))
        counts[COUNTS[0]] = sum(details[COUNTS[0]].values())
    else:
        counts[COUNTS[0]] = 0
    stopped = False
    arrays = []
    index = {}
    diff, seen, report = {}, set(), {}
    extra = 0
    open_bad = 0
    row_bad = 0
    try:
        for fi, name in enumerate(names):
            if a.max_seconds > 0 and time.perf_counter() - t0 >= a.max_seconds:
                raise Stopped
            fa = rw.read_npz(folder / name)
            arrays.append(fa)
            try:
                cg.doubles_open_check(cg.DoublesOpenObs(*(fa[k] for k in cg.DoublesOpenObs._fields)))
            except (cg.CGError, KeyError):
                open_bad += 1
            try:
                f = rw.faults(fa, spec)
                row_bad += int(np.any(list(f.values()), axis=0).sum())
            except (KeyError, ValueError, IndexError):
                row_bad += len(fa.get("episode", []))
            for r, (e, d) in enumerate(zip(fa["episode"].tolist(), fa["decision"].tolist())):
                index[(int(e), int(d))] = (fi, r)
            eps = sorted(set(int(x) for x in np.unique(fa["episode"])))
            for c0 in range(0, len(eps), rw_chunk()):
                r, x = env_rows(cg, set_dir, eps[c0:c0 + rw_chunk()], a.threads, spec, arrays, index, diff, seen)
                rw.sum_report(report, r)
                extra += x
        in_files = set(e for e, _ in index)
        rest = [e for e in range(len(records)) if e not in in_files]
        for c0 in range(0, len(rest), rw_chunk()):
            if a.max_seconds > 0 and time.perf_counter() - t0 >= a.max_seconds:
                raise Stopped
            r, x = env_rows(cg, set_dir, rest[c0:c0 + rw_chunk()], a.threads, spec, arrays, index, diff, seen)
            rw.sum_report(report, r)
            extra += x
    except Stopped:
        stopped = True
    if not stopped:
        missing = len(index) - len(seen)
        details[COUNTS[1]] = dict(diff, missing=missing, extra=extra)
        counts[COUNTS[1]] = missing + extra + sum(diff.values())
        counts[COUNTS[2]] = open_bad
        counts[COUNTS[3]] = row_bad
        details[COUNTS[4]] = manifest_diffs(folder, m, arrays, names, spec, report)
        counts[COUNTS[4]] = sum(details[COUNTS[4]].values())
        counts[COUNTS[5]] = forbidden(m, names)
        details[COUNTS[6]] = held_out_straddle(arrays, m)
        counts[COUNTS[6]] = sum(details[COUNTS[6]].values())
        details[COUNTS[7]] = game_label_diffs(arrays, records)
        counts[COUNTS[7]] = sum(details[COUNTS[7]].values())
    else:
        counts[COUNTS[2]] = open_bad
        counts[COUNTS[3]] = row_bad
    print("files %d, rows %d, games %d" % (len(names), sum(len(x["episode"]) for x in arrays), len(set(e for e, _ in index))))
    print_counts(counts, details)
    if a.ratings and not stopped:
        print_ratings(arrays, records)
    if a.turns and not stopped:
        tb, stopped = turn_tables(cg, set_dir, records, a.turns, a.threads, t0, a.max_seconds)
        print_turns(tb, a)
    print("seconds %.1f" % (time.perf_counter() - t0))
    if stopped:
        print("stopped: not a pass")
        return 2
    bad = sum(v for v in counts.values() if v)
    print("PASS" if not bad else "FAIL: %d" % bad)
    return 0 if not bad else 1


def rw_chunk() -> int:
    return ENV_CHUNK


def print_ratings(arrays: list, records: list) -> None:
    np = rw.np_module()
    eps = sorted(set(int(e) for a in arrays for e in np.unique(a["episode"])))
    n = {b[2]: 0 for b in BANDS}
    n["unknown"] = 0
    for e in eps:
        for x in records[e]["rating"]:
            for lo, hi, w in BANDS:
                if lo <= x <= hi:
                    n[w] += 1
                    break
            else:
                n["unknown"] += 1
    print("ratings of the sides of the games in the files: %s" % ", ".join("%s %d" % (k, v) for k, v in n.items()))


if __name__ == "__main__":
    sys.exit(run_guarded(main))
