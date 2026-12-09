"""The replay environment (docs/doubles-interface.md section 5.4): the games of a clean set of public doubles
games, each waiting at its next asked decision, with the open observation of either seat and the labels of
what the log shows. It never plays: `step` moves every game to its next asked decision.

A set folder holds ``games.jsonl.gz`` (or ``games.jsonl``), ``teams.json`` and ``manifest.json`` (its
``ruleset`` is the one the games are read under). Games the reader refuses are left out and counted by
reason (`left_out`); a game cut keeps the decisions before the cut. ``episode`` is a game's index in the set,
``slot`` its index among the games held.
"""

from __future__ import annotations

import gzip
import json
import operator
import os
from typing import Any, NamedTuple, Optional

from . import _cg
from .doubles import DoublesOpenObs, new_doubles_open_obs
from .env import CGError, _wrap, np

REPLAY_N_SINGLE: int = _cg.REPLAY_N_SINGLE

# the nine keys of a record and the types each may have (held_out may be 0, 1, False or True)
_KEYS = ("lines", "teams", "format", "series", "series_game", "rating", "winner", "end", "held_out")


class ReplayLabels(NamedTuple):
    """The pending seat's labels of every game, each array with a leading G."""

    left_allowed: Any  # uint8 [G, 45]: the left position's single actions the log allows
    right_allowed: Any  # uint8 [G, 45]
    pair: Any  # int32 [G]: left * 45 + right when both are known, else -1
    outcome: Any  # int8 [G]: +1 the seat won, 0 tie, -1 lost
    forfeit: Any  # uint8 [G]: 1 when the game ended by an explicit forfeit
    rating: Any  # int16 [G]: the seat's rating, -1 unknown
    format: Any  # uint8 [G]
    series_game: Any  # uint8 [G]
    completed: Any  # uint8 [G, 2]: own side, other side hold a member that never came out
    team: Any  # int32 [G, 2]: own team, other team (numbers in the set's team list)


class ReplayResults(NamedTuple):
    """One entry per game; ``done`` is 1 for the games the last `step` ended."""

    done: Any  # uint8 [G]
    winner: Any  # int8 [G]: 0 or 1, -1 for a tie
    turns: Any  # uint16 [G]: the turn of the last decision kept
    cut: Any  # uint8 [G]
    forfeit: Any  # uint8 [G]
    episode: Any  # uint64 [G]


_LABEL_SPEC = (
    ("left_allowed", (REPLAY_N_SINGLE,), "uint8"),
    ("right_allowed", (REPLAY_N_SINGLE,), "uint8"),
    ("pair", (), "int32"),
    ("outcome", (), "int8"),
    ("forfeit", (), "uint8"),
    ("rating", (), "int16"),
    ("format", (), "uint8"),
    ("series_game", (), "uint8"),
    ("completed", (2,), "uint8"),
    ("team", (2,), "int32"),
)
_FMT = {"uint8": ("B", 1), "int8": ("b", 1), "int16": ("h", 2), "int32": ("i", 4)}


def _zeros(shape: tuple, dtype: str) -> Any:
    if np is not None:
        return np.zeros(shape, dtype=dtype)
    fmt, size = _FMT[dtype]
    n = 1
    for d in shape:
        n *= d
    return memoryview(bytearray(n * size)).cast(fmt, shape)


def replay_labels_spec() -> dict:
    """{name: (shape of one game, dtype)} of `ReplayLabels`, in order."""
    return {n: (s, d) for n, s, d in _LABEL_SPEC}


def new_replay_labels(games: int) -> ReplayLabels:
    """Arrays for `games` games, to pass as `out=` to `DoublesReplays.labels`."""
    return ReplayLabels(*(_zeros((games,) + s, d) for _, s, d in _LABEL_SPEC))


def _err(msg: str) -> CGError:
    return CGError("DoublesReplays: " + msg)


def _int(v: Any, ok_bool: bool = False) -> bool:
    if isinstance(v, bool):
        return ok_bool
    return isinstance(v, int)


def _record(i: int, r: Any) -> tuple:
    """A record of the set as the extension takes it; CGError naming the game and the key."""
    if not isinstance(r, dict):
        raise _err("game %d of the set: a record is not an object" % i)
    for k in _KEYS:
        if k not in r:
            raise _err("game %d of the set: no key '%s'" % (i, k))
    lines = r["lines"]
    if not isinstance(lines, list) or not all(isinstance(x, str) for x in lines):
        raise _err("game %d of the set: key 'lines' is not a list of strings" % i)
    for k in ("teams", "rating"):
        v = r[k]
        if not isinstance(v, list) or len(v) != 2 or not all(_int(x) for x in v):
            raise _err("game %d of the set: key '%s' is not a list of two integers" % (i, k))
    for k in ("format", "series", "series_game", "winner", "end"):
        if not _int(r[k]):
            raise _err("game %d of the set: key '%s' is not an integer" % (i, k))
    h = r["held_out"]
    if not _int(h, ok_bool=True) or h not in (0, 1):
        raise _err("game %d of the set: key 'held_out' is not 0 or 1" % i)
    ranges = (("teams", r["teams"], 0, 2**32 - 1), ("rating", r["rating"], -(2**31), 2**31 - 1), ("format", [r["format"]], 0, 255),
              ("series", [r["series"]], -(2**63), 2**63 - 1), ("series_game", [r["series_game"]], 0, 255),
              ("winner", [r["winner"]], -128, 127), ("end", [r["end"]], 0, 255))
    for k, vs, lo, hi in ranges:
        for v in vs:
            if not lo <= v <= hi:
                raise _err("game %d of the set: key '%s': %d is out of range" % (i, k, v))
    return (lines, list(r["teams"]), r["format"], r["series"], r["series_game"], list(r["rating"]), r["winner"], r["end"], bool(h))


def read_set(path: Any) -> tuple:
    """(teams.json text, the manifest's ruleset, the records in set order) of a set folder; CGError for a
    missing file, a manifest without a ruleset, or a record with a missing or mistyped key."""
    path = os.fspath(path)
    mp = os.path.join(path, "manifest.json")
    tp = os.path.join(path, "teams.json")
    gz, plain = os.path.join(path, "games.jsonl.gz"), os.path.join(path, "games.jsonl")
    for p, name in ((mp, "manifest.json"), (tp, "teams.json")):
        if not os.path.isfile(p):
            raise _err("the set folder has no %s" % name)
    try:
        with open(mp, encoding="utf-8") as f:
            manifest = json.load(f)
    except ValueError:
        raise _err("manifest.json is not JSON") from None
    rs = manifest.get("ruleset") if isinstance(manifest, dict) else None
    if not isinstance(rs, str) or not rs:
        raise _err("manifest.json names no ruleset")
    with open(tp, encoding="utf-8") as f:
        teams = f.read()
    if os.path.isfile(gz):
        opener = lambda: gzip.open(gz, "rt", encoding="utf-8")  # noqa: E731
    elif os.path.isfile(plain):
        opener = lambda: open(plain, encoding="utf-8")  # noqa: E731
    else:
        raise _err("the set folder has no games.jsonl.gz or games.jsonl")
    records = []
    with opener() as f:
        for i, line in enumerate(x for x in f if x.strip()):
            try:
                r = json.loads(line)
            except ValueError:
                raise _err("game %d of the set: not JSON" % i) from None
            records.append(_record(i, r))
    return teams, rs, records


def _select(games: Any, n: int) -> Optional[list]:
    if games is None:
        return None
    out, seen = [], set()
    for i in games:
        try:
            v = operator.index(i)
        except TypeError:
            raise _err("games: %r is not an integer" % (i,)) from None
        if not 0 <= v < n:
            raise _err("games: index %d is not a game of the set (%d games)" % (v, n))
        if v in seen:
            raise _err("games: index %d is given twice" % v)
        seen.add(v)
        out.append(v)
    return out


def _wrap1(buf: bytes, fmt: str, n: int) -> Any:
    if n == 0 and np is None:
        return memoryview(buf).cast(fmt)
    return _wrap(buf, fmt, (n,))


class DoublesReplays:
    """The games of a clean set (docs/doubles-interface.md 5.4), each at its next asked decision.

    ``DoublesReplays(path, games=None, threads=1)``: `path` is the set folder; `games` the indices of the
    games to hold (None: all, in set order; the games held keep the order given); `threads` the workers.
    Making one installs, for the whole process, a panic hook that prints one fixed word and never a panic's
    text (a panic while a game is read could hold a line of it)."""

    def __init__(self, path: Any, games: Any = None, threads: int = 1):
        teams, rs, records = read_set(path)
        select = _select(games, len(records))
        self._r = _cg.DoublesReplays(teams, rs, records, select, threads)
        self._report = None

    @property
    def games(self) -> int:
        return self._r.games

    def __len__(self) -> int:
        return self._r.games

    @property
    def threads(self) -> int:
        return self._r.threads

    @threads.setter
    def threads(self, n: int) -> None:
        self._r.threads = n

    @property
    def episodes(self) -> Any:
        """uint64 [G]: each game's index in the set."""
        return _wrap1(self._r.episodes(), "Q", self.games)

    @property
    def held_out(self) -> Any:
        """uint8 [G]: 1 for a held-out game."""
        return _wrap1(self._r.held_out(), "B", self.games)

    @property
    def left_out(self) -> dict:
        """Reason to the indices in the set of the games left out."""
        return {k: list(v) for k, v in self._r.report()["left_out"].items()}

    def pending(self) -> tuple:
        """(seat uint8 [G], kind uint8 [G]): kind 1 turn, 2 replace, 255 no decision left."""
        s, k = self._r.pending()
        return _wrap1(s, "B", self.games), _wrap1(k, "B", self.games)

    def observe_open(self, seat: Optional[int] = None, out: Any = None, threads: Optional[int] = None) -> DoublesOpenObs:
        """Every game's open observation, as `DoublesEnv.observe_open`: the pending seat's (`seat` None) or
        seat `seat`'s in every game. A game with no decision left gives zeros with ``kind`` 255. Changes
        nothing."""
        if seat is not None and seat not in (0, 1):
            raise _err("observe_open: seat %r (None, 0 or 1)" % (seat,))
        if out is None:
            out = new_doubles_open_obs(self.games)
        elif not isinstance(out, DoublesOpenObs):
            raise _err("observe_open: out is a %s, need a DoublesOpenObs (new_doubles_open_obs(G))" % type(out).__name__)
        self._r.observe_open_into(*out, of_seat=seat, threads=threads)
        return out

    def labels(self, out: Any = None) -> ReplayLabels:
        """The pending seat's labels of every game (docs/doubles-interface.md 5.3); a game with no decision
        left gives zeros and ``pair`` -1. `out`: a `ReplayLabels` to write into."""
        if out is None:
            out = new_replay_labels(self.games)
        elif not isinstance(out, ReplayLabels):
            raise _err("labels: out is a %s, need a ReplayLabels (new_replay_labels(G))" % type(out).__name__)
        self._r.labels_into(*out)
        return out

    def step(self) -> None:
        """Every game with a decision left moves to its next asked decision."""
        self._r.step()

    def results(self) -> ReplayResults:
        d, w, t, c, f, e = self._r.results()
        n = self.games
        return ReplayResults(_wrap1(d, "B", n), _wrap1(w, "b", n), _wrap1(t, "H", n), _wrap1(c, "B", n), _wrap1(f, "B", n), _wrap1(e, "Q", n))

    def cut_causes(self) -> list:
        """Per game the word of its cut's cause, or None."""
        return self._r.cut_causes()

    def cut_places(self) -> list:
        """Per game where its cut happened, once it has: ``(step, turn, kind, cause)`` with ``step`` the first
        step dropped, ``kind`` the kind word of the line the reader could not place or the builder's error
        class (None for other causes) and ``cause`` the cause word; None for a game not cut."""
        return self._r.cut_places()

    def team_ids(self) -> Any:
        """int32 [G, 2]: the numbers of side 1's and side 2's teams in the set's team list."""
        return _wrap(self._r.team_ids(), "i", (self.games, 2))

    def reset(self) -> None:
        """Every game back to its first asked decision; the walk's counts start again."""
        self._r.reset()

    def report(self) -> dict:
        """The counts: games read, kept, left out by reason, cuts by cause, decisions by kind, label classes
        and the reader's version and fill rules."""
        return self._r.report()

    def turn_check(self, samples: int = 64, seed: int = 0) -> dict:
        """The one-turn check (docs/doubles-interface.md 5.6): per step of every game, arrays ``game`` int32,
        ``episode`` uint64, ``step`` uint32, ``turn`` uint32, ``kind`` uint8 (0 turn, 1 replace at the end,
        2 replace in the middle), ``outcome`` uint8 and ``hp_no_interval`` uint16; ``outcomes`` maps each
        outcome code to its word."""
        d = self._r.turn_check(samples, seed)
        n = len(d["kind"])
        fmts = {"game": "i", "episode": "Q", "step": "I", "turn": "I", "kind": "B", "outcome": "B", "hp_no_interval": "H"}
        out = {k: _wrap1(d[k], f, n) for k, f in fmts.items()}
        out["outcomes"] = dict(d["outcomes"])
        return out


__all__ = ["DoublesReplays", "REPLAY_N_SINGLE", "ReplayLabels", "ReplayResults", "new_replay_labels", "read_set", "replay_labels_spec"]
