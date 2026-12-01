"""The doubles batched environment (Regulation M-C: bring 4 of 6, two leads) over the `_cg` extension.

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

Struggle or a forced move (recharge, a locked move) is action 2. Kinds: 0 preview, 1 turn, 2 replace.
A seat with two Pokémon to command is asked twice in a row, left position first (`pending()` gives the
position); the second mask already excludes what the first choice rules out.
"""

from __future__ import annotations

import os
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
#: Why a game was truncated (`DoublesResults.stop`).
STOP_NAMES = {0: "none", 1: "step cap", 2: "engine panic", 3: "not implemented", 4: "engine error"}

doubles_preview_picks = _cg.doubles_preview_picks
doubles_preview_action = _cg.doubles_preview_action
doubles_describe_action = _cg.doubles_describe_action

#: The doubles team pool shipped with the package: 300 legal Reg M-C doubles teams (Showdown set format).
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
    in a replace, locked into a move or recharging, or left one choice by the replace count). Masks follow
    Showdown's request: a trap by an ability not yet shown, or a move disabled by an Imprison not yet shown,
    is offered and then refused; the seat is asked again from its left position (``counters()['refusals']``).

    A finished game is reported by `results()` after that `act` and restarts with two teams drawn from the
    pool (`teams`: a teams.json path; None: `DOUBLES_TEAMS`). A game the engine cannot play on (a panic,
    an error, an effect reported as not implemented when `stop_on_unimplemented`) ends as truncated; the
    cause is in `results().stop` and `counters()['problems']`.

    `ruleset` (default "regmc-doubles"): a ruleset name or file path the teams must pass (None: only read);
    a singles ruleset is refused. Moves whose PP the ruleset changes start with its PP.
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
        ruleset: Optional[str] = "regmc-doubles",
    ):
        path = str(DOUBLES_TEAMS if teams is None else teams)
        rs = None if ruleset is None else str(ruleset)
        self._e = _cg.DoublesEnv(path, games, seed, threads, max_steps, strict_teams, bool(stop_on_unimplemented), rs)
        self.games = games
        self.seed = seed

    @property
    def team_errors(self) -> list:
        return self._e.team_errors

    @property
    def team_count(self) -> int:
        return self._e.team_count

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
        """One action per game; CGError on an illegal one before any game moves."""
        self._e.act(_as_actions(actions))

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
        ``mix_seed(mix_seed(seed, g), d)`` (seed None: the environment's); the same for any thread count."""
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
    "DoublesResults",
    "STOP_NAMES",
    "doubles_describe_action",
    "doubles_move_action",
    "doubles_preview_action",
    "doubles_preview_picks",
    "doubles_twin_check",
]
