"""The singles batched environment (`BatchEnv`) and per-game search trees (`Game`) over the `_cg`
extension.

Arrays come back as numpy arrays when numpy is installed, else as typed `memoryview`s of the same
shape; neither path does per-element Python work.

One action space of `N_ACTIONS` = 14 for every decision, both players (contracts/MODEL.md section 5):

====== =====================================================================
0..3   move slot i of the active Pokémon
4..7   move slot i with Mega Evolution
8..10  switch to token row 0..2 (ours: rows 0..2, the three picks in pick order)
11..13 never legal
====== =====================================================================

A seat with no real choice (locked into a move, charging, recharging, Struggle only) is not asked. Team
preview is not a decision: each seat's picker answers it (`BatchEnv(picker=...)`), so every observed
decision is a turn (kind 1) or a replace (kind 2). `KIND_PREVIEW` (0) is kept for a live Battle at its
preview request.
"""

from __future__ import annotations

import array
import os
import warnings
from dataclasses import dataclass
from typing import Any, Callable, List, NamedTuple, Optional, Sequence, Tuple

from . import _cg
from .obs import ARRAYS, OPP_SET_ROWS, OppSets, _empty, new_tensors

try:
    import numpy as np
except ImportError:  # the package works without numpy, through memoryviews
    np = None

CGError = _cg.CGError
N_ACTIONS: int = _cg.N_ACTIONS
N_TURN_ACTIONS: int = _cg.N_TURN_ACTIONS
KIND_PREVIEW: int = _cg.KIND_PREVIEW
KIND_TURN: int = _cg.KIND_TURN
KIND_REPLACE: int = _cg.KIND_REPLACE
KIND_NAMES = {KIND_PREVIEW: "preview", KIND_TURN: "turn", KIND_REPLACE: "replace"}

mix_seed = _cg.mix_seed
#: Whether three roster indices are a valid team-preview answer (three different indices 0..5).
picks_ok = _cg.picks_ok

#: Path of the singles team pool shipped with the package, the default pool: 2242 six-Pokémon teams
#: in Showdown's set format (JSON), all legal in Reg M-D. In file order: 427 Reg M-C ladder teams
#: (natures and stat points that contradicted their moves repaired by tools/pools/repair_spreads.py);
#: 100 teams adapted to singles from published Reg M-D doubles team sheets, which carry the Pokémon,
#: items and Megas that M-D added; one published rental team; 341 opponent teams seen on the Reg M-C
#: ladder, whose members never seen in battle carry builds of their species drawn in proportion to
#: how often each was seen. These first 869 are plain undated lists. Then 1347 Reg M-D ladder teams
#: recorded by the live-play client, dated objects ``{"date", "source": "pcsa-ladder", "id", "team",
#: "brings", ...}`` whose members may carry build alternatives (``{"species", "builds",
#: "confirmed"}``); then 26 op.gg teams, dated objects with ``"source": "opgg"`` and ``"weight": 3``.
#: See docs/guide.md, "Dated teams and builds" and "Weighted teams, build alternatives and brings".
#: A team's members are ``t["team"] if isinstance(t, dict) else t``.
TEAMS: str = os.path.join(os.path.dirname(os.path.abspath(__file__)), "data", "teams.json")

_NP_TYPES = {"?": "bool", "B": "uint8", "b": "int8", "H": "<u2", "Q": "<u8", "I": "<u4", "h": "<i2", "i": "<i4", "q": "<i8", "f": "<f4"}


def _wrap(buf: bytes, fmt: str, shape: Tuple[int, ...]) -> Any:
    """Views `buf` as an array of struct format `fmt` and `shape`, without copying."""
    if np is not None:
        return np.frombuffer(buf, dtype=_NP_TYPES[fmt]).reshape(shape)
    return memoryview(buf).cast(fmt, shape)


def _oracle_bytes(oracle: Any, n: int, two: bool) -> Tuple[Optional[bytes], bool]:
    """Converts an oracle argument to ``(mask bytes or None, per seat)``.

    True selects every entry; a sequence or array of N bools selects entries, and with `two` an
    [N, 2] one selects (seat 0, seat 1) of each game. None or False selects none."""
    if oracle is None or oracle is False:
        return None, False
    if oracle is True:
        return b"" * n, False
    if np is not None and isinstance(oracle, np.ndarray):
        a = np.asarray(oracle)
        shape = a.shape
        flat = [bool(x) for x in a.reshape(-1).tolist()]
    else:
        rows = list(oracle)
        if rows and _is_seq(rows[0]):
            shape = (len(rows), len(rows[0]))
            flat = [bool(x) for r in rows for x in r]
            if any(len(r) != shape[1] for r in rows):
                raise ValueError("oracle: rows of different lengths")
        else:
            shape = (len(rows),)
            flat = [bool(x) for x in rows]
    if shape == (n,):
        return bytes(flat), False
    if two and shape == (n, 2):
        return bytes(flat), True
    want = "[%d] or [%d, 2]" % (n, n) if two else "[%d]" % n
    raise ValueError("oracle: shape %s, need %s" % (tuple(shape), want))


def _as_actions(actions: Any) -> Any:
    """Returns `actions` as an int32 or int64 C-contiguous buffer for `act`."""
    if np is not None:
        a = np.asarray(actions)
        if a.dtype not in (np.int32, np.int64) or not a.flags.c_contiguous:
            a = np.ascontiguousarray(a, dtype=np.int64)
        return a
    if isinstance(actions, array.array) and actions.typecode in ("i", "q"):
        return actions
    return array.array("q", actions)


def _minus_ones(n: int) -> Any:
    """Returns an int32[n] filled with -1."""
    if np is not None:
        return np.full(n, -1, dtype=np.int32)
    return memoryview(bytearray(b"\xff" * (4 * n))).cast("i")


class Results(NamedTuple):
    """Games that ended during the last `act`, one entry per game."""

    done: Any  # bool-like uint8[N]
    winner: Any  # int8[N]: 0 or 1; -1 tie or truncated
    turns: Any  # uint16[N]
    truncated: Any  # uint8[N]: stopped at max_steps
    episode: Any  # uint64[N]: the episode that ended (0 based, per game)


class EndedTeams(NamedTuple):
    """The teams of the games that ended during the last `act` (`BatchEnv.ended_teams`)."""

    team_ids: Any  # uint32[N, 2]: pool indices
    team_builds: Any  # int8[N, 2, 6]: build alternative per member, -1 a plain set
    team_ids_str: list  # [(seat 0's id, seat 1's id)] per game, None without one


class Labels(NamedTuple):
    """Training labels (never inputs) of the decisions the last `act` completed, shaped [N, 2, ...] by game
    and seat. A decision is labelled once its step has resolved (both seats of a turn have chosen, a
    replace is in); `decision` matches the `decision` of its observation in `observe_tensors`. Team preview
    is not a decision and has no label.

    Actions are in the shared space of 14 (module docstring), seen from this seat. The opponent's: 0-3 their
    active's (row 3) move slot, 4-7 the same with Mega, 9-10 a switch to the Pokémon of row 4-5 of the
    truth order; where they had no choice, the entry `opp_prior` keeps live (a locked or charging move's
    slot, else 0: Struggle, a recharge, or no opposing action at this step, e.g. our replace alone).

    `opp_true_*` are their three brought by token row in the truth order (index 0 = row 3 = their active),
    in the `OppSets` form, so ``env.labels().opp_sets(seat)`` fed back as `opp_sets` gives exactly the
    oracle observation of that decision (contracts/MODEL.md section 10). Stage 1 of a two-stage model
    predicts them from the plain observation."""

    valid: Any  # uint8: a decision of this seat completed in the last act
    decision: Any  # int64
    refused: Any  # uint8: the State refused it; the seat was asked again (nothing else is labelled)
    own_action: Any  # int8: 0-13
    opp_action: Any  # int8: 0-13; -1 only when refused
    opp_forced: Any  # uint8: the opponent was locked, charging or recharging (0 when it had no action)
    opp_move: Any  # int32: move vocab id chosen or forced; 0 for a switch, a recharge or no action
    opp_shown: Any  # uint8: the battle log showed the choice to this seat
    opp_prior: Any  # float32 [14]: the observation's opp_prior at the decision (an input, repeated)
    opp_true_slot: Any  # int8 [3]: preview slot of each; -1 where no decision was labelled
    opp_true_moves: Any  # int32 [3, 4]: revealed moves in their slots, the rest of the set in the empty ones
    opp_true_item: Any  # int32 [3]: item vocab id (1 holds nothing)
    opp_true_ability: Any  # int32 [3]
    opp_true_nature: Any  # uint8 [3]: index into `NATURES`
    opp_true_points: Any  # uint8 [3, 6]: stat points hp atk def spa spd spe

    def opp_sets(self, seat: Any) -> OppSets:
        """The truth of each game's decision of `seat` (0, 1, or one seat per game, e.g. the observation's
        `seat` array) as `OppSets` [N, ...], ready for ``observe_tensors(opp_sets=...)``. Games where that
        seat has no label (not `valid`, or `refused`) get slot -1: the player's view."""
        true = (self.opp_true_slot, self.opp_true_moves, self.opp_true_item, self.opp_true_ability, self.opp_true_nature, self.opp_true_points)
        n = len(self.valid)
        seats = [int(s) for s in seat] if _is_seq(seat) else [int(seat)] * n
        if len(seats) != n:
            raise ValueError("seat: %d entries for %d games" % (len(seats), n))
        keep = [bool(self.valid[g, seats[g]]) and not self.refused[g, seats[g]] for g in range(n)]
        if np is not None and isinstance(self.valid, np.ndarray):
            gi = np.arange(n)
            si = np.asarray(seats, dtype=np.int64)
            out = [np.ascontiguousarray(a[gi, si]) for a in true]
            out[0][~np.asarray(keep, dtype=bool)] = -1
            return OppSets(*out)
        out = []
        for a in true:
            m = memoryview(a)
            per = m.nbytes // (2 * n) if n else 0
            raw = m.cast("B")
            buf = bytearray(per * n)
            for g in range(n):
                s = seats[g]
                buf[g * per : (g + 1) * per] = raw[(2 * g + s) * per : (2 * g + s + 1) * per]
            out.append(memoryview(buf).cast(m.format, (n,) + tuple(m.shape[2:])))
        slot = out[0]
        for g in range(n):
            if not keep[g]:
                for k in range(3):
                    slot[g, k] = -1
        return OppSets(*out)


@dataclass
class Outcome:
    """One outcome of a step: its probability (a sample's weight), the forced path that reproduces it, and
    the game after it. `leaves`: how many enumerated leaves (or sampled draws) were merged into it."""

    p: float
    path: list
    game: "Game"
    leaves: int = 1


@dataclass
class Outcomes:
    """The outcomes of one step (`Game.outcomes` or `Game.sample`) and how complete the list is."""

    outcomes: list
    covered: float  # probability of the outcomes listed (1 unless capped)
    capped: bool
    leaves: int  # replays run (draws for `Game.sample`)
    sampled: bool = False  # from `Game.sample`: `p` is the share of the draws


class Readout(NamedTuple):
    """Both sides' Pokémon from the State, by side and team slot (the picks, lead first; switch action
    8 + i is slot i)."""

    hp: Any  # float32 [2, 3]: HP fraction
    fainted: Any  # uint8 [2, 3]
    status: Any  # uint8 [2, 3]: 0 none, 1 brn, 2 par, 3 slp, 4 frz, 5 psn, 6 tox
    active: Any  # int8 [2]: the slot on the field, -1 none (fainted and not yet replaced)


#: `kind` of a seat with no open request in `Game.tensors` and `Game.battle`.
KIND_NONE: int = _cg.KIND_NO_REQUEST

#: What a Game built from a live Battle (`game_from_battle`, `Session.game`) cannot know: (piece, rule used).
UNKNOWN: list = list(_cg.GAME_UNKNOWN)


class Game:
    """One game for trees: both seats choose together and the engine resolves the step.

    Actions are turn/replace actions 0..10, or None for a seat with no decision; `masks()` (the State's)
    says what `step` accepts.

    A Game with views (`has_views`: from `BatchEnv.snapshot/fork(..., views=True)` or `game_from_battle`)
    carries each seat's Battle: what that seat knew when the Game was taken plus the rows of every step
    since, delivered as the environment it came from delivers them (`replace_before_rows`). `battle(seat)`
    and `tensors(seat)` are then what `BatchEnv` shows that seat had it played the same actions with the
    same random outcomes. The rows are emitted lazily, when a view is first asked for after steps.
    """

    __slots__ = ("_g", "last_opp_sets_fallbacks")

    def __init__(self, g: Any):
        self._g = g
        #: The `opp_sets` fallbacks of the last `tensors` call (0 without `opp_sets`).
        self.last_opp_sets_fallbacks = 0

    @property
    def turn(self) -> int:
        """The battle's turn counter."""
        return self._g.turn

    @property
    def ended(self) -> bool:
        """Whether the game has ended."""
        return self._g.ended

    @property
    def winner(self) -> Optional[int]:
        """0 or 1 once ended; None while playing or for a tie."""
        return self._g.winner

    @property
    def has_views(self) -> bool:
        """Whether the Game carries each seat's Battle (see the class docstring)."""
        return self._g.has_views

    @property
    def restorable(self) -> bool:
        """Whether `BatchEnv.restore` takes it: from ``BatchEnv.snapshot(g, views=True)`` (or its
        `snapshot`/`fork`), not stepped."""
        return self._g.restorable

    def kinds(self) -> Tuple[int, int]:
        """Each seat's decision: 1 turn, 2 replace, -1 none."""
        return self._g.kinds()

    def masks(self) -> Any:
        """bool[2, 14]: each seat's legal actions (the State's); 11..13 are never legal. `step` takes 0..10."""
        return _wrap(self._g.masks(), "?", (2, N_ACTIONS))

    def snapshot(self) -> "Game":
        """An exact copy: same seed state, same continuation."""
        return Game(self._g.snapshot())

    def fork(self, seed: int) -> "Game":
        """A copy with its own seed: same State, independent continuation."""
        return Game(self._g.fork(seed))

    def step(self, a0: Optional[int], a1: Optional[int]) -> None:
        """Resolves one step with seat 0's and seat 1's actions (None for a seat with no decision)."""
        self._g.step(a0, a1)

    def step_forced(self, a0: Optional[int], a1: Optional[int], path: Sequence[int]) -> None:
        """One step with every random event forced from `path` (an `Outcome.path`)."""
        self._g.step_forced(a0, a1, list(path))

    def outcomes(self, a0: Optional[int], a1: Optional[int], merge: bool = True, max_branches: int = 100_000) -> Outcomes:
        """Every outcome of the next step with these actions, with its probability. Children keep the
        views (built on first use from this Game's views and the outcome's path; a merged outcome follows
        its kept path)."""
        lst, covered, capped, leaves = self._g.outcomes(a0, a1, merge, max_branches)
        return Outcomes([Outcome(p, path, Game(g), n) for p, path, n, g in lst], covered, capped, leaves)

    def sample(self, a0: Optional[int], a1: Optional[int], n: int, seed: int = 0, merge: bool = True) -> Outcomes:
        """`n` independent outcomes of the next step drawn with the engine's probabilities (draw k seeded
        ``mix_seed(seed, k)``), for steps too large to enumerate. Each draw weighs 1/n; with `merge`, draws
        with equal States are one outcome whose `p` is their share and `leaves` their count. `path`
        reproduces an outcome with `step_forced`; children keep the views as in `outcomes`."""
        lst, covered, capped, leaves = self._g.sample(a0, a1, n, seed, merge)
        return Outcomes([Outcome(p, path, Game(g), k) for p, path, k, g in lst], covered, capped, leaves, True)

    def same_state(self, other: "Game") -> bool:
        """Whether both games hold the same State (seed state not compared)."""
        return self._g.same_state(other._g)

    def battle(self, seat: int) -> Any:
        """What `seat` knows now: its `Battle`, with its open request's kind, decision and mask (kind
        `KIND_NONE`, decision -1 and an empty mask when it has none: not deciding, locked, already
        answered at the fork, or the game ended). Raises CGError without views."""
        return self._g.battle(seat)

    def tensors(self, seat: int, damage: bool = True, oracle: bool = False, opp_sets: Optional[OppSets] = None, return_fallbacks: bool = False) -> Any:
        """`seat`'s observation (`champions_gym.Tensors` of one game: no N axis; seat, kind and decision
        are ints). For a seat with an open request: exactly what `BatchEnv.observe_tensors` gives it.
        Otherwise its Battle as it last saw it, observed as for a turn, with `mask` 0, kind `KIND_NONE`
        and decision -1. `oracle`: as in `BatchEnv.observe_tensors` (CGError for a Game from
        `game_from_battle`, whose opposing team is not known). `opp_sets`: one game's `OppSets` (no N
        axis) as the truth, where `oracle` is off; its fallbacks go to `last_opp_sets_fallbacks`, and with
        `return_fallbacks` the call returns ``(tensors, fallbacks)``."""
        from .obs import Tensors

        parts = [_empty(k, ()) for k in ARRAYS]
        kw = {} if opp_sets is None else {"opp_sets": tuple(opp_sets)}
        seat_, kind, decision, fb = self._g.tensors_into(seat, *parts, damage=damage, oracle=bool(oracle), **kw)
        self.last_opp_sets_fallbacks = int(fb)
        t = Tensors(*parts, seat_, kind, decision)
        return (t, int(fb)) if return_fallbacks else t

    def readout(self) -> Readout:
        """The State's HP fractions, faints, statuses and active slots for both sides (`Readout`)."""
        hp, fainted, status, active = self._g.readout()
        return Readout(_wrap(hp, "f", (2, 3)), _wrap(fainted, "B", (2, 3)), _wrap(status, "B", (2, 3)), _wrap(active, "b", (2,)))


def game_tensors(
    games: Sequence[Game], seats: Sequence[int], out: Any = None, threads: int = 1, damage: bool = True, oracle: Any = False,
    opp_sets: Optional[OppSets] = None, set_fallbacks: Any = None,
) -> Any:  # fmt: skip
    """The observations of ``(games[i], seats[i])`` as one batch: a `Tensors` of [N, ...] arrays (N =
    len(games)), each entry what `Game.tensors` gives. `out`: arrays from `new_tensors(N)` to write into.
    The views are built first, under the GIL; the arrays are written without it, on `threads` threads.
    `oracle`: True, or N bools: those entries get the oracle observation (`BatchEnv.observe_tensors`).
    `opp_sets`: `OppSets` [N, ...] for the other entries (slot -1: none); `set_fallbacks`: a writable
    int32[N] that receives each entry's fallback count."""
    n = len(games)
    if out is None:
        out = new_tensors(n)
    mask, _ = _oracle_bytes(oracle, n, False)
    kw = {}
    if opp_sets is not None:
        kw["opp_sets"] = tuple(opp_sets)
    if set_fallbacks is not None:
        kw["set_fallbacks"] = set_fallbacks
    _cg.games_tensors_into([g._g for g in games], [int(x) for x in seats], *out, threads=threads, damage=damage, oracle=mask, **kw)
    return out


#: Names of the built-in rulesets (data/rulesets/).
RULESETS: list = list(_cg.RULESETS)
#: The built-in singles ruleset (the singles `BatchEnv` and `check_teams` default to no ruleset check).
DEFAULT_SINGLES_RULESET: str = _cg.DEFAULT_SINGLES_RULESET


def check_teams(
    path_or_text: str,
    ruleset: Optional[str] = None,
    recent: Optional[int] = None,
    since: Optional[str] = None,
    dates: bool = False,
    details: bool = False,
) -> tuple:
    """Reads a teams file without building an environment: ``(accepted, [(index in the file, reason), ...])``.
    `path_or_text` is a path, or the JSON text itself when it starts with ``[``. `ruleset` (a name in
    `RULESETS` or a ruleset file's path) also checks each team against it; None (default) only reads them.
    A team is a list of six sets or an object ``{"date", "source", "id", "team"}`` (docs/guide.md,
    "Dated teams and builds");
    `recent` (the N most recent teams by date) and `since` ("YYYY-MM-DD") keep only those, as `BatchEnv`
    does (`accepted` counts the teams kept). ``dates=True`` adds a third item, the dates read over the teams
    kept: ``{"dated", "undated", "first", "last", "filtered"}`` (`first`/`last` None when none is dated,
    `filtered` the accepted teams the filter left out). ``details=True`` adds one more item (after the dates
    when both are asked): what the teams kept hold beyond their sets (docs/guide.md, "Weighted teams,
    build alternatives and brings"): ``{"weighted": any team gives a weight, "alternatives": teams with build
    alternatives, "brings": teams with recorded brings}``."""
    n, errs, info = _cg.check_teams(
        str(path_or_text),
        None if ruleset is None else str(ruleset),
        None if recent is None else int(recent),
        None if since is None else str(since),
    )
    info = dict(info)
    more = {k: info.pop(k) for k in ("weighted", "alternatives", "brings")}
    out = (n, errs) + ((info,) if dates else ()) + ((more,) if details else ())
    return out


def team_problems(path_or_text: str, ruleset: str) -> list:
    """Every problem of each team under `ruleset`, as tools/data/check_team.py reports them: one list of
    ``(kind, what)`` per team; kinds starting with "warning" do not reject the team."""
    return _cg.team_problems(str(path_or_text), str(ruleset))


def _is_seq(x: Any) -> bool:
    """Whether `x` is a sized sequence other than a string or bytes."""
    return not isinstance(x, (str, bytes)) and hasattr(x, "__len__")


def _team_weights(w: Any) -> Optional[list]:
    """Converts None, one sequence, or two sequences of weights to None or a list of float lists."""
    if w is None:
        return None
    try:
        rows = list(w)
        if rows and all(_is_seq(x) for x in rows):
            return [[float(v) for v in x] for x in rows]
        return [[float(v) for v in rows]]
    except (TypeError, ValueError) as e:
        raise ValueError("team_weights: need numbers, one per team in the file (%s)" % e) from None


def _zeros_i32(n: int) -> Any:
    """Returns an int32[n] of zeros."""
    if np is not None:
        return np.zeros(n, dtype=np.int32)
    return memoryview(bytearray(4 * n)).cast("i")


def _one_picker(p: Any) -> Tuple[Optional[str], Optional[Callable[[Any], Any]]]:
    """Splits one seat's picker into (name for the extension, Python callable or None)."""
    if p is None or isinstance(p, str):
        if p == "manual":
            raise ValueError("picker: 'manual' is internal; give a callable picker(battle) -> three roster indices")
        return p, None
    name = getattr(p, "name", None)
    rust = getattr(p, "_p", None)
    if isinstance(name, str) and rust is not None and isinstance(rust, _cg.RustPlayer):
        return name, None  # a BuiltinPlayer: its name, batched in Rust
    tp = getattr(p, "teampreview", None)
    if callable(tp) and not isinstance(p, type):
        return "manual", tp
    if callable(p):
        return "manual", p
    raise ValueError("picker: None, 'random', a built-in player's name, a callable picker(battle), or a pair of them (got %r)" % (p,))


def _pickers(picker: Any) -> Tuple[Any, List[Optional[Callable[[Any], Any]]]]:
    """Returns the extension's picker argument and each seat's Python callable (None where Rust
    answers)."""
    if isinstance(picker, (tuple, list)):
        if len(picker) != 2:
            raise ValueError("picker: a pair has %d entries (one per seat)" % len(picker))
        a, b = _one_picker(picker[0]), _one_picker(picker[1])
        return (a[0], b[0]), [a[1], b[1]]
    name, f = _one_picker(picker)
    return name, [f, f]


class BatchEnv:
    """N games with strict turn-taking: each game waits for exactly one decision (seat, kind).

    A game that ends is reported by `results()` after that `act` and restarts with new teams drawn from the
    pool. `teams` is a teams.json path (None: the pool shipped with the package, `TEAMS`); `team_mode` is
    "real" (the sets as written) or "stage3" (No Ability, no item, stage-3 moves).
    `rule` is "battle" (the default: each seat's legal actions come from its own Battle; a seat locked
    into a move is not asked; an order the State refuses is refused and the seat asked again) or "state"
    (the State's options, every deciding seat asked; for comparison).

    `ruleset`: None (default) only reads the teams, so any readable pool works (synthetic teams, stat
    points above 32). A name in `RULESETS` (e.g. "regmd-singles") or a ruleset file's path (data/rulesets/)
    makes each team pass it (legal species, moves, items and abilities, learnsets, Species and Item Clause,
    stat points) to be used. A doubles ruleset is refused.

    Teams that cannot be read (not six valid sets) or fail the ruleset are dropped with one `warnings.warn`;
    `team_errors` lists them as (index in the file, reason). `strict_teams=True` raises ValueError instead.
    Pool indices (`team_ids`) number the accepted teams 0..team_count-1; `team_file_index[i]` is pool
    team i's index in the file.

    A team in the file is a list of six sets, or an object ``{"date": "2026-12-05", "source": ...,
    "id": ..., "team": [six sets]}`` (`date` an ISO date or date-time; a list is undated, oldest).
    `recent=N` keeps only the N most recent accepted teams (latest date first, ties in file order, undated
    last) and `since="YYYY-MM-DD"` those dated on or after that day (both: `since`, then the N most recent);
    the teams left out are counted in `team_filtered`, and `team_dates` gives each pool team's date. Pool
    indices number the teams kept; `team_weights` stay one per team in the file. Without `recent` and
    `since` every accepted team is in the pool.

    A team object may also carry (docs/guide.md, "Weighted teams, build alternatives and brings") a
    ``"weight"`` (a number >= 0, default 1): without `team_weights` the pool draws in proportion to the
    file's weights over the teams kept by `recent`/`since` (weight 0: kept, never drawn; all equal: drawn
    uniformly, as a file without them; kept weights that cannot give two different teams, or sum to 0,
    raise CGError). `team_weights` replaces them (never multiplies; the file's weights are then not
    checked at all, so it works on a file whose own weights are all 0). A member may carry build alternatives
    ``{"species", "builds": [{...set..., "share": f}, ...], "confirmed": {...}}``: each game draws one
    build per member jointly, every combination with six distinct items weighted by the product of its
    shares, from the game's episode seed (`team_builds`). ``"brings"`` records the battles the team was
    seen in, for ``picker="observed"``.

    `team_weights`: None draws both teams of a game uniformly (two different teams). Otherwise one
    sequence of non-negative weights, one per team in the file (weights of dropped teams are ignored),
    for both seats; or two sequences ``(w_agent, w_other)``: each game's agent seat (`agent_seat`) draws
    from `w_agent`, then the other seat from `w_other` without the agent's team. The two teams of a game
    are always different, so the agent's draw follows its weights exactly and the other seat's is its
    weights given that. Draws are exact (cumulative table, one 53-bit uniform each), come from the
    game's episode seed, and do not depend on `threads`. Weights change the random stream; without them
    the draws are the uniform draws described above. `team_weights` that cannot give two different
    teams raise ValueError (the file's own ``"weight"``s that cannot: CGError, above).

    `agent_seat`: 0, 1, or one 0/1 per game: the learner's seat in that game. It decides which seat
    draws from `w_agent` and which seat `act(..., opponent=...)` leaves to the learner. ``[g % 2 for g in
    range(games)]`` balances seats.

    `replace_before_rows` (default False): each step's rows reach the seats' Battles at once, so a replace
    decision sees the turn that led to it. True is the live order: a seat's battle-log rows reach its
    Battle only at its next turn request (or the game's end), so at a replace request the Battle, the
    observation and the mask do not yet hold the rows of that turn, as in the live game
    (contracts/LIVE.md rule 18, contracts/MODEL.md section 1).

    `picker`: who answers team preview (never a decision of the model; contracts/MODEL.md section 4).
    None or "random" (default): three seeded random picks (from `seed`, the game index, the episode and the
    seat; the same for any `threads`). A built-in player's name (`BUILTIN_PLAYERS`, or a `BuiltinPlayer`):
    its `teampreview`, run in Rust. A callable ``picker(battle) -> three roster indices 0..5, lead first``
    (the `Player.teampreview` signature, so a Player's bound method or a Player object works): called in
    Python with the seat's `Battle` at preview. ``"observed"``: the team's recorded brings (one recorded
    battle drawn uniformly, so a three and its lead come as often as they were seen), completed from the
    fallback's picks when fewer than three were seen, and led by the fallback's lead among them when that
    battle's lead is null; the fallback is seeded random picks, or a built-in player's with ``"observed:NAME"``
    (e.g. ``"observed:tower"``); a team with no recorded brings takes the fallback's picks exactly.
    Or a pair ``(seat 0's, seat 1's)`` of these. Preview is answered inside the constructor and every
    `act`, so `observe_tensors`, `masks` and `act` only ever see turn and replace decisions. A callable's picks that are not three different indices 0..5 raise
    ValueError.

    A callable picker that raises (or gives bad picks) inside `act` lets the exception propagate once
    that act's steps are done: the picks made before the failure are kept, and the games still at preview
    are asked again (the same picker, the same Battles) at the start of the next `act`, `observe`,
    `observe_tensors`, `masks`, `pending`, `legal_actions` or `builtin_actions*`, which raises again if the
    picker fails again. So after catching the error the environment is used as before. In the constructor
    the exception propagates and no environment is made.
    """

    def __init__(
        self,
        teams: Optional[str],
        games: int,
        seed: int = 0,
        team_mode: str = "real",
        max_steps: int = 1000,
        rule: str = "battle",
        threads: int = 1,
        strict_teams: bool = False,
        team_weights: Any = None,
        agent_seat: Any = 0,
        replace_before_rows: bool = False,
        ruleset: Optional[str] = None,
        picker: Any = None,
        recent: Optional[int] = None,
        since: Optional[str] = None,
    ):
        path = str(TEAMS if teams is None else teams)
        seats = [int(x) for x in agent_seat] if _is_seq(agent_seat) else [int(agent_seat)] * games
        names, self._pickers = _pickers(picker)
        self._e = _cg.BatchEnv(
            path,
            games,
            seed,
            team_mode,
            max_steps,
            rule,
            threads,
            strict_teams,
            _team_weights(team_weights),
            seats,
            bool(replace_before_rows),
            None if ruleset is None else str(ruleset),
            names,
            None if recent is None else int(recent),
            None if since is None else str(since),
        )
        self.games = games
        self.rule = rule
        self.replace_before_rows = bool(replace_before_rows)
        #: int32[N]: the `opp_sets` fallbacks of each game in the last `observe_tensors` (0 without
        #: `opp_sets`).
        self.last_opp_sets_fallbacks = _zeros_i32(games)
        self._previews_open = False
        self._resolve_previews()
        errs = self._e.team_errors
        if errs:
            warnings.warn(
                "%s: %d of %d teams not accepted (first: team %d: %s); see BatchEnv.team_errors, or strict_teams=True to raise"
                % (path, len(errs), self._e.team_file_count, errs[0][0], errs[0][1]),
                stacklevel=2,
            )

    def _resolve_previews(self) -> None:
        """Answers every game waiting at team preview with its seat's Python picker (Rust answers the rest),
        until none waits. If a picker raises or gives bad picks, the picks already made are given, the error
        propagates and `_previews_open` stays set, so the next call that needs the games asks again."""
        if self._pickers[0] is None and self._pickers[1] is None:
            return
        self._previews_open = True
        while True:
            gb, sb = self._e.previews()
            k = len(sb)
            if not k:
                self._previews_open = False
                return
            games = array.array("q", gb)
            picks = array.array("q")
            try:
                for i in range(k):
                    g, s = int(games[i]), int(sb[i])
                    f = self._pickers[s]
                    if f is None:  # cannot happen: a Rust picker never leaves a game at preview
                        raise CGError("game %d waits at preview on seat %d, which has no Python picker" % (g, s))
                    r = f(self._e.battle(g, s))
                    try:
                        p = tuple(int(x) for x in r)
                    except TypeError:
                        p = ()
                    if len(p) != 3 or not picks_ok(p):
                        raise ValueError("picker of seat %d gave %r for game %d: need three different roster indices 0..5, lead first" % (s, r, g))
                    picks.extend(p)
            except BaseException:
                n = len(picks) // 3
                if n:  # keep the answers given before the failure
                    self._e.pick(games[:n], picks)
                raise
            self._e.pick(games, picks)

    def _ready(self) -> None:
        """Finishes a team preview a picker's exception left open (see the class docstring)."""
        if self._previews_open:
            self._resolve_previews()

    @property
    def picker(self) -> Tuple[Any, Any]:
        """Each seat's picker: "random", a built-in name, or the Python callable."""
        names = self._e.picker
        return tuple(self._pickers[s] if self._pickers[s] is not None else names[s] for s in (0, 1))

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
        """For each pool index, the team's date (an ISO date or date-time string; None: undated)."""
        return self._e.team_dates

    @property
    def team_filtered(self) -> int:
        """Accepted teams the date filter (`recent`, `since`) left out (0 without one)."""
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
    def team_file_count(self) -> int:
        """Teams in the file, accepted or not."""
        return self._e.team_file_count

    @property
    def team_file_index(self) -> list:
        """For each pool index, the team's index in the file (the identity when nothing was dropped)."""
        return self._e.team_file_index

    @property
    def team_id_list(self) -> list:
        """Per pool index, the team object's ``"id"`` (None for a plain list or an object without one)."""
        return self._e.team_id_list

    @property
    def team_file_weights(self) -> Optional[list]:
        """Per team in the file, its own ``"weight"`` (1 where not given); None when no team gives one."""
        return self._e.team_file_weights

    @property
    def agent_seat(self) -> Any:
        """uint8[N]: each game's agent seat."""
        return _wrap(self._e.agent_seat(), "B", (self.games,))

    def builtin_actions(self, name: str, seed: Optional[int] = None, out: Any = None, games: Any = None) -> Any:
        """Returns int32[N]: for every game, the action (0..10) that built-in player
        `name` (one of `BUILTIN_PLAYERS`) takes at the pending decision: the same Battle and the
        same answer as ``BuiltinPlayer(name, s).action_for(env.battle(g))`` with
        ``s = mix_seed(mix_seed(seed, g), env.battle(g).decision)``. `seed` None uses the environment's
        seed. Computed in Rust on the environment's workers; the same for any thread count. `out`: a
        writable int32 or int64 array of length N to write into (returned).

        `games`: game indices (any int sequence or array, any order, none twice). Only those games are
        computed, balanced by game over the workers, at about ``len(games) / N`` of the cost; each gets
        the same action as the call without `games`. Only their entries of `out` are written; without
        `out`, the int32[N] result holds -1 at the other games. A bad index raises ValueError before
        anything is computed. Built-in players keep nothing between decisions, so a game left out of a
        call is as if that call had not happened."""
        self._ready()
        if games is None:
            if out is None:
                out = np.empty(self.games, dtype=np.int32) if np is not None else memoryview(bytearray(4 * self.games)).cast("i")
            self._e.builtin_into(name, out, seed)
            return out
        if out is None:
            out = _minus_ones(self.games)
        self._e.builtin_into(name, out, seed, _as_actions(games))
        return out

    def builtin_actions_multi(self, names: Sequence[str], player: Any, seed: Optional[int] = None, out: Any = None) -> Any:
        """Returns int32[N]: game g takes built-in player ``names[player[g]]`` (`player`: N ints; -1 skips the
        game), in one pass over the workers balanced by game: the same actions as
        ``builtin_actions(names[k], seed, games=<the games with player k>)`` for each k. `out` as in
        `builtin_actions` with `games` (skipped games untouched; without `out`, -1 there). An unknown
        name or an index outside -1..len(names)-1 raises before anything is computed."""
        self._ready()
        if out is None:
            out = _minus_ones(self.games)
        self._e.builtin_multi_into(list(names), _as_actions(player), out, seed)
        return out

    @property
    def threads(self) -> int:
        """Worker threads `act` and `observe_tensors` step the games on; the results do not depend on it."""
        return self._e.threads

    @threads.setter
    def threads(self, n: int) -> None:
        self._e.threads = n

    def battle(self, g: int, seat: Optional[int] = None) -> Any:
        """What the pending seat of game g (or `seat`) knows: its `Battle`, read-only."""
        return self._e.battle(g, seat)

    def counters(self) -> Tuple[int, int, int]:
        """(refusals, decisions that fell back to the State's options, seats not asked while locked)."""
        return self._e.counters()

    def replace_counters(self) -> Tuple[int, int, int]:
        """(replace requests asked, of those asked before rows the seat had not been given, events held back)."""
        return self._e.replace_counters()

    def unimplemented(self) -> dict:
        """Effects the engine has no code for, noted since creation: ``games`` (games where one was noted),
        ``steps`` (steps that noted one) and ``effects`` {"move <id> at <hook>": games}. Such an effect is
        played as if absent (a new regulation's move without engine code plays as a plain move); this only
        counts it. Zero for the shipped pool (`TEAMS`)."""
        g, s, e = self._e.unimplemented()
        return {"games": g, "steps": s, "effects": dict(e)}

    def __len__(self) -> int:
        return self.games

    @property
    def decisions(self) -> int:
        """Decisions answered over the environment's life, all games and seats."""
        return self._e.decisions

    @property
    def games_done(self) -> int:
        """Games finished over the environment's life."""
        return self._e.games_done

    def pending(self) -> Tuple[Any, Any]:
        """Returns each game's pending decision as (seat uint8[N], kind uint8[N])."""
        self._ready()
        s, k = self._e.pending()
        return _wrap(s, "B", (self.games,)), _wrap(k, "B", (self.games,))

    def masks(self) -> Any:
        """bool[N, 14]: what `act` accepts for each game's pending decision (11..13 never)."""
        self._ready()
        return _wrap(self._e.masks(), "?", (self.games, N_ACTIONS))

    def observe(self) -> Tuple[Any, Any, Any]:
        """Returns (seat, kind, masks), as `pending` and `masks` give them, in one call."""
        self._ready()
        s, k, m = self._e.observe()
        n = self.games
        return _wrap(s, "B", (n,)), _wrap(k, "B", (n,)), _wrap(m, "?", (n, N_ACTIONS))

    def observe_tensors(
        self, out: Any = None, threads: Optional[int] = None, damage: bool = True, oracle: Any = None, opp_sets: Optional[OppSets] = None
    ) -> Any:
        """Every game's observation for its pending seat: a `Tensors` of [N, ...] arrays (see
        `champions_gym.obs`). `out`: arrays from `new_tensors(N)` (or an earlier result) to write into
        instead of new ones. `threads`: None uses the environment's workers, else that many threads.

        `oracle`: True, bool[N] (the pending seat of game g) or bool[N, 2] (seat s of game g, used when
        s is pending). Those entries are observed as if the opponent's brought team had been seen in
        full from the start: the same arrays with every -1 and every unseen row filled from the truth
        (ids, stats, damage, speed and turn order, `opp_prior` exact). `mask`, the decision block and
        the labels are unchanged, and nothing is kept (docs/guide.md, "Oracle observation and
        `opp_sets`").

        `opp_sets`: `OppSets` [N, ...] (`new_opp_sets(N)`, a stage-1 model's output, or
        ``labels.opp_sets(seat)``) used as the truth for the games the oracle leaves off; a game whose
        slots are all -1 gets the player's view. Revealed facts always win; a value that is illegal or
        contradicts what was shown falls back and is counted in `last_opp_sets_fallbacks` (int32[N]). The true
        sets give exactly the oracle arrays, with no fallback."""
        self._ready()
        if out is None:
            out = new_tensors(self.games)
        mask, per_seat = _oracle_bytes(oracle, self.games, True)
        kw = {"set_fallbacks": self.last_opp_sets_fallbacks}
        if mask is not None:
            kw.update(oracle=mask, oracle_per_seat=per_seat)
        if opp_sets is not None:
            kw["opp_sets"] = tuple(opp_sets)
        self._e.observe_into(*out, threads=threads, damage=damage, **kw)
        return out

    def act(self, actions: Any, opponent: Optional[str] = None, opponent_seed: Optional[int] = None) -> None:
        """One action per game (any int sequence or array of length N), each 0..13 inside the game's
        `mask` (11..13 are never legal). Raises CGError on an illegal one before any game moves. Games that
        end restart, and their team preview is answered by the pickers before `act` returns.

        `opponent`: a built-in player's name. Each game still waits on one seat; where that seat is not
        the game's `agent_seat`, the game takes the built-in player's action (as `builtin_actions(opponent,
        opponent_seed)` gives it, computed in Rust for those games only) and its entry in `actions` is
        ignored (any int). A batch where some games wait on the learner and some on the opponent is
        driven by one call: observe,
        fill `actions` for the games with ``seat == agent_seat`` (the others' rows are the opponent's
        observations), act. Results and labels are as without `opponent`; the learner's labels are
        ``labels()[g, agent_seat[g]]``.

        A picker that raises here leaves the error to propagate after the steps (see the class docstring)."""
        self._ready()
        self._e.act(_as_actions(actions), opponent, opponent_seed)
        self._resolve_previews()

    def results(self) -> Results:
        """Returns the games that ended during the last `act` (see `Results`)."""
        d, w, t, tr, ep = self._e.results()
        n = (self.games,)
        return Results(_wrap(d, "B", n), _wrap(w, "b", n), _wrap(t, "H", n), _wrap(tr, "B", n), _wrap(ep, "Q", n))

    def labels(self) -> Labels:
        """Labels of the decisions the last `act` completed (see `Labels`)."""
        n = (self.games, 2)
        v, d, r, oa, pa, pf, pm, ps, pr, ts, tm, ti, ta, tn, tp = self._e.labels()
        k = (OPP_SET_ROWS,)
        return Labels(
            _wrap(v, "B", n), _wrap(d, "q", n), _wrap(r, "B", n), _wrap(oa, "b", n), _wrap(pa, "b", n),
            _wrap(pf, "B", n), _wrap(pm, "i", n), _wrap(ps, "B", n), _wrap(pr, "f", n + (N_ACTIONS,)),
            _wrap(ts, "b", n + k), _wrap(tm, "i", n + k + (4,)), _wrap(ti, "i", n + k), _wrap(ta, "i", n + k),
            _wrap(tn, "B", n + k), _wrap(tp, "B", n + k + (6,)),
        )

    def team_ids(self) -> Any:
        """uint32[N, 2]: pool indices of each game's two teams."""
        return _wrap(self._e.team_ids(), "I", (self.games, 2))

    def team_builds(self) -> Any:
        """int8[N, 2, 6]: per game and seat, the build alternative drawn for each member of its team (the
        index into the member's ``"builds"``; -1 for a plain set)."""
        self._ready()
        return _wrap(self._e.team_builds(), "b", (self.games, 2, 6))

    def team_ids_str(self) -> list:
        """Per game, (seat 0's, seat 1's) team object ``"id"`` (None for a team without one)."""
        self._ready()
        return self._e.team_ids_str()

    def ended_teams(self) -> "EndedTeams":
        """The teams of the games that ended during the last `act` (where `results().done`), as they were
        played (a game that ends restarts at once with new teams, so `team_ids`/`team_builds` already show
        the next one): pool indices, build alternatives and ids; zeros, -1 and None for the other games."""
        ids, builds, names = self._e.ended_teams()
        return EndedTeams(_wrap(ids, "I", (self.games, 2)), _wrap(builds, "b", (self.games, 2, 6)), names)

    def legal_actions(self, g: int) -> list:
        """Game g's legal actions (0..10) at its pending decision."""
        self._ready()
        return self._e.legal_actions(g)

    def snapshot(self, g: int, views: bool = False) -> Game:
        """Returns an exact copy of game g. `views=True`: the Game also carries both seats' Battles (`Game.battle`, `Game.tensors`); that copy costs a few microseconds, so it is asked
        for. Games forked or stepped from it keep the views at no cost until a view is read. A snapshot with
        views also carries its slot for `restore` (about 2 microseconds more)."""
        return Game(self._e.snapshot(g, views))

    def fork(self, g: int, seed: int, views: bool = False) -> Game:
        """A copy of game g with its own seed (`views` as in `snapshot`)."""
        return Game(self._e.fork(g, seed, views))

    def restore(self, slot: int, game: Game, seed: int) -> None:
        """Puts a copy of `game` (from ``snapshot(g, views=True)``, not stepped since; it stays usable and
        can be restored again) into `slot`, waiting on its pending decision (turn or replace, either seat),
        with all its luck from then on drawn from `seed` alone, as ``game.fork(seed)``: the same game for
        any slot and any `threads` (built-in players are still seeded by slot and decision). Both seats'
        Battles, the decision ids, the labels' records, `team_ids` and `agent_seat` come with it (the
        slot's own agent seat returns when the game ends); no preview is asked and no start is reported.
        Its turn count and step cap count from the original game's first turn; `results()` reports it
        once when it ends, under the slot's episode number, and the slot then restarts as usual.
        `results()` and `labels()` keep the last act's until the next act.
        Only into a slot whose game has not started (it just ended, or the environment is new), from an
        environment with the same settings (rule, team_mode, replace_before_rows) and teams; anything else
        raises CGError."""
        self._e.restore(slot, game._g, seed)
def game_from_battle(
    battle: Any, opponent: Sequence[dict], seat: int = 0, genders: Optional[Sequence[Optional[str]]] = None, seed: int = 0
) -> Tuple[Game, list]:
    """Builds an engine `Game` at a Battle's open turn or replace request: ``(game, rejected)``. Prefer
    `champions_gym.live.Session.game`, which uses the Session's whole Builder (this one rebuilds it from
    the Battle). See `Session.game` for `opponent`, `genders`, `seat` and what is set where the Battle
    cannot tell."""
    g, rejected = _cg.game_from_battle(battle, list(opponent), seat, None if genders is None else list(genders), seed)
    return Game(g), rejected
