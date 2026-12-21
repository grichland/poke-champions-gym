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

Per-seat mode (``DoublesEnv(..., per_seat=True)``, docs/doubles-interface.md): one decision per seat, a
pair ``left * 45 + right`` (0..2024, `doubles_pair` / `doubles_unpair`) of the single actions above, from
the true options (nothing offered and then refused); team preview is answered by the environment's
`picker`, so kind 0 never appears.
"""

from __future__ import annotations

import operator
import os
import warnings
from typing import Any, NamedTuple, Optional

from . import _cg
from .env import CGError, _as_actions, _wrap, np

#: Entries of a per-position mask (90: the preview's count; a turn or replace uses the first 45).
DOUBLES_N_ACTIONS: int = _cg.DOUBLES_N_ACTIONS
#: Single actions of one position at a turn or replace (45).
DOUBLES_N_TURN_ACTIONS: int = _cg.DOUBLES_N_TURN_ACTIONS
#: Team-preview actions (90: 15 lead pairs times 6 back pairs).
DOUBLES_N_PREVIEW_ACTIONS: int = _cg.DOUBLES_N_PREVIEW_ACTIONS
#: First Mega Evolution move action (20).
DOUBLES_MEGA0: int = _cg.DOUBLES_MEGA0
#: First switch action (40).
DOUBLES_SWITCH0: int = _cg.DOUBLES_SWITCH0
#: The pass action (44).
DOUBLES_PASS: int = _cg.DOUBLES_PASS
#: Target location of t = 0..4 in a move action.
DOUBLES_TARGET_LOCS: tuple = tuple(_cg.DOUBLES_TARGET_LOCS)
#: Names of the built-in doubles players.
DOUBLES_BUILTIN_PLAYERS: list = list(_cg.DOUBLES_BUILTIN_PLAYERS)
#: The ruleset `DoublesEnv` checks teams against by default (Reg M-D doubles, built in).
DEFAULT_DOUBLES_RULESET: str = _cg.DEFAULT_DOUBLES_RULESET
#: Why a game was truncated (`DoublesResults.stop`).
STOP_NAMES = {0: "none", 1: "step cap", 2: "engine panic", 3: "not implemented", 4: "engine error"}

#: ``doubles_preview_picks(action) -> four roster indices``: the two leads, then the two in the back.
doubles_preview_picks = _cg.doubles_preview_picks
#: ``doubles_preview_action(picks) -> action``: the inverse of `doubles_preview_picks`.
doubles_preview_action = _cg.doubles_preview_action
#: ``doubles_describe_action(kind, action) -> str``: a doubles action as text for a kind (0 preview,
#: 1 turn, 2 replace).
doubles_describe_action = _cg.doubles_describe_action
#: ``doubles_pair(left, right) -> left * 45 + right``; CGError outside 0..45.
doubles_pair = _cg.doubles_pair
#: ``doubles_unpair(pair) -> (left, right)``; CGError outside 0..2025.
doubles_unpair = _cg.doubles_unpair
#: ``doubles_cell_seed(seed, slot, episode, decision)``: the luck every cell of one game starts from in
#: `DoublesEnv.expand`, from the call's seed and the game's ``slot``, ``episode`` and ``decision`` as
#: `observe_open` reports them at the call (``mix_seed`` of the four, in that order).
doubles_cell_seed = _cg.doubles_cell_seed

#: Path of the doubles team pool shipped with the package, the default pool (Showdown set format),
#: all legal in Reg M-D: 2,500 teams of 256 species, all open team sheets from Showdown's M-D doubles
#: games, with stat points chosen by tools/pools/showdown_sheets.py.
DOUBLES_TEAMS: str = os.path.join(os.path.dirname(os.path.abspath(__file__)), "data", "teams_doubles.json")


def doubles_move_action(slot: int, loc: int, mega: bool = False) -> int:
    """Returns the action of move slot `slot` (0..3) at target location `loc` (-2..2), with Mega
    Evolution when `mega`."""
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
    """Runs the hidden-information twin check of the doubles view (see `env/src/doubles/twin.rs`) and
    returns its report."""
    return _cg.doubles_twin_check(str(DOUBLES_TEAMS if teams is None else teams), games, seed, max_steps)


def _pickers(per_seat: bool, picker: Any) -> Optional[tuple]:
    """Checks the `picker` argument: the (seat 0, seat 1) preview pickers of a per-seat environment,
    None for the per-position mode."""
    if not per_seat:
        if picker is not None:
            raise CGError("picker: only with per_seat=True (the per-position mode asks team preview)")
        return None
    if picker is None:
        return ("random", "random")
    if isinstance(picker, str):
        names = (picker, picker)
    else:
        try:
            names = tuple(picker)
        except TypeError:
            names = ()
        if len(names) != 2 or not all(isinstance(n, str) for n in names):
            raise CGError("picker: a built-in player's name, or a pair of names (seat 0, seat 1); got %r" % (picker,))
    for n in names:
        if n not in DOUBLES_BUILTIN_PLAYERS:
            raise CGError("picker: no built-in doubles player %r (%s)" % (n, ", ".join(DOUBLES_BUILTIN_PLAYERS)))
    return names


class DoublesEnv:
    """N doubles games with strict turn-taking: each game waits on exactly one decision (seat, kind,
    position).

    Team preview asks seat 0 then seat 1. In a game turn seat 0's positions come first, then seat 1's, left
    position first. A position with nothing to decide is not asked (fainted with no replacement, not flagged
    in a replace, a Tatsugiri commanding inside its Dondozo, locked into a move or recharging, or left one
    choice by the replace count). Masks follow Showdown's request: a trap by an ability not yet shown,
    or a move disabled by an Imprison not yet shown,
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

    `per_seat=True` selects the per-seat mode of docs/doubles-interface.md (default False: the per-position
    mode above). Each decision is then one seat's pair ``left * 45 + right`` (`doubles_pair`), from the true
    options: a seat is asked only when it has two or more legal pairs, one with a single legal pair is
    filled, and nothing is refused. Team preview is answered by `picker`: a built-in player's name
    (`DOUBLES_BUILTIN_PLAYERS`) for both seats, or a pair of names (seat 0, seat 1); None means "random".
    A game that ends before its first asked decision is counted in ``counters()['unasked']`` (and
    ``'games'``) and the slot draws the next one. Methods whose behaviour depends on the mode say so;
    `masks` and `observe` are per-position only (the per-seat observation is `observe_open`, the legal pairs
    `legal_actions`).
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
        per_seat: bool = False,
        picker: Any = None,
    ):
        path = str(DOUBLES_TEAMS if teams is None else teams)
        rs = None if ruleset is None else str(ruleset)
        pickers = _pickers(bool(per_seat), picker)
        self._e = _cg.DoublesEnv(
            path, games, seed, threads, max_steps, strict_teams, bool(stop_on_unimplemented), rs,
            None if recent is None else int(recent), None if since is None else str(since),
            pickers is not None, pickers,
        )
        self.games = games
        self.seed = seed
        self._per_seat = self._e.per_seat
        errs = self._e.team_errors
        if errs:
            warnings.warn(
                "%s: %d of %d teams not accepted (first: team %d: %s); see DoublesEnv.team_errors, or strict_teams=True to raise"
                % (path, len(errs), len(errs) + self._e.team_count, errs[0][0], errs[0][1]),
                stacklevel=2,
            )

    @property
    def team_errors(self) -> list:
        """Teams in the file that were not accepted: [(index in the file, reason)]."""
        return self._e.team_errors

    @property
    def team_count(self) -> int:
        """Teams accepted (and kept by `recent`/`since`); pool indices are 0..team_count-1."""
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
        """The name of the ruleset the teams were checked against (None: not checked)."""
        return self._e.ruleset

    @property
    def team_warnings(self) -> list:
        """Accepted teams with a warning of the ruleset check: [(index in the file, warning)]."""
        return self._e.team_warnings

    @property
    def threads(self) -> int:
        """Worker threads; results do not depend on it."""
        return self._e.threads

    @threads.setter
    def threads(self, n: int) -> None:
        self._e.threads = n

    @property
    def decisions(self) -> int:
        """Decisions answered over the environment's life."""
        return self._e.decisions

    @property
    def games_done(self) -> int:
        """Games finished over the environment's life."""
        return self._e.games_done

    def __len__(self) -> int:
        return self.games

    def pending(self) -> tuple:
        """Returns each game's pending decision; mode-specific. Per-position: (seat uint8[N], kind
        uint8[N], position uint8[N]). Per-seat:
        (seat uint8[N], kind uint8[N]), kind 1 turn or 2 replace."""
        n = (self.games,)
        if self._per_seat:
            s, k = self._e.pending()
            return _wrap(s, "B", n), _wrap(k, "B", n)
        s, k, p = self._e.pending()
        return _wrap(s, "B", n), _wrap(k, "B", n), _wrap(p, "B", n)

    def masks(self) -> Any:
        """Returns bool[N, 90]: a turn or replace uses the first 45 entries, preview all 90. Per-position mode only
        (CGError in per-seat mode; there `legal_actions` gives a game's legal pairs)."""
        if self._per_seat:
            raise CGError("masks: a per-seat environment has no per-position masks (legal_actions gives the legal pairs)")
        return _wrap(self._e.masks(), "?", (self.games, DOUBLES_N_ACTIONS))

    def legal_actions(self, g: int) -> list:
        """Returns the legal actions of game g's pending decision; mode-specific: per-seat mode gives
        the legal pairs."""
        return self._e.legal_actions(g)

    def act(self, actions: Any) -> None:
        """Answers every game's pending decision with one action per game (per-seat mode: a pair per
        game, 0..2024); CGError on an illegal one before
        any game moves. `labels()` then gives the decision each action answered and whether the game
        refused it."""
        self._labels = self._e.act_labelled(_as_actions(actions))

    def results(self) -> DoublesResults:
        """Returns the games that ended during the last `act` (see `DoublesResults`)."""
        d, w, t, tr, ep, st = self._e.results()
        n = (self.games,)
        return DoublesResults(_wrap(d, "B", n), _wrap(w, "b", n), _wrap(t, "H", n), _wrap(tr, "B", n), _wrap(ep, "Q", n), _wrap(st, "B", n))

    def team_ids(self) -> Any:
        """uint32[N, 2]: pool indices of each game's two teams."""
        return _wrap(self._e.team_ids(), "I", (self.games, 2))

    def builtin_actions(self, name: str, seed: Optional[int] = None, out: Any = None) -> Any:
        """Returns int32[N]: the action built-in doubles player `name` (`DOUBLES_BUILTIN_PLAYERS`) takes at every
        game's pending decision, from that seat's view only. Its source for game g's decision d is seeded
        ``mix_seed(mix_seed(seed, g), d)`` (seed None: the environment's); the same for any thread count.

        Players: ``random`` (uniform over the mask); ``max_damage`` (the highest expected damage, Mega when
        offered); ``tower`` (rules in order after the singles tower: Fake Out on the first turn out, Protect
        against expected lethal hits, KOs counting the partner's chosen damage, Tailwind / Trick Room when
        slower, redirection, Helping Hand, Wide / Quick Guard, ally support, status and setup at high HP,
        else the best attack by expected damage share; preview and replacements by matchup). At a seat's
        right position, ``tower`` reads what its left position chose this turn.

        Mode-specific: in per-seat mode each entry is the pending seat's pair (the player answers the left
        position, then the right one knowing the left choice, both inside the pair mask), its source seeded
        by game, the episode the game was drawn as, and decision."""
        if out is None:
            out = np.empty(self.games, dtype=np.int32) if np is not None else memoryview(bytearray(4 * self.games)).cast("i")
        self._e.builtin_into(name, out, seed)
        return out

    def view(self, g: int, seat: Optional[int] = None) -> dict:
        """Returns what `seat` of game g knows (default: the pending seat), as a plain dict: ``own`` and ``opp``
        sides (``mons`` by roster index, ``conditions``, ``slot_conditions``, ``last``, ``at``), weather,
        terrain, rooms, turn."""
        return self._e.view(g, seat)

    def counters(self) -> dict:
        """Returns the counts since creation. Mode-specific: per-seat mode adds ``unasked`` (games that ended before
        any decision was asked, also in ``games``); there ``asked`` counts seats asked, ``auto`` seats the
        environment filled, and ``refusals`` stays 0."""
        return self._e.counters()

    def snapshot(self, g: int) -> "DoublesSnapshot":
        """Returns an exact copy of game g at its pending decision (any kind: either seat's preview, a turn's left
        position, its right position after the left chose, a replace). Restored with its own source it
        plays on exactly as game g would."""
        return DoublesSnapshot(self._e.snapshot(g))

    def fork(self, g: int, seed: int) -> "DoublesSnapshot":
        """Returns a copy of game g with its own luck from `seed` on: the same position, an independent
        continuation."""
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
        environment with the same settings (`max_steps`, `stop_on_unimplemented`), mode and teams; anything
        else raises CGError. Mode-specific: in per-seat mode a slot can be restored into while its current
        game has not been acted on since it started (once; the restored game counts as acted on)."""
        self._e.restore(slot, game._s, seed)


    def observe(self, out: Any = None, threads: Optional[int] = None) -> "DoublesObs":
        """Returns every game's observation for its pending seat (contracts/MODEL-DOUBLES.md): a `DoublesObs` of
        [N, ...] arrays. `out`: arrays from `new_doubles_obs(N)` (or an earlier result) to write into
        instead of new ones. `threads`: None uses the environment's workers, else that many.
        Per-position mode only (CGError in per-seat mode; its observation is `observe_open`)."""
        if self._per_seat:
            raise CGError("observe: a per-seat environment has no per-position observation (the per-seat observation is observe_open)")
        if out is None:
            out = new_doubles_obs(self.games)
        self._e.observe_into(*out, threads=threads)
        return out

    def observe_open(self, seat: Optional[int] = None, out: Any = None, threads: Optional[int] = None) -> "DoublesOpenObs":
        """Per-seat mode: returns every game's open (perfect-information) observation
        (contracts/MODEL-DOUBLES-OPEN.md), a `DoublesOpenObs` of [N, ...] arrays and the batch entries.
        `seat` None gives each game's pending seat; 0 or 1 that seat in every game, pending or not. `out`:
        arrays from `new_doubles_open_obs(N)` (or an earlier result) to write into instead of new ones.
        `threads`: None uses the environment's workers, else that many. The same arrays for any thread count;
        nothing in the environment changes. A game that ends is restarted, so ``kind`` is 1 or 2 here (255 is
        a finished cell of `DoublesCells.observe_open`; ``doubles_open_check`` accepts it). CGError in
        per-position mode; after a CGError the contents of `out` are undefined."""
        if not self._per_seat:
            raise CGError("observe_open: a per-position environment has no open observation (per_seat=True; per-position mode: observe)")
        if seat is not None and seat not in (0, 1):
            raise CGError("observe_open: seat %r (None, 0 or 1)" % (seat,))
        if out is None:
            out = new_doubles_open_obs(self.games)
        elif not isinstance(out, DoublesOpenObs):
            n = len(out) if isinstance(out, tuple) else None
            what = type(out).__name__ if n is None else "%s of %d arrays" % (type(out).__name__, n)
            raise CGError("observe_open: out is a %s, need a DoublesOpenObs of %d arrays (new_doubles_open_obs(N))" % (what, len(DoublesOpenObs._fields)))
        self._e.observe_open_into(*out, of_seat=seat, threads=threads)
        return out

    def expand(self, pairs0: Any, pairs1: Any, seed: int) -> "DoublesCells":
        """Per-seat mode: plays a table of pairs (docs/doubles-interface.md section 6.1). `pairs0` int32 [N, K0]
        and `pairs1` int32 [N, K1]: each game's candidate pairs for seat 0 and seat 1, -1 padding (numpy arrays
        are read as given, C-contiguous; lists are converted). A game whose row is all -1 on either side is
        skipped. Every other game must wait on a turn decision of either seat, and every candidate must be a
        legal pair of its seat (a seat with one legal pair gets that pair); otherwise CGError before anything
        is played. Each (i, j) of a game with both pairs given is one cell, numbered by game, then i, then j;
        the turn is played in it with both pairs (a choice already made this turn is not used) to the cell's
        next asked decision, or its end. All cells of a game start from the same luck,
        ``doubles_cell_seed(seed, slot, episode, decision)`` of the game's `observe_open` entries.
        The cells' memory is limited to 4 GiB a call (CGError beyond it). Changes nothing in the environment."""
        if not self._per_seat:
            raise CGError("expand: a per-position environment has no cells (per_seat=True)")
        return DoublesCells(self._e.expand(_as_pairs(pairs0, "pairs0"), _as_pairs(pairs1, "pairs1"), _seed64(seed)))

    def labels(self) -> "DoublesLabels":
        """Returns the decisions the last `act` answered: per game the decision id (the observation's
        ``decision``) and whether the game refused the action (the seat is then asked again). In per-seat
        mode decision ids count a game's asked decisions from 0, and nothing is refused."""
        lab = getattr(self, "_labels", None)
        if lab is None:
            raise CGError("labels: no act yet")
        n = (self.games,)
        return DoublesLabels(_wrap(lab[0], "q", n), _wrap(lab[1], "B", n))

    @staticmethod
    def obs_spec() -> dict:
        """Returns the observation's arrays, columns and vocabularies (`doubles_obs_spec`)."""
        return doubles_obs_spec()




def _as_pairs(x: Any, name: str) -> Any:
    """Converts a table argument of `expand`: arrays as given, a list or tuple of rows as int32 [N, K]
    (N or K may be 0; without numpy the checked rows). CGError naming the argument for rows that are not sequences of
    integers, rows of unequal length, or a value outside int32 (the extension checks the rest)."""
    if not isinstance(x, (list, tuple)):
        return x
    try:
        rows = [[operator.index(v) for v in r] for r in x]
    except TypeError as e:
        raise CGError("expand: %s: need a sequence of rows of integers (%s)" % (name, e)) from None
    n, k = len(rows), len(rows[0]) if rows else 0
    for g, r in enumerate(rows):
        if len(r) != k:
            raise CGError("expand: %s: row %d has %d values, row 0 has %d (every row K values)" % (name, g, len(r), k))
        for j, v in enumerate(r):
            if not -(2**31) <= v < 2**31:
                raise CGError("expand: %s row %d column %d: %d outside -1..2024 (-1 pads; a pair is 0..2024)" % (name, g, j, v))
    if np is not None:
        return np.array(rows, dtype=np.int32).reshape(n, k)
    # Without numpy the extension reads the rows themselves (a memoryview cannot have a zero in its shape).
    return rows


def _seed64(seed: Any) -> int:
    """Checks the seed of `expand`: an integer in 0..2**64-1, else CGError."""
    try:
        v = operator.index(seed)
    except TypeError:
        raise CGError("expand: seed %r is not an integer (0..2**64-1)" % (seed,)) from None
    if not 0 <= v < 2**64:
        raise CGError("expand: seed %d outside 0..2**64-1" % v)
    return v


def _wrap1(buf: bytes, fmt: str, n: int) -> Any:
    """Wraps `buf` as a one-axis array of `n` entries (an empty memoryview also for n = 0)."""
    if n == 0 and np is None:
        return memoryview(buf).cast(fmt)
    return _wrap(buf, fmt, (n,))


class DoublesCellOrigin(NamedTuple):
    """Where each cell of a `DoublesCells` came from."""

    game: Any  # int32[C]: the origin game (a cell number of the parent for a child of a child)
    i: Any  # int32[C]: the column of seat 0's pair in its row of pairs0, padding counted
    j: Any  # int32[C]: the column of seat 1's pair in its row of pairs1, padding counted


class DoublesCells:
    """The cells of `DoublesEnv.expand` (docs/doubles-interface.md section 6.1): one copy of a game per
    (i, j), the turn played with both pairs, stopped at its next asked decision (a replace, or the next turn's
    first decision; a turn in which no seat has a choice is played through) or finished. A cell's game never
    restarts. In a cell's observation ``slot`` is the cell number, ``episode`` its origin game's, and
    ``decision`` and ``turn`` go on from the origin game's.

    ``done`` and ``winner`` are copied out at each read: ``done`` 1 for a finished cell (it stays set);
    ``winner`` 0 or 1, -1 for a tie or a truncated cell (the step cap counts from the game's start, or an
    engine problem), and -1 while ``done`` is 0, so read ``done`` first."""

    def __init__(self, c: Any):
        self._c = c

    def __len__(self) -> int:
        return len(self._c)

    @property
    def origin(self) -> DoublesCellOrigin:
        """Where each cell came from (`DoublesCellOrigin`)."""
        g, i, j = self._c.origin
        n = len(self._c)
        return DoublesCellOrigin(_wrap1(g, "i", n), _wrap1(i, "i", n), _wrap1(j, "i", n))

    @property
    def done(self) -> Any:
        """uint8[C], a copy: 1 for a finished cell."""
        return _wrap1(self._c.done, "B", len(self._c))

    @property
    def winner(self) -> Any:
        """int8[C], a copy: 0 or 1; -1 for a tie, a truncated cell, or a cell not finished."""
        return _wrap1(self._c.winner, "b", len(self._c))

    def pending(self) -> tuple:
        """Returns (seat uint8[C], kind uint8[C]): kind 1 turn, 2 replace; a finished cell has seat 0,
        kind 255."""
        s, k = self._c.pending()
        n = len(self._c)
        return _wrap1(s, "B", n), _wrap1(k, "B", n)

    def observe_open(self, seat: Optional[int] = None, out: Any = None, threads: Optional[int] = None) -> "DoublesOpenObs":
        """Returns every cell's open observation, as `DoublesEnv.observe_open`. A finished cell gives zeros with
        ``kind`` 255 and every other entry 0, for either seat, also over what `out` held."""
        if seat is not None and seat not in (0, 1):
            raise CGError("observe_open: seat %r (None, 0 or 1)" % (seat,))
        if out is None and np is None and len(self._c) == 0:
            # A memoryview cannot have a zero in its shape: use one-dimensional empty arrays.
            spec = doubles_open_spec()["arrays"]
            out = DoublesOpenObs(*(memoryview(bytearray()).cast(_FMT[spec[k][1]][0]) for k in DoublesOpenObs._fields))
        if out is None:
            out = new_doubles_open_obs(len(self._c))
        elif not isinstance(out, DoublesOpenObs):
            raise CGError("observe_open: out is a %s, need a DoublesOpenObs (new_doubles_open_obs(C))" % type(out).__name__)
        self._c.observe_open_into(*out, of_seat=seat, threads=threads)
        return out

    def act(self, actions: Any) -> None:
        """Answers the cells' pending decisions, one entry per cell for its pending seat: -1 leaves a cell as it is; an entry for a finished cell
        is ignored; every other must be a legal pair (CGError naming the cell before any cell moves). Each
        cell given a pair runs to its next asked decision or finishes. Answer a cell's replaces this way
        until its kind is 1 or it is finished."""
        if np is None and len(self._c) == 0:
            # An empty array.array has no buffer the extension can read.
            k = len(list(actions))
            if k:
                raise CGError("act: %d actions for 0 cells" % k)
            return
        self._c.act(_as_actions(actions))

    def expand(self, pairs0: Any, pairs1: Any, seed: int) -> "DoublesCells":
        """Runs `DoublesEnv.expand` one level deeper: this object's cells are the games and the child's
        ``origin.game`` numbers them. A finished cell or one at a replace must be skipped with a row of
        all -1; given candidates, it raises CGError."""
        return DoublesCells(self._c.expand(_as_pairs(pairs0, "pairs0"), _as_pairs(pairs1, "pairs1"), _seed64(seed)))


class DoublesSnapshot:
    """A doubles game at its pending decision (`DoublesEnv.snapshot` / `fork`), for `DoublesEnv.restore`."""

    def __init__(self, s: Any):
        self._s = s

    @property
    def pending(self) -> tuple:
        """(seat, kind, position); kind 0 preview, 1 turn, 2 replace. A per-seat save has position 0."""
        return self._s.pending

    @property
    def turn(self) -> int:
        """The battle's turn counter."""
        return self._s.turn

    @property
    def decision(self) -> int:
        """The pending decision's id (per game)."""
        return self._s.decision

    @property
    def steps(self) -> int:
        """Steps played since the game's start (the step cap counts them)."""
        return self._s.steps

    @property
    def team_ids(self) -> tuple:
        """Pool indices of the game's two teams."""
        return self._s.team_ids

    @property
    def seed(self) -> Optional[int]:
        """The seed a fork draws its luck from; None for an exact snapshot."""
        return self._s.seed

    def legal_actions(self) -> list:
        """Returns the legal actions of the pending decision; a per-seat save gives its legal pairs."""
        return self._s.legal_actions()

    def view(self, seat: Optional[int] = None) -> dict:
        """Returns what `seat` knows (default: the pending seat), as `DoublesEnv.view` gives it."""
        return self._s.view(seat)

    def fork(self, seed: int) -> "DoublesSnapshot":
        """Returns a copy with its own luck from `seed` on."""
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
    """What the last `DoublesEnv.act` answered, one entry per game."""

    decision: Any  # int64 [N]: the decision id the action answered
    refused: Any  # uint8 [N]: 1 when the game refused the action


class DoublesOpenObs(NamedTuple):
    """The open observation of one seat per game, each array with a leading N
    (contracts/MODEL-DOUBLES-OPEN.md): the eleven arrays, then the batch entries."""

    rows: Any  # float32 [N, 12, 219]: Pokémon rows, 0..6 ours, 6..12 theirs, roster order
    row_ids: Any  # int32 [N, 12, 11]
    field: Any  # float32 [N, 59]
    positions: Any  # float32 [N, 4, 19]: ours left, ours right, theirs left, theirs right
    pos_rows: Any  # int32 [N, 4]: row at each position, -1 empty
    last: Any  # float32 [N, 12, 8]
    last_ids: Any  # int32 [N, 12, 2]
    context: Any  # float32 [N, 3]: turn, replace with the turn over, replace in the middle of a turn
    actions: Any  # float32 [N, 2, 45, 46]: per own position and single action
    action_ids: Any  # int32 [N, 2, 45]
    pair_mask: Any  # uint8 [N, 45, 45]: legal pairs, left * 45 + right
    seat: Any  # uint8 [N]
    kind: Any  # uint8 [N]: 1 turn, 2 replace (255 a finished cell, every array and other entry 0)
    slot: Any  # int32 [N]
    episode: Any  # uint64 [N]
    decision: Any  # int64 [N]
    turn: Any  # uint16 [N]
    pending: Any  # uint8 [N]
    has_decision: Any  # uint8 [N]


# The extension's raw layout specs, read once at import.
_SPEC = _cg.doubles_obs_spec()
_OPEN_SPEC = _cg.doubles_open_spec()
_FMT = {"float32": ("f", 4), "int32": ("i", 4), "uint8": ("B", 1), "int64": ("q", 8), "uint16": ("H", 2), "uint64": ("Q", 8)}
_EXTRA = [("seat", (), "uint8"), ("kind", (), "uint8"), ("pos", (), "uint8"), ("decision", (), "int64")]


def doubles_obs_spec() -> dict:
    """Returns the doubles observation's layout: ``arrays`` {name: (shape of one decision, dtype, lo, hi,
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
    """Allocates a zeroed array of `shape` and `dtype` (numpy, or a memoryview)."""
    if np is not None:
        return np.zeros(shape, dtype=dtype)
    fmt, size = _FMT[dtype]
    n = 1
    for d in shape:
        n *= d
    return memoryview(bytearray(n * size)).cast(fmt, shape)


def new_doubles_obs(games: int) -> DoublesObs:
    """Allocates arrays for `games` games, to pass as `out=` to `DoublesEnv.observe`."""
    spec = doubles_obs_spec()["arrays"]
    return DoublesObs(*(_zeros((games,) + spec[k][0], spec[k][1]) for k in DoublesObs._fields))


def doubles_open_spec() -> dict:
    """Returns the open observation's layout (contracts/MODEL-DOUBLES-OPEN.md): ``interface`` ("D2"), ``arrays``
    {name: (shape of one observation, dtype, lo, hi, meaning)} in `DoublesOpenObs` order (the batch entries
    last, shape ()), ``columns`` {array: [(name, offset, size, lo, hi, meaning)]} for the float arrays,
    ``move_slot`` [(name, offset, size, lo, hi, meaning)] inside one move slot of ``rows``, ``id_columns``
    [(array, column, vocabulary, meaning)], ``vocab`` {name: size} (``row``: the rows a row id indexes),
    ``types`` (the type order of every type column), ``volatiles`` (the order of the rows' volatile columns)
    and ``hash`` (64-bit FNV-1a, lower-case hex, of all of these without the meanings)."""
    s = _OPEN_SPEC
    columns: dict = {}
    for arr, name, off, size, lo, hi, what in s["columns"]:
        columns.setdefault(arr, []).append((name, off, size, lo, hi, what))
    return {
        "interface": s["interface"],
        "arrays": {a[0]: (tuple(a[1]), a[2], a[3], a[4], a[5]) for a in s["arrays"]},
        "columns": columns,
        "move_slot": [tuple(c) for c in s["move_slot"]],
        "id_columns": list(s["id_columns"]),
        "vocab": dict(s["vocab"]),
        "types": list(s["types"]),
        "volatiles": list(s["volatiles"]),
        "hash": s["hash"],
    }


def new_doubles_open_obs(games: int) -> DoublesOpenObs:
    """Allocates arrays for `games` games, to pass as `out=` to `DoublesEnv.observe_open`."""
    spec = doubles_open_spec()["arrays"]
    return DoublesOpenObs(*(_zeros((games,) + spec[k][0], spec[k][1]) for k in DoublesOpenObs._fields))


def doubles_open_check(obs: Any) -> None:
    """Checks a batch of open observations (a `DoublesOpenObs`, or its nineteen arrays in that order) against
    contracts/MODEL-DOUBLES-OPEN.md: shapes and dtypes, then every observation's values and entries. Raises
    CGError naming the first array that fails; numpy arrays or memoryviews, read-only allowed."""
    arrays = tuple(obs)
    if len(arrays) != len(DoublesOpenObs._fields):
        raise CGError("doubles_open_check: %d arrays, need %d (DoublesOpenObs)" % (len(arrays), len(DoublesOpenObs._fields)))
    _cg.doubles_open_check(*arrays)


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
    "DoublesCellOrigin",
    "DoublesCells",
    "DoublesEnv",
    "DoublesLabels",
    "DoublesObs",
    "DoublesOpenObs",
    "DoublesResults",
    "DoublesSnapshot",
    "STOP_NAMES",
    "doubles_cell_seed",
    "doubles_describe_action",
    "doubles_move_action",
    "doubles_obs_spec",
    "doubles_open_check",
    "doubles_open_spec",
    "doubles_pair",
    "doubles_preview_action",
    "doubles_preview_picks",
    "doubles_twin_check",
    "doubles_unpair",
    "new_doubles_obs",
    "new_doubles_open_obs",
]
