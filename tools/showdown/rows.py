"""Row files of a clean set: every asked decision of every game held, as the open observation of the seat that
decides and its labels (docs/doubles-interface.md section 5.5).

usage: python tools/showdown/rows.py --set SET_DIR --out OUT_DIR [--threads N] [--chunk G] [--max-rows N]
       [--max-seconds S] [--replace]

Reads the set through `champions_gym.DoublesReplays` (the wheel of this repository), games in set order and
in chunks of --chunk games, and writes `rows-00000.npz`, `rows-00001.npz`, ... (games in episode order, a game
never split, at most --max-rows rows a file) and `manifest.json`. Every file is checked before it is written,
and a failure stops the run naming the game's episode. The same set gives byte-identical files for any
--chunk and --threads on one machine. --out must lie outside every git work tree or be ignored there; it is
refused when it holds row files or a manifest already, unless --replace (which deletes only those). The
console gets counts only, and last the peak working set of the process.

Standard library and numpy.
"""

import argparse
import gzip
import json
import os
import sys
import time
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from common import require_private_dir, run_guarded, sha256_file  # noqa: E402

TOOL = "tools/showdown/rows.py"
TOOL_VERSION = 1
SLOT_MEANING = "index of the game in the set"
FIXED_DATE = (1980, 1, 1, 0, 0, 0)
# words that must not be a key of the manifest, of a game entry or of the counts, nor a word of a file name
FORBIDDEN = ("rating", "name", "id", "replay", "time", "date", "path")
# the game-level arrays after the observation and the labels
GAME_ARRAYS = (("cut", "uint8"), ("held_out", "uint8"))
# arrays equal on every row of a game, and on every row of a seat of a game
PER_GAME = ("cut", "held_out", "format", "series_game")
PER_SEAT = ("team", "completed", "rating", "outcome")


class RowsError(Exception):
    """A check failed: the run stops and writes no more files."""


def np_module():
    import numpy

    return numpy


def load_cg():
    try:
        import champions_gym
    except ImportError:
        raise SystemExit("rows.py needs the champions_gym wheel of this repository (bash tools/build/python-ext.sh, "
                         "then PYTHONPATH=python)") from None
    return champions_gym


def peak_mib() -> float:
    """The peak working set of this process in MiB (Windows), else the peak resident size."""
    if sys.platform == "win32":
        import ctypes
        from ctypes import wintypes

        class Counters(ctypes.Structure):
            _fields_ = [("cb", wintypes.DWORD), ("PageFaultCount", wintypes.DWORD),
                        ("PeakWorkingSetSize", ctypes.c_size_t), ("WorkingSetSize", ctypes.c_size_t),
                        ("QuotaPeakPagedPoolUsage", ctypes.c_size_t), ("QuotaPagedPoolUsage", ctypes.c_size_t),
                        ("QuotaPeakNonPagedPoolUsage", ctypes.c_size_t), ("QuotaNonPagedPoolUsage", ctypes.c_size_t),
                        ("PagefileUsage", ctypes.c_size_t), ("PeakPagefileUsage", ctypes.c_size_t)]

        c = Counters()
        c.cb = ctypes.sizeof(c)
        k32 = ctypes.WinDLL("kernel32", use_last_error=True)
        psapi = ctypes.WinDLL("psapi", use_last_error=True)
        k32.GetCurrentProcess.restype = wintypes.HANDLE
        psapi.GetProcessMemoryInfo.argtypes = [wintypes.HANDLE, ctypes.POINTER(Counters), wintypes.DWORD]
        if not psapi.GetProcessMemoryInfo(k32.GetCurrentProcess(), ctypes.byref(c), c.cb):
            return -1.0
        return c.PeakWorkingSetSize / 2**20
    import resource

    r = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss
    return r / 2**20 if sys.platform == "darwin" else r / 2**10


# --------------------------------------------------------------------------------------------- the set

def read_records(set_dir) -> list:
    """The set's records in set order, without their lines (gzip or plain)."""
    d = Path(set_dir)
    gz, plain = d / "games.jsonl.gz", d / "games.jsonl"
    f = gzip.open(gz, "rt", encoding="utf-8") if gz.exists() else open(plain, encoding="utf-8")
    out = []
    with f:
        for line in f:
            if line.strip():
                r = json.loads(line)
                r.pop("lines", None)
                out.append(r)
    return out


def read_manifest(set_dir) -> dict:
    with open(Path(set_dir) / "manifest.json", encoding="utf-8") as f:
        return json.load(f)


def team_count(set_dir) -> int:
    with open(Path(set_dir) / "teams.json", encoding="utf-8") as f:
        return len(json.load(f))


# --------------------------------------------------------------------------------------------- npz writer

def write_npz(path, arrays: dict) -> None:
    """A deterministic .npz: entries in sorted name order, a fixed date and attributes, deflate level 1, .npy
    format 1.0, C order, little endian, no pickles. Written as `<path>.part`, then renamed."""
    np = np_module()
    path = Path(path)
    part = path.with_name(path.name + ".part")
    with zipfile.ZipFile(part, "w", allowZip64=True) as z:
        for name in sorted(arrays):
            a = np.ascontiguousarray(arrays[name])
            if a.dtype.byteorder == ">":
                a = a.astype(a.dtype.newbyteorder("<"))
            zi = zipfile.ZipInfo(name + ".npy", date_time=FIXED_DATE)
            zi.compress_type = zipfile.ZIP_DEFLATED
            zi.create_system = 3
            zi.external_attr = 0o644 << 16
            try:
                zi.compress_level = 1
            except AttributeError:
                zi._compresslevel = 1
            with z.open(zi, "w", force_zip64=a.nbytes > (1 << 30)) as f:
                np.lib.format.write_array(f, a, version=(1, 0), allow_pickle=False)
    os.replace(part, path)


def read_npz(path) -> dict:
    """Every array of a row file, read."""
    np = np_module()
    with np.load(path, allow_pickle=False) as z:
        return {k: z[k] for k in z.files}


# --------------------------------------------------------------------------------------------- checks

def _starts(episode):
    """Indices where a new game starts (rows sorted by game) and the game number of every row."""
    np = np_module()
    n = len(episode)
    new = np.ones(n, dtype=bool)
    if n:
        new[1:] = episode[1:] != episode[:-1]
    starts = np.flatnonzero(new)
    gid = np.cumsum(new) - 1
    return starts, gid


def faults(a: dict, spec: dict) -> dict:
    """The row checks of the files, re-derived from the arrays alone: fault name to a bool per row (True where
    the row fails). `spec` maps a name to (shape of one row, dtype). Rows are grouped by game (episode) in
    decision order."""
    np = np_module()
    out = {}
    n = len(a["episode"])
    bad = np.zeros(n, dtype=bool)
    shape = {}
    for name, (sh, dt) in spec.items():
        x = a.get(name)
        f = bad.copy()
        if x is None or tuple(x.shape) != (n,) + tuple(sh) or str(x.dtype) != dt:
            f[:] = True
        shape[name] = f
    out["shape or dtype"] = np.any(list(shape.values()), axis=0) if shape else bad.copy()
    if out["shape or dtype"].any() or n == 0:
        return out
    out["kind"] = ~np.isin(a["kind"], (1, 2))
    out["pending"] = a["pending"] != 1
    out["seat"] = a["seat"] > 1
    out["has_decision"] = a["has_decision"] != 1
    out["completed"] = (a["completed"] > 1).any(axis=1)
    la, ra, pm, pair = a["left_allowed"], a["right_allowed"], a["pair_mask"], a["pair"]
    s = la.shape[1]
    f_val = (la > 1).any(axis=1) | (ra > 1).any(axis=1)
    f_mask = np.zeros(n, dtype=bool)
    f_empty = np.zeros(n, dtype=bool)
    f_pair = np.zeros(n, dtype=bool)
    for b in range(0, n, 4096):
        e = min(n, b + 4096)
        m = pm[b:e].astype(bool)
        lb, rb = la[b:e].astype(bool), ra[b:e].astype(bool)
        legal_l, legal_r = m.any(axis=2), m.any(axis=1)
        f_mask[b:e] = (lb & ~legal_l).any(axis=1) | (rb & ~legal_r).any(axis=1)
        f_empty[b:e] = ~(lb[:, :, None] & rb[:, None, :] & m).any(axis=(1, 2))
        one = (lb.sum(axis=1) == 1) & (rb.sum(axis=1) == 1)
        p = pair[b:e].astype(np.int64)
        lo, ro = lb.argmax(axis=1), rb.argmax(axis=1)
        want = np.where(one, lo * s + ro, -1)
        inside = (p >= 0) & (p < s * s)
        on_mask = np.zeros(e - b, dtype=bool)
        on_mask[inside] = m.reshape(e - b, -1)[np.flatnonzero(inside), p[inside]]
        f_pair[b:e] = (p != want) | ((p != -1) & ~on_mask)
    out["allowed not 0 or 1"] = f_val
    out["allowed outside the mask"] = f_mask
    out["no allowed pair"] = f_empty
    out["pair"] = f_pair
    # per game
    starts, gid = _starts(a["episode"])
    pos = np.arange(n) - starts[gid] if n else np.zeros(0, dtype=np.int64)
    out["decision numbers"] = a["decision"] != pos
    for name in PER_GAME:
        x = a[name].reshape(n, -1)
        out["%s differs within a game" % name] = (x != x[starts[gid]]).any(axis=1)
    seat = np.minimum(a["seat"].astype(np.int64), 1)
    key = gid * 2 + seat
    _, first = np.unique(key, return_index=True)
    first_of = np.zeros(int(key.max()) + 1 if n else 0, dtype=np.int64)
    first_of[key[first]] = first
    for name in PER_SEAT:
        x = a[name].reshape(n, -1)
        out["%s differs within a seat" % name] = (x != x[first_of[key]]).any(axis=1)
    swap = np.zeros(n, dtype=bool)
    games = len(starts)
    seat_first = -np.ones((games, 2), dtype=np.int64)
    seat_first[gid[first], seat[first]] = first
    both = (seat_first >= 0).all(axis=1)
    t = a["team"]
    g_bad = np.zeros(games, dtype=bool)
    if both.any():
        t0 = t[seat_first[both, 0]]
        t1 = t[seat_first[both, 1]]
        g_bad[both] = (t0 != t1[:, ::-1]).any(axis=1)
    swap[:] = g_bad[gid]
    out["teams of the two seats not swapped"] = swap
    return out


def first_fault(f: dict):
    """(name, row) of the first failing row, or None."""
    best = None
    for name, x in f.items():
        idx = x.nonzero()[0]
        if len(idx) and (best is None or idx[0] < best[1]):
            best = (name, int(idx[0]))
    return best


# --------------------------------------------------------------------------------------------- one chunk

def array_spec(cg) -> dict:
    """Name to (shape of one row, dtype) of every array in the files, in file order: the open observation's
    arrays and entries, the labels, then cut and held_out."""
    np = np_module()
    spec = {}
    for name, (shape, dtype, *_rest) in cg.doubles_open_spec()["arrays"].items():
        spec[name] = (tuple(shape), dtype)
    lab = cg.new_replay_labels(1)
    for name, x in zip(lab._fields, lab):
        x = np.asarray(x)
        spec[name] = (tuple(x.shape[1:]), str(x.dtype))
    for name, dt in GAME_ARRAYS:
        spec[name] = ((), dt)
    return spec


def sum_report(total: dict, r: dict) -> None:
    """Adds one environment's report into `total` (numbers summed, maps merged)."""
    for k, v in r.items():
        if k in ("version", "fill_rules"):
            total[k] = v
        elif isinstance(v, dict):
            t = total.setdefault(k, {})
            for kk, vv in v.items():
                t[kk] = (t.get(kk) or ([] if isinstance(vv, list) else 0)) + vv
        else:
            total[k] = total.get(k, 0) + v


class Chunk:
    """The rows of a chunk of games, sorted by episode and decision, with what the manifest needs of each game."""

    def __init__(self, arrays, episodes, rows, team_ids, cut, cut_cause, forfeit, report):
        self.arrays, self.episodes, self.rows = arrays, episodes, rows
        self.team_ids, self.cut, self.cut_cause, self.forfeit, self.report = team_ids, cut, cut_cause, forfeit, report


def run_chunk(cg, set_dir, games, threads, spec) -> Chunk:
    """Steps one `DoublesReplays` over `games` to the end and collects the rows of the pending seats."""
    np = np_module()
    rep = cg.DoublesReplays(str(set_dir), games=games, threads=threads)
    n = rep.games
    eps = np.asarray(rep.episodes, dtype=np.uint64).copy()
    held = np.asarray(rep.held_out, dtype=np.uint8).copy()
    obs_names = list(cg.DoublesOpenObs._fields)
    lab_names = list(cg.ReplayLabels._fields)
    blocks = {k: [] for k in obs_names + lab_names}
    who = []
    obs = lab = None
    while n:
        _, kind = rep.pending()
        live = np.flatnonzero(np.asarray(kind) != 255)
        if live.size == 0:
            break
        obs = rep.observe_open(out=obs)
        lab = rep.labels(out=lab)
        sub = cg.DoublesOpenObs(*(np.ascontiguousarray(np.asarray(x)[live]) for x in obs))
        try:
            cg.doubles_open_check(sub)
        except cg.CGError:
            for i, g in enumerate(live):
                try:
                    cg.doubles_open_check(cg.DoublesOpenObs(*(x[i:i + 1] for x in sub)))
                except cg.CGError:
                    raise RowsError("the open observation check failed at episode %d" % int(eps[g])) from None
            raise RowsError("the open observation check failed on a batch")
        for k, x in zip(obs_names, sub):
            blocks[k].append(x)
        for k, x in zip(lab_names, lab):
            blocks[k].append(np.asarray(x)[live].copy())
        who.append(live)
        rep.step()
    res = rep.results()
    cut = np.asarray(res.cut, dtype=np.uint8).copy()
    forfeit = np.asarray(res.forfeit, dtype=np.uint8).copy()
    g_of = np.concatenate(who) if who else np.zeros(0, dtype=np.int64)
    order = np.argsort(eps[g_of], kind="stable")
    arrays = {}
    for k in obs_names + lab_names:
        dt = spec[k][1]
        x = np.concatenate(blocks.pop(k)) if who else np.zeros((0,) + spec[k][0], dtype=dt)
        arrays[k] = x[order]
        del x
    g_sorted = g_of[order]
    arrays["cut"] = cut[g_sorted]
    arrays["held_out"] = held[g_sorted]
    arrays["slot"] = arrays["episode"].astype(np.int32)
    rows = np.bincount(g_of, minlength=n) if n else np.zeros(0, dtype=np.int64)
    g_order = np.argsort(eps, kind="stable")
    causes = rep.cut_causes()
    return Chunk(arrays, eps[g_order], rows[g_order], np.asarray(rep.team_ids())[g_order], cut[g_order],
                 [causes[g] for g in g_order], forfeit[g_order], rep.report())


# --------------------------------------------------------------------------------------------- shards

class Shards:
    """Collects games in episode order and writes a file whenever the next game would pass `max_rows`."""

    def __init__(self, out, max_rows, spec):
        self.out, self.max_rows, self.spec = Path(out), max_rows, spec
        self.pieces, self.rows, self.games = [], 0, 0
        self.files = []

    def add(self, chunk: Chunk, at: int, n: int, g: int) -> tuple:
        """Adds the rows at..at+n of a chunk (one game); returns (file index, row start)."""
        if n > self.max_rows:
            raise RowsError("a game holds %d rows, above --max-rows %d" % (n, self.max_rows))
        if self.rows + n > self.max_rows and self.rows:
            self.flush()
        start = self.rows
        if self.pieces and self.pieces[-1][0] is chunk and self.pieces[-1][2] == at:
            c, a, b = self.pieces[-1]
            self.pieces[-1] = (c, a, b + n)
        else:
            self.pieces.append((chunk, at, at + n))
        self.rows += n
        self.games += 1
        return len(self.files), start

    def flush(self) -> None:
        if not self.rows:
            return
        np = np_module()
        name = "rows-%05d.npz" % len(self.files)
        path = self.out / name
        arrays = {}
        for k in self.spec:
            parts = [c.arrays[k][a:b] for c, a, b in self.pieces]
            arrays[k] = parts[0] if len(parts) == 1 else np.concatenate(parts)
        write_npz(path, arrays)
        del arrays
        self.files.append({"name": name, "rows": self.rows, "games": self.games, "sha256": sha256_file(path)})
        self.pieces, self.rows, self.games = [], 0, 0


# --------------------------------------------------------------------------------------------- counts

def counts_from_arrays(a: dict, games: list) -> dict:
    """The counts the files show by themselves (check_rows recomputes these)."""
    np = np_module()
    n = len(a["episode"])
    ctx = a["context"]
    replace_mid = (a["kind"] == 2) & (ctx[:, 2] > 0.5) if n else np.zeros(0, dtype=bool)
    la, ra, pm = a["left_allowed"].astype(bool), a["right_allowed"].astype(bool), a["pair_mask"].astype(bool)
    full = a["pair"] != -1
    unseen = np.zeros(n, dtype=bool)
    pos = np.zeros(3, dtype=np.int64)
    for b in range(0, n, 4096):
        e = min(n, b + 4096)
        m = pm[b:e]
        allowed = la[b:e, :, None] & ra[b:e, None, :] & m
        unseen[b:e] = (allowed == m).all(axis=(1, 2))
        for sets, legal in ((la[b:e], m.any(axis=2)), (ra[b:e], m.any(axis=1))):
            k = sets.sum(axis=1) == 1
            u = ~k & (sets == legal).all(axis=1)
            pos += [int(k.sum()), int(u.sum()), int((~k & ~u).sum())]
    return {
        "rows": n,
        "decisions_by_kind": {"turn": int((a["kind"] == 1).sum()), "replace_end": int(((a["kind"] == 2) & ~replace_mid).sum()),
                              "replace_mid": int(replace_mid.sum())},
        "label_classes": {"full": int(full.sum()), "part": int((~full & ~unseen).sum()), "unseen": int((~full & unseen).sum())},
        "position_classes": {"known": int(pos[0]), "unseen": int(pos[1]), "other": int(pos[2])},
        "games_kept": len(games),
        "games_held_out": sum(g["held_out"] for g in games),
        "games_cut": sum(g["cut"] for g in games),
        "forfeit_games": sum(g["forfeit"] for g in games),
        "games_completed_sides": sum(1 for g in games if any(g["completed"])),
    }


# --------------------------------------------------------------------------------------------- main

def parse(argv):
    p = argparse.ArgumentParser(prog="rows.py", description="Row files of a clean set.")
    p.add_argument("--set", required=True, dest="set_dir")
    p.add_argument("--out", required=True)
    p.add_argument("--threads", type=int, default=1)
    p.add_argument("--chunk", type=int, default=512)
    p.add_argument("--max-rows", type=int, default=100_000)
    p.add_argument("--max-seconds", type=float, default=0.0)
    p.add_argument("--replace", action="store_true")
    a = p.parse_args(argv)
    if a.threads < 1 or a.chunk < 1 or a.max_rows < 1:
        p.error("--threads, --chunk and --max-rows must be at least 1")
    return a


def prepare_out(out: Path, replace: bool) -> None:
    require_private_dir(out, "--out")
    out.mkdir(parents=True, exist_ok=True)
    old = sorted(out.glob("rows-*.npz")) + ([out / "manifest.json"] if (out / "manifest.json").exists() else [])
    if old and not replace:
        raise SystemExit("refused --out: it holds row files or a manifest already (--replace deletes them)")
    for p in old:
        p.unlink()


def main(argv=None) -> int:
    a = parse(argv)
    t0 = time.perf_counter()
    np = np_module()
    cg = load_cg()
    set_dir, out = Path(a.set_dir), Path(a.out)
    prepare_out(out, a.replace)
    set_manifest = read_manifest(set_dir)
    manifest_sha = sha256_file(set_dir / "manifest.json")
    records = read_records(set_dir)
    spec = array_spec(cg)
    shards = Shards(out, a.max_rows, spec)
    games, report = [], {}
    totals = None
    stopped = False
    for c0 in range(0, len(records), a.chunk):
        if a.max_seconds > 0 and time.perf_counter() - t0 >= a.max_seconds:
            stopped = True
            break
        chunk = run_chunk(cg, set_dir, list(range(c0, min(len(records), c0 + a.chunk))), a.threads, spec)
        f = first_fault(faults(chunk.arrays, spec))
        if f is not None:
            raise RowsError("check '%s' failed at episode %d" % (f[0], int(chunk.arrays["episode"][f[1]])))
        sum_report(report, chunk.report)
        at = 0
        for i, ep in enumerate(chunk.episodes):
            n = int(chunk.rows[i])
            ep = int(ep)
            if n == 0:
                raise RowsError("a game held has no rows at episode %d" % ep)
            file_index, start = shards.add(chunk, at, n, i)
            seat = int(chunk.arrays["seat"][at])
            comp = chunk.arrays["completed"][at]
            rec = records[ep]
            games.append({
                "episode": ep, "decisions": n, "file": file_index, "row_start": start,
                "teams": [int(x) for x in chunk.team_ids[i]], "cut": int(chunk.cut[i]), "cut_cause": chunk.cut_cause[i],
                "forfeit": int(chunk.forfeit[i]),
                "completed": [int(comp[0]), int(comp[1])] if seat == 0 else [int(comp[1]), int(comp[0])],
                "held_out": int(chunk.arrays["held_out"][at]), "format": int(rec["format"]), "series": int(rec["series"]),
                "series_game": int(rec["series_game"]), "end": int(rec["end"]),
            })
            at += n
        part = counts_from_arrays(chunk.arrays, games[len(games) - len(chunk.episodes):])
        totals = part if totals is None else add_counts(totals, part)
    if stopped:
        shards.flush()
        print("games kept %d, rows %d, files %d (finished chunks only)" % (len(games), sum(g["decisions"] for g in games), len(shards.files)))
        print("stopped after %.1f seconds: no manifest written, not a pass" % (time.perf_counter() - t0))
        return 2
    shards.flush()
    if totals is None:
        totals = counts_from_arrays({k: np.zeros((0,) + s, dtype=d) for k, (s, d) in spec.items()}, [])
    sp = cg.doubles_open_spec()
    manifest = build_manifest(sp, spec, report, set_manifest, manifest_sha, team_count(set_dir), records, shards.files, games, totals)
    text = json.dumps(manifest, sort_keys=True, indent=1, ensure_ascii=False) + "\n"
    (out / "manifest.json").write_text(text, encoding="utf-8", newline="\n")
    secs = time.perf_counter() - t0
    size = sum((out / f["name"]).stat().st_size for f in shards.files)
    c = manifest["counts"]
    print("games read %d, kept %d, left out %d, cut %d; rows %d; files %d, bytes %d" % (
        c["games_read"], c["games_kept"], sum(len(v) for v in manifest["left_out_episodes"].values()), c["games_cut"],
        c["rows"], len(shards.files), size))
    print("decisions: turn %d, replace at the end %d, replace in the middle %d; labels: full %d, part %d, unseen %d (of which widened %d)" % (
        c["decisions_by_kind"]["turn"], c["decisions_by_kind"]["replace_end"], c["decisions_by_kind"]["replace_mid"],
        c["label_classes"]["full"], c["label_classes"]["part"], c["label_classes"]["unseen"], c["label_classes"]["widened"]))
    print("left out by reason: %s" % (", ".join("%s %d" % (k, len(v)) for k, v in sorted(manifest["left_out_episodes"].items())) or "none"))
    print("cut by cause: %s" % (", ".join("%s %d" % kv for kv in sorted(manifest["cut_by_cause"].items())) or "none"))
    empty_set = set_empty_last_turns(set_manifest)
    print("forfeit check (games ended by a forfeit or inactivity): read to the end with no action in the last step %d, "
          "last decision never played %d, empty last turns %d (the set's manifest: %s); winner differs from the result line %d" % (
              c["forfeit_no_action_games"], c["last_decision_unplayed_games"], c["last_turn_empty_games"],
              "n/a" if empty_set is None else empty_set, c["winner_differs_games"]))
    print("seconds %.1f; peak working set %.0f MiB" % (secs, peak_mib()))
    return 0


def add_counts(a: dict, b: dict) -> dict:
    out = {}
    for k, v in a.items():
        out[k] = {kk: v[kk] + b[k][kk] for kk in v} if isinstance(v, dict) else v + b[k]
    return out


def set_empty_last_turns(m: dict):
    """The sum of `last_turn_empty` over the set manifest's forfeit and inactivity counts, or None."""
    x = (m.get("counts") or {}).get("forfeit_and_inactivity_by_format")
    if not isinstance(x, dict):
        return None
    total = 0
    for by_end in x.values():
        for v in (by_end or {}).values():
            total += int((v or {}).get("last_turn_empty", 0))
    return total


def build_manifest(sp, spec, report, set_manifest, manifest_sha, teams, records, files, games, totals) -> dict:
    held = sum(g["held_out"] for g in games)
    counts = dict(totals)
    counts["label_classes"] = dict(counts["label_classes"], widened=int(report.get("widened", 0)))
    counts.update({
        "games_read": int(report.get("games_read", 0)),
        "held_out_share": round(held / len(games), 6) if games else 0.0,
        "last_step_failures": int(report.get("last_step_failures", 0)),
        "no_winner_games": int(sum(1 for g in games if records[g["episode"]]["winner"] == -1)),
        "last_turn_empty_games": int(report.get("last_turn_empty", 0)),
        "last_decision_unplayed_games": int(report.get("last_unplayed", 0)),
        "forfeit_no_action_games": int(report.get("forfeit_no_action", 0)),
        "winner_differs_games": int(report.get("winner_differs", 0)),
    })
    left = dict((set_manifest.get("counts") or {}).get("left_out") or {})
    lo_eps = {k: sorted(int(e) for e in v) for k, v in (report.get("left_out") or {}).items()}
    for k, v in lo_eps.items():
        left[k] = len(v)
    return {
        "tool": TOOL,
        "tool_version": TOOL_VERSION,
        "interface": sp["interface"],
        "spec_hash": sp["hash"],
        "vocab": dict(sp["vocab"]),
        "ingest": {
            "version": report.get("version"),
            "fill_rules": [list(x) for x in report.get("fill_rules") or []],
            "stat_point_options": set_manifest.get("stat_point_options"),
            "fill_rule": set_manifest.get("fill_rule"),
        },
        "set": {
            "manifest_sha256": manifest_sha,
            "ruleset": set_manifest.get("ruleset"),
            "games_in_set": len(records),
            "held_out_rule": set_manifest.get("held_out_rule"),
        },
        "teams": teams,
        "arrays": {k: {"shape": list(s), "dtype": d} for k, (s, d) in spec.items()},
        "slot": SLOT_MEANING,
        "files": files,
        "games": games,
        "counts": counts,
        "left_out": left,
        "left_out_episodes": lo_eps,
        "cut_by_cause": dict(report.get("cut") or {}),
        "cut_before_first_by_cause": dict(report.get("cut_before_first") or {}),
        "cut_by_kind": dict(sorted({**(report.get("cut_kinds") or {}), **(report.get("cut_before_first_kinds") or {})}.items())),
    }


def checked_main(argv=None) -> int:
    """`main`, a failed check reported by its words (they name an episode at most) with exit 1."""
    try:
        return main(argv)
    except RowsError as e:
        print("check failed: %s; no more files written" % e, file=sys.stderr)
        return 1


def guarded_main(argv=None) -> int:
    return run_guarded(checked_main, argv)


if __name__ == "__main__":
    sys.exit(guarded_main())
