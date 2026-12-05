"""The doubles batched environment (Regulation M-D: bring 4 of 6, two leads) over the `_cg` extension.

One number per decision; masks have `DOUBLES_N_ACTIONS` = 90 entries:

========= ==========================================================================================
turn and replace (the first 45 entries)
-------------------------------------------------------------------------------------------------
0..19     move slot m at target t as ``m * 5 + t``; t = 0..4 means locations -2, -1, 0, +1, +2
          (+1, +2 the foe's left and right, -1, -2 the own side's left and right, 0 no target)
20..39    the same with Mega Evolution
40..43    switch to brought slot 0..3
44        pass (only where the game offers it)
preview (all 90)
-------------------------------------------------------------------------------------------------
0..89     ``lead_pair * 6 + back_pair``; see `doubles_preview_picks`
========= ==========================================================================================

Struggle or a move outside the move slots (recharge) is action 2; a locked move is its own slot.
Kinds: 0 preview, 1 turn, 2 replace.
A seat with two Pokémon to command is asked twice in a row, left position first (`pending()` gives the
position); the second mask already excludes what the first choice rules out.
"""

from __future__ import annotations

import os
import warnings
from typing import Any, NamedTuple, Optional

from . import _cg
from .env import CGError, _as_actions, _wrap, np

DOUBLES_N_ACTIONS: int = _cg.DOUBLES_N_ACTIONS
DOUBLES_N_TURN_ACTIONS: int = _cg.DOUBLES_N_TURN_ACTIONS
DOUBLES_N_PREVIEW_ACTIONS: int = _cg.DOUBLES_N_PREVIEW_ACTIONS
DOUBLES_MEGA0: int = _cg.DOUBLES_MEGA0
DOUBLES_SWITCH0: int = _cg.DOUBLES_SWITCH0
DOUBLES_PASS: int = _cg.DOUBLES_PASS
#: target location of t = 0..4 in a move action
DOUBLES_TARGET_LOCS: tuple = tuple(_cg.DOUBLES_TARGET_LOCS)
DOUBLES_BUILTIN_PLAYERS: list = list(_cg.DOUBLES_BUILTIN_PLAYERS)
#: The ruleset `DoublesEnv` checks teams against by default (Reg M-D doubles, built in).
DEFAULT_DOUBLES_RULESET: str = _cg.DEFAULT_DOUBLES_RULESET
#: Why a game was truncated (`DoublesResults.stop`).
STOP_NAMES = {0: "none", 1: "step cap", 2: "engine panic", 3: "not implemented", 4: "engine error"}

doubles_preview_picks = _cg.doubles_preview_picks
doubles_preview_action = _cg.doubles_preview_action
doubles_describe_action = _cg.doubles_describe_action

#: The doubles team pool shipped with the package (Showdown set format), all legal in Reg M-D: 452 teams, all open
#: team sheets from Showdown's M-D doubles games, with stat points chosen by tools/pools/showdown_sheets.py. The
#: default pool.
DOUBLES_TEAMS: str = os.path.join(os.path.dirname(os.path.abspath(__file__)), "data", "teams_doubles.json")


def doubles_move_action(slot: int, loc: int, mega: bool = False) -> int:
    """The action of move slot `slot` (0..3) at target location `loc` (-2..2)."""
    return slot * 5 + (loc + 2) + (DOUBLES_MEGA0 if mega else 0)


class DoublesResults(NamedTuple):
    """Games that ended during the last `act`, one entry per game."""

    done: Any  # uint8[N]
    winner: Any  # int8[N]: 0 or 1; -1 tie or truncated
    turns: Any  # uint16[N]
    truncated: Any  # uint8[N]
    episode: Any  # uint64[N]
    stop: Any  # uint8[N]: why a truncated game stopped (STOP_NAMES)


def doubles_twin_check(teams: Optional[str] = None, games: int = 200, seed: int = 0, max_steps: int = 300) -> dict:
    """The hidden-information twin check of the doubles view (see `env/src/doubles/twin.rs`)."""
    return _cg.doubles_twin_check(str(DOUBLES_TEAMS if teams is None else teams), games, seed, max_steps)


class DoublesEnv:
    """N doubles games with strict turn-taking: each game waits on exactly one decision (seat, kind,
    position).

    Team preview asks seat 0 then seat 1. In a game turn seat 0's positions come first, then seat 1's, left
    position first. A position with nothing to decide is not asked (fainted with no replacement, not flagged
    in a replace, a Tatsugiri commanding inside its Dondozo, locked into a move or recharging, or left one
    choice by the replace count). Masks follow
    Showdown's request: a trap by an ability not yet shown, or a move disabled by an Imprison not yet shown,
    is offered and then refused; the seat is asked again from its left position (``counters()['refusals']``).

    A finished game is reported by `results()` after that `act` and restarts with two teams drawn from the
    pool (`teams`: a teams.json path; None: `DOUBLES_TEAMS`). A game the engine cannot play on (a panic,
    an error, an effect reported as not implemented when `stop_on_unimplemented`) ends as truncated; the
    cause is in `results().stop` and `counters()['problems']`.

    `ruleset` (default `DEFAULT_DOUBLES_RULESET`, "regmd-doubles"): a ruleset name or file path the teams must
    pass (None: only read); a singles ruleset is refused. Moves whose PP the ruleset changes start with its PP.
    Teams that cannot be read or fail the ruleset are dropped with one `warnings.warn` (`team_errors`;
    `strict_teams=True` raises instead). Teams may be dated objects and `recent`/`since` keep only the most
    recent, as `BatchEnv` (`team_dates`, `team_filtered`).
    """

    def __init__(
        self,
        teams: Optional[str] = None,
        games: int = 1,
        seed: int = 0,
        threads: int = 1,
        max_steps: int = 1000,
        strict_teams: bool = False,
        stop_on_unimplemented: bool = True,
        ruleset: Optional[str] = DEFAULT_DOUBLES_RULESET,
        recent: Optional[int] = None,
        since: Optional[str] = None,
    ):
        path = str(DOUBLES_TEAMS if teams is None else teams)
        rs = None if ruleset is None else str(ruleset)
        self._e = _cg.DoublesEnv(
            path, games, seed, threads, max_steps, strict_teams, bool(stop_on_unimplemented), rs,
            None if recent is None else int(recent), None if since is None else str(since),
        )
        self.games = games
        self.seed = seed
        errs = self._e.team_errors
        if errs:
            warnings.warn(
                "%s: %d of %d teams not accepted (first: team %d: %s); see DoublesEnv.team_errors, or strict_teams=True to raise"
                % (path, len(errs), len(errs) + self._e.team_count, errs[0][0], errs[0][1]),
                stacklevel=2,
            )

    @property
    def team_errors(self) -> list:
        return self._e.team_errors

    @property
    def team_count(self) -> int:
        return self._e.team_count

    @property
    def team_dates(self) -> list:
        """For each pool index, the team's date (None: undated)."""
        return self._e.team_dates

    @property
    def team_filtered(self) -> int:
        """Accepted teams the date filter (`recent`, `since`) left out."""
        return self._e.team_filtered

    @property
    def ruleset(self) -> Optional[str]:
        return self._e.ruleset

    @property
    def team_warnings(self) -> list:
        return self._e.team_warnings

    @property
    def threads(self) -> int:
        return self._e.threads

    @threads.setter
    def threads(self, n: int) -> None:
        self._e.threads = n

    @property
    def decisions(self) -> int:
        return self._e.decisions

    @property
    def games_done(self) -> int:
        return self._e.games_done

    def __len__(self) -> int:
        return self.games

    def pending(self) -> tuple:
        """(seat uint8[N], kind uint8[N], position uint8[N])."""
        s, k, p = self._e.pending()
        n = (self.games,)
        return _wrap(s, "B", n), _wrap(k, "B", n), _wrap(p, "B", n)

    def masks(self) -> Any:
        """bool[N, 90]: a turn or replace uses the first 45 entries, preview all 90."""
        return _wrap(self._e.masks(), "?", (self.games, DOUBLES_N_ACTIONS))

    def legal_actions(self, g: int) -> list:
        return self._e.legal_actions(g)

    def act(self, actions: Any) -> None:
        """One action per game; CGError on an illegal one before any game moves. `labels()` then gives
        the decision each action answered and whether the game refused it."""
        self._labels = self._e.act_labelled(_as_actions(actions))

    def results(self) -> DoublesResults:
        d, w, t, tr, ep, st = self._e.results()
        n = (self.games,)
        return DoublesResults(_wrap(d, "B", n), _wrap(w, "b", n), _wrap(t, "H", n), _wrap(tr, "B", n), _wrap(ep, "Q", n), _wrap(st, "B", n))

    def team_ids(self) -> Any:
        """uint32[N, 2]: pool indices of each game's two teams."""
        return _wrap(self._e.team_ids(), "I", (self.games, 2))

    def builtin_actions(self, name: str, seed: Optional[int] = None, out: Any = None) -> Any:
        """int32[N]: the action built-in doubles player `name` (`DOUBLES_BUILTIN_PLAYERS`) takes at every
        game's pending decision, from that seat's view only. Its source for game g's decision d is seeded
        ``mix_seed(mix_seed(seed, g), d)`` (seed None: the environment's); the same for any thread count.

        Players: ``random`` (uniform over the mask); ``max_damage`` (the highest expected damage, Mega when
        offered); ``tower`` (rules in order after the singles tower: Fake Out on the first turn out, Protect
        against expected lethal hits, KOs counting the partner's chosen damage, Tailwind / Trick Room when
        slower, redirection, Helping Hand, Wide / Quick Guard, ally support, status and setup at high HP,
        else the best attack by expected damage share; preview and replacements by matchup). At a seat's
        right position, ``tower`` reads what its left position chose this turn."""
        if out is None:
            out = np.empty(self.games, dtype=np.int32) if np is not None else memoryview(bytearray(4 * self.games)).cast("i")
        self._e.builtin_into(name, out, seed)
        return out

    def view(self, g: int, seat: Optional[int] = None) -> dict:
        """What `seat` of game g knows (default: the pending seat), as a plain dict: ``own`` and ``opp``
        sides (``mons`` by roster index, ``conditions``, ``slot_conditions``, ``last``, ``at``), weather,
        terrain, rooms, turn."""
        return self._e.view(g, seat)

    def counters(self) -> dict:
        return self._e.counters()

    def snapshot(self, g: int) -> "DoublesSnapshot":
        """An exact copy of game g at its pending decision (any kind: either seat's preview, a turn's left
        position, its right position after the left chose, a replace). Restored with its own source it
        plays on exactly as game g would."""
        return DoublesSnapshot(self._e.snapshot(g))

    def fork(self, g: int, seed: int) -> "DoublesSnapshot":
        """A copy of game g with its own luck from `seed` on: the same position, an independent continuation."""
        return DoublesSnapshot(self._e.fork(g, seed))

    def restore(self, slot: int, game: "DoublesSnapshot", seed: Optional[int] = None) -> None:
        """Puts a copy of `game` (it stays usable and can be restored again) into `slot`, waiting on its
        pending decision. `seed` None keeps the game's own source (a snapshot then plays on as the original
        game, given the same actions); a seed draws all luck from then on from it alone, as
        ``game.fork(seed)``, the same game for any slot and any `threads` (built-in players are still
        seeded by slot and decision). The State, both views, the pending decision with its mask and the
        seat's choices so far, the decision id, the step count and `team_ids` come with it; no earlier
        decision is asked again. The step cap counts from the original game's start; `results()` reports
        it once when it ends, under the slot's episode number, and the slot then restarts as usual. The
        environment's counters are not part of a snapshot.
        Only into a slot whose game has not started (it just ended, or the environment is new), from an
        environment with the same settings (`max_steps`, `stop_on_unimplemented`) and teams; anything else
        raises CGError."""
        self._e.restore(slot, game._s, seed)



    def observe(self, out: Any = None, threads: Optional[int] = None) -> "DoublesObs":
        """Every game's observation for its pending seat (contracts/MODEL-DOUBLES.md): a `DoublesObs` of
        [N, ...] arrays. `out`: arrays from `new_doubles_obs(N)` (or an earlier result) to write into
        instead of new ones. `threads`: None uses the environment's workers, else that many."""
        if out is None:
            out = new_doubles_obs(self.games)
        self._e.observe_into(*out, threads=threads)
        return out

    def labels(self) -> "DoublesLabels":
        """The decisions the last `act` answered: per game the decision id (the observation's
        ``decision``) and whether the game refused the action (the seat is then asked again)."""
        lab = getattr(self, "_labels", None)
        if lab is None:
            raise CGError("labels: no act yet")
        n = (self.games,)
        return DoublesLabels(_wrap(lab[0], "q", n), _wrap(lab[1], "B", n))

    @staticmethod
    def obs_spec() -> dict:
        """The observation's arrays, columns and vocabularies (`doubles_obs_spec`)."""
        return doubles_obs_spec()




class DoublesSnapshot:
    """A doubles game at its pending decision (`DoublesEnv.snapshot` / `fork`), for `DoublesEnv.restore`."""

    def __init__(self, s: Any):
        self._s = s

    @property
    def pending(self) -> tuple:
        """(seat, kind, position); kind 0 preview, 1 turn, 2 replace."""
        return self._s.pending

    @property
    def turn(self) -> int:
        return self._s.turn

    @property
    def decision(self) -> int:
        """The pending decision's id (per game)."""
        return self._s.decision

    @property
    def steps(self) -> int:
        return self._s.steps

    @property
    def team_ids(self) -> tuple:
        return self._s.team_ids

    @property
    def seed(self) -> Optional[int]:
        """The seed a fork draws its luck from; None for an exact snapshot."""
        return self._s.seed

    def legal_actions(self) -> list:
        return self._s.legal_actions()

    def view(self, seat: Optional[int] = None) -> dict:
        """What `seat` knows (default: the pending seat), as `DoublesEnv.view` gives it."""
        return self._s.view(seat)

    def fork(self, seed: int) -> "DoublesSnapshot":
        """A copy with its own luck from `seed` on."""
        return DoublesSnapshot(self._s.fork(seed))

    def __repr__(self) -> str:
        return repr(self._s)


class DoublesObs(NamedTuple):
    """One observation per game, each array with a leading N (contracts/MODEL-DOUBLES.md)."""

    rows: Any  # float32 [N, 12, R]: Pokémon rows, 0..6 ours, 6..12 theirs, roster order
    row_ids: Any  # int32 [N, 12, 11]
    field: Any  # float32 [N, F]
    positions: Any  # float32 [N, 4, P]: ours left, ours right, theirs left, theirs right
    pos_rows: Any  # int32 [N, 4]: row at each position, -1 empty
    last: Any  # float32 [N, 12, L]
    last_ids: Any  # int32 [N, 12, 2]
    context: Any  # float32 [N, C]
    context_ids: Any  # int32 [N, 3]
    actions: Any  # float32 [N, 45, A]
    action_ids: Any  # int32 [N, 45]
    mask: Any  # uint8 [N, 90]
    seat: Any  # uint8 [N]
    kind: Any  # uint8 [N]: 0 preview, 1 turn, 2 replace
    pos: Any  # uint8 [N]: 0 left, 1 right
    decision: Any  # int64 [N]


class DoublesLabels(NamedTuple):
    decision: Any  # int64 [N]: the decision id the action answered
    refused: Any  # uint8 [N]: 1 when the game refused the action


_SPEC = _cg.doubles_obs_spec()
_FMT = {"float32": ("f", 4), "int32": ("i", 4), "uint8": ("B", 1), "int64": ("q", 8)}
_EXTRA = [("seat", (), "uint8"), ("kind", (), "uint8"), ("pos", (), "uint8"), ("decision", (), "int64")]


def doubles_obs_spec() -> dict:
    """The doubles observation's layout: ``arrays`` {name: (shape of one decision, dtype, lo, hi,
    meaning)} in `DoublesObs` order (seat, kind, pos, decision last), ``columns`` {array: [(name, offset,
    size, lo, hi, meaning)]} for the float arrays, ``id_columns`` [(array, column, vocabulary, meaning)],
    ``vocab`` {name: size}, ``volatiles`` (the order of the rows' volatile columns) and ``version`` (the
    contract version these columns implement)."""
    arrays = {a[0]: (tuple(a[1]), a[2], a[3], a[4], a[5]) for a in _SPEC["arrays"]}
    for name, shape, dtype in _EXTRA:
        arrays[name] = (shape, dtype, 0, 2**63 - 1 if dtype == "int64" else 255, "")
    columns: dict = {}
    for arr, name, off, size, lo, hi, what in _SPEC["columns"]:
        columns.setdefault(arr, []).append((name, off, size, lo, hi, what))
    return {
        "arrays": arrays,
        "columns": columns,
        "id_columns": list(_SPEC["id_columns"]),
        "vocab": dict(_SPEC["vocab"]),
        "volatiles": list(_SPEC["volatiles"]),
        "version": _SPEC["version"],
    }


def _zeros(shape: tuple, dtype: str) -> Any:
    if np is not None:
        return np.zeros(shape, dtype=dtype)
    fmt, size = _FMT[dtype]
    n = 1
    for d in shape:
        n *= d
    return memoryview(bytearray(n * size)).cast(fmt, shape)


def new_doubles_obs(games: int) -> DoublesObs:
    """Arrays for `games` games, to pass as `out=` to `DoublesEnv.observe`."""
    spec = doubles_obs_spec()["arrays"]
    return DoublesObs(*(_zeros((games,) + spec[k][0], spec[k][1]) for k in DoublesObs._fields))


__all__ = [
    "CGError",
    "DOUBLES_BUILTIN_PLAYERS",
    "DOUBLES_MEGA0",
    "DOUBLES_N_ACTIONS",
    "DOUBLES_N_PREVIEW_ACTIONS",
    "DOUBLES_N_TURN_ACTIONS",
    "DOUBLES_PASS",
    "DOUBLES_SWITCH0",
    "DOUBLES_TARGET_LOCS",
    "DOUBLES_TEAMS",
    "DoublesEnv",
    "DoublesLabels",
    "DoublesObs",
    "DoublesResults",
    "DoublesSnapshot",
    "STOP_NAMES",
    "doubles_describe_action",
    "doubles_move_action",
    "doubles_obs_spec",
    "doubles_preview_action",
    "doubles_preview_picks",
    "doubles_twin_check",
    "new_doubles_obs",
]
