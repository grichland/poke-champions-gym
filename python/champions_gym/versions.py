"""Doubles versions: guessed versions of the other side's team at one decision, as ordinary
simulator games.

`doubles_versions(lines, seat, ruleset, own_team, ...)` reads a doubles battle's Showdown lines up to a decision
of `seat`, draws versions of the hidden side (its four and all six builds, from the tables), replays the log
under each and returns a `DoublesVersions`: the calls of a `DoublesCells` over its versions (one cell each,
`origin.game` the version's position) plus the arrays of the versions and our seat's history under each.

While a version waits on its first decision, a turn is played through `expand` only (`act` is refused) and
our seat's pairs are the version's legal pairs, restricted to `own_options` when given. A decision where our
seat has exactly one pair is not asked by the game: the call refuses it with a CGError whose text holds
`SINGLE_PAIR` ("single_pair"), and the history leaves such earlier decisions out. `doubles_tables` reads the
builds file and the counts file once; no table is read by default.
"""

from __future__ import annotations

import json
import operator
import os
from typing import Any, Optional

from . import _cg
from .doubles import DoublesCells, doubles_open_spec
from .env import CGError, _wrap, np

# The arrays of an open observation, in `DoublesOpenObs` order.
_INPUTS = ("rows", "row_ids", "field", "positions", "pos_rows", "last", "last_ids", "context", "actions", "action_ids", "pair_mask")
_FMT = {"float32": "f", "int32": "i", "uint8": "B", "int64": "q", "uint64": "Q"}
#: The named reason in the error of a decision where our seat has exactly one pair.
SINGLE_PAIR = "single_pair"


class DoublesTables:
    """The builds file and the counts file of `doubles_versions`, each read once."""

    def __init__(self, t: Any):
        self._t = t

    def cache_counts(self) -> tuple:
        """Returns (hits, misses, misses under another digest) of the finished-replay cache."""
        return self._t.cache_counts()


def doubles_tables(builds: Optional[str] = None, brings: Optional[str] = None) -> DoublesTables:
    """Reads the tables of `doubles_versions` from a builds file and a counts file (paths). None: no
    table (every rate 0.5, every build the fill's)."""
    paths = []
    for name, p in (("builds", builds), ("brings", brings)):
        try:
            paths.append(None if p is None else os.fspath(p))
        except TypeError:
            raise CGError("doubles_tables: %s is a %s, not a path" % (name, type(p).__name__)) from None
        if isinstance(paths[-1], bytes):
            paths[-1] = os.fsdecode(paths[-1])
    try:
        return DoublesTables(_cg.doubles_tables(paths[0], paths[1]))
    except ValueError as e:
        raise CGError(str(e)) from None


class DoublesVersionsHistory:
    """Our seat's earlier asked decisions under each version's builds (`DoublesVersions.history`)."""

    def __init__(self, v: Any, depth: int):
        self._v = v
        self._depth = depth

    def rows(self, seat: int, row: int, below: Optional[int] = None) -> dict:
        """For version `row`: the eleven open-observation arrays [T, ...] and ``decision`` int64 [T] of `seat`'s
        earlier asked decisions numbered below `below` (None: all), oldest first, at most min(depth, 15). The
        other seat gives T = 0."""
        for name, x in (("seat", seat), ("row", row)) + ((("below", below),) if below is not None else ()):
            try:
                operator.index(x)
            except TypeError:
                raise CGError("history: %s is a %s, not a whole number" % (name, type(x).__name__)) from None
        if not 0 <= operator.index(seat) <= 1:
            raise CGError("history: seat %d (0 or 1)" % operator.index(seat))
        if operator.index(row) < 0:
            raise CGError("history: row %d (0 or more)" % operator.index(row))
        try:
            t, arrays, dec = self._v.history_rows(seat, row, self._depth, below)
        except (ValueError, OverflowError) as e:
            raise CGError(str(e)) from None
        spec = doubles_open_spec()["arrays"]
        out = {}
        for name, buf in zip(_INPUTS, arrays):
            shape, dtype = spec[name][0], spec[name][1]
            out[name] = _wrap(buf, _FMT[dtype], (t,) + tuple(shape))
        out["decision"] = _wrap(dec, "q", (t,))
        return out


class DoublesVersions(DoublesCells):
    """The versions of one decision as cells (see the module docstring), with their arrays."""

    def __init__(self, v: Any):
        super().__init__(v)
        self._a = v.arrays()

    def _arr(self, name: str, fmt: str, shape: tuple) -> Any:
        """Wraps the version array `name` with struct format `fmt` and `shape`."""
        return _wrap(self._a[name], fmt, shape)

    @property
    def weights(self) -> Any:
        """float32 [N]: each version's weight (sum 1 within float32 rounding)."""
        return self._arr("weights", "f", (len(self),))

    @property
    def version_hash(self) -> Any:
        """uint64 [N]: a hash of each version's id text (`names`)."""
        return self._arr("version_hash", "Q", (len(self),))

    @property
    def their_four(self) -> Any:
        """int32 [N, 4]: the roster indices of the four each version brings (tools and the session only)."""
        return self._arr("their_four", "i", (len(self), 4))

    @property
    def their_seen(self) -> Any:
        """uint8 [N, 6]: the hidden members seen."""
        return self._arr("their_seen", "B", (len(self), 6))

    @property
    def build_kind(self) -> Any:
        """uint8 [N, 6]: how each build was made: 0 given, 1 exact, 2 matched, 3 generated."""
        return self._arr("build_kind", "B", (len(self), 6))

    @property
    def evidence(self) -> Any:
        """int32 [N, 6, 5]: builds the draw passed over, by kind: move, item, mega_stone, ability, item_clause."""
        return self._arr("evidence", "i", (len(self), 6, 5))

    @property
    def cands_left(self) -> Any:
        """int32 [6]: table builds of each hidden member that pass the reveals."""
        return self._arr("cands_left", "i", (6,))

    @property
    def lost(self) -> Any:
        """uint32 [N]: pairs `own_options` allows that the version's State refuses (0 without it)."""
        return self._arr("lost", "I", (len(self),))

    @property
    def versions_dropped_single_pair(self) -> int:
        """Drawn versions left out: one pair for our seat where `own_options` holds two or more."""
        return int(self._c.versions_dropped_single_pair)

    @property
    def rejected(self) -> list:
        """(member, field, reason) the guessed side's check finds; empty for drawn versions."""
        return self._c.rejected()

    def names(self) -> list:
        """The versions' id texts."""
        return self._c.names()

    def cache_counts(self) -> tuple:
        """Returns (hits, misses, misses under another digest) of the finished-replay cache during
        this call."""
        return self._c.cache_counts()

    def history(self, depth: int) -> DoublesVersionsHistory:
        """Returns our seat's earlier decisions replayed under each version's builds, at most `depth`
        of them (read with `rows(seat, row, below=None)`)."""
        try:
            d = operator.index(depth)
        except TypeError:
            raise CGError("history: depth is a %s, not a whole number" % type(depth).__name__) from None
        if d < 0:
            raise CGError("history: depth %d (0 or more)" % d)
        return DoublesVersionsHistory(self._c, d)


def _whole(name: str, x: Any, low: int, high: Optional[int] = None) -> int:
    """Returns `x` as a whole number in [low, high], or raises a CGError naming the argument."""
    try:
        n = operator.index(x)
    except TypeError:
        raise CGError("doubles_versions: %s is a %s, not a whole number" % (name, type(x).__name__)) from None
    if n < low or (high is not None and n > high):
        raise CGError("doubles_versions: %s %d (%s)" % (name, n, "%d to %d" % (low, high) if high is not None else "%d or more" % low))
    return n


def _mask_bytes(own_options: Any) -> Optional[bytes]:
    """Flattens a [45, 45] pair mask to 2025 bytes of 0/1 (None stays None)."""
    if own_options is None:
        return None
    if np is not None:
        a = np.asarray(own_options)
        if a.size != 45 * 45:
            raise CGError("doubles_versions: own_options has %d values, need 45 x 45" % a.size)
        return (a.reshape(-1) != 0).astype(np.uint8).tobytes()
    flat = [v for r in own_options for v in r] if len(own_options) == 45 else list(own_options)
    if len(flat) != 45 * 45:
        raise CGError("doubles_versions: own_options has %d values, need 45 x 45" % len(flat))
    return bytes(1 if v else 0 for v in flat)


def doubles_versions(
    lines: Any,
    seat: int,
    ruleset: str,
    own_team: Any,
    decision: Optional[int] = None,
    own_four: Any = None,
    own_options: Any = None,
    tables: Optional[DoublesTables] = None,
    versions: Optional[int] = None,
    options: str = "",
    episode: int = 0,
    key: int = 0,
    threads: int = 1,
) -> DoublesVersions:
    """Draws and replays the guessed versions of the other side at a decision of `seat` (see the
    module docstring).

    `lines`: Showdown lines up to the line that settles the decision; `ruleset`: a ruleset name or path (no
    default); `own_team`: our six sets (a team as the team files hold it, or its JSON text); `decision`: which
    of the seat's asked decisions, from 0 (None: the last); `own_four`: our four roster indices (None: from the
    log); `own_options`: the game's own pair mask for our seat, uint8 [45, 45]; `options`: ``four=product|pair``,
    ``lead=0|1``, ``clause=0|1``, ``fix=0|1``, ``versions=N`` (the same setting as `versions`; None: the one in
    `options`, else 8; both given and different is an error). Raises CGError saying where for an input it
    cannot read, and with `SINGLE_PAIR` in its text at a decision where our seat has exactly one pair."""
    if isinstance(lines, (str, bytes)):
        raise CGError("doubles_versions: lines is one text; give a list of Showdown lines")
    try:
        lines = [str(x) for x in lines]
    except TypeError:
        raise CGError("doubles_versions: lines is a %s, not a list of Showdown lines" % type(lines).__name__) from None
    if tables is not None and not isinstance(tables, DoublesTables):
        raise CGError("doubles_versions: tables is a %s, not the result of doubles_tables" % type(tables).__name__)
    if not isinstance(ruleset, str):
        raise CGError("doubles_versions: ruleset is a %s, not a ruleset name or path" % type(ruleset).__name__)
    if not isinstance(options, str):
        raise CGError("doubles_versions: options is a %s, not a text" % type(options).__name__)
    seat = _whole("seat", seat, 0, 1)
    decision = None if decision is None else _whole("decision", decision, 0)
    versions = None if versions is None else _whole("versions", versions, 1)
    episode = _whole("episode", episode, 0, 2**64 - 1)
    key = _whole("key", key, 0, 2**64 - 1)
    threads = _whole("threads", threads, 1)
    four = None
    if own_four is not None:
        try:
            four = [operator.index(x) for x in own_four]
        except TypeError:
            raise CGError("doubles_versions: own_four must be four roster indices (0 to 5)") from None
        if len(four) != 4 or any(not 0 <= x <= 5 for x in four):
            raise CGError("doubles_versions: own_four %s must be four roster indices (0 to 5)" % four)
    try:
        team = own_team if isinstance(own_team, str) else json.dumps(own_team)
    except TypeError as e:
        raise CGError("doubles_versions: own_team: %s" % e) from None
    try:
        v = _cg.doubles_versions(
            lines,
            seat,
            ruleset,
            team,
            decision,
            four,
            _mask_bytes(own_options),
            None if tables is None else tables._t,
            versions,
            options,
            episode,
            key,
            threads,
        )
    except (ValueError, TypeError, OverflowError) as e:
        raise CGError(str(e)) from None
    return DoublesVersions(v)


__all__ = ["DoublesTables", "DoublesVersions", "DoublesVersionsHistory", "SINGLE_PAIR", "doubles_tables", "doubles_versions"]
