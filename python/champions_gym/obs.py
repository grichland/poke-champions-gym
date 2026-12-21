"""The singles observation: the model's input arrays built from a Battle (what one seat knows), laid
out as in `obs/features_proposed.csv` and `contracts/MODEL.md` (contract version 0.7).

    t = champions_gym.tensors(battle)       # or battle.tensors(); one game
    t = env.observe_tensors()               # every game of a BatchEnv, its pending seat

`Tensors` fields (a batch adds a leading N axis):

================ ============ ======= ==========================================================
rows             [6, 312]     float32 Pokémon rows: 0..3 ours (pick order, row 0 = our lead),
                                      3..6 theirs (row 3 = their active, then the ones seen)
row_ids          [6, 8]       int32   per row: species, item, ability, 4 moves, last move used (0 = unknown)
field            [86]         float32 field vector (decision type first)
last             [45]         float32 last completed turn
last_ids         [4]          int32   our move, our switch-in species, their move, their switch-in
mask             [14]         uint8   what `act` accepts (1 = legal); 11..13 are never legal
opp_prior        [14]         float32 how available each opponent action is, same 14 entries
opp_preview      [6]          int32   the opponent's six preview species ids, preview order
opp_preview_seen [6]          uint8   1 once that preview member has appeared in battle
seat             scalar / [N] uint8
kind             scalar / [N] uint8   1 turn, 2 replace (team preview is never returned)
decision         scalar / [N] int64   the decision's id: the key of its label in `BatchEnv.labels()`
================ ============ ======= ==========================================================

The action space (`N_ACTIONS` = 14, both players): 0..3 move slot i, 4..7 the same with Mega Evolution,
8..10 switch to token row 0..2 of that side (ours: rows 0..2; theirs: rows 3..5), 11..13 never legal.

Without the truth every float that is unknown, or worked out from something unknown, is -1 (`Feature.missing`
says which features can be); unknown ids are 0; an empty row (a brought opponent not yet seen) is all 0.
With the truth (`oracle=True`, or the caller's `opp_sets`) those are filled.

`OppSets` are the caller's opponent sets (stage 1's output, or the labels' `opp_true_*`), indexed by their
token row in the truth order (index 0 = row 3 = their active): see `new_opp_sets` and `Labels.opp_sets`.

Arrays are numpy arrays when numpy is installed, else typed `memoryview`s over `bytearray`s with the same
shape. Either way the extension writes into them directly; pass `out=` to reuse arrays across calls.
"""

from __future__ import annotations

from typing import Any, Dict, List, NamedTuple, Optional, Tuple

from . import _cg

try:
    import numpy as np
except ImportError:  # works without numpy, through memoryviews
    np = None

#: The layout's sizes as the extension reports them (block widths, vocabulary sizes, row counts).
SIZES: Dict[str, int] = dict(_cg.layout_sizes())
#: Vocabulary size of each id kind: "species", "moves", "items", "abilities" (id 0 is unknown).
VOCAB: Dict[str, int] = {k: SIZES[k] for k in ("species", "moves", "items", "abilities")}
N_ROWS: int = SIZES["n_rows"]
MOVE_BASE: int = SIZES["move_base"]
MOVE_STRIDE: int = SIZES["move_stride"]
#: The opponent's brought three: the rows of `OppSets` and of the labels' `opp_true_*`.
OPP_SET_ROWS: int = SIZES["opp_set_rows"]

#: Shape of each `Tensors` field for one game (a batch adds a leading N).
SHAPES: Dict[str, Tuple[int, ...]] = {
    "rows": (N_ROWS, SIZES["row"]),
    "row_ids": (N_ROWS, SIZES["row_ids"]),
    "field": (SIZES["field"],),
    "last": (SIZES["last"],),
    "last_ids": (SIZES["last_ids"],),
    "mask": (SIZES["mask"],),
    "opp_prior": (SIZES["opp_actions"],),
    "opp_preview": (SIZES["preview"],),
    "opp_preview_seen": (SIZES["preview"],),
    "seat": (),
    "kind": (),
    "decision": (),
}
#: Element type of each `Tensors` field.
DTYPES: Dict[str, str] = {
    "rows": "float32",
    "row_ids": "int32",
    "field": "float32",
    "last": "float32",
    "last_ids": "int32",
    "mask": "uint8",
    "opp_prior": "float32",
    "opp_preview": "int32",
    "opp_preview_seen": "uint8",
    "seat": "uint8",
    "kind": "uint8",
    "decision": "int64",
}
_FMT = {"float32": ("f", 4), "int32": ("i", 4), "uint8": ("B", 1), "int8": ("b", 1), "int64": ("q", 8)}

#: Natures in the engine's order (the index `OppSets.nature` and the labels' `opp_true_nature` hold):
#: alphabetical, neutral ones included; 23 ("serious") is the neutral fallback.
NATURES: Tuple[str, ...] = (
    "adamant", "bashful", "bold", "brave", "calm", "careful", "docile", "gentle", "hardy", "hasty", "impish", "jolly", "lax",
    "lonely", "mild", "modest", "naive", "naughty", "quiet", "quirky", "rash", "relaxed", "sassy", "serious", "timid",
)  # fmt: skip
assert len(NATURES) == SIZES["natures"]


class Feature(NamedTuple):
    """One feature of the layout. `block` names the `Tensors` field it lives in ("table" for the fixed
    learnset table). Move-slot features (`slot`) repeat in each of the four move slots. `missing`: the
    feature is -1 where the player's view does not know it (then `lo` is -1)."""

    id: str
    name: str
    block: str
    offset: int
    size: int
    repeats: int
    slot: bool
    encoding: str
    scale: str
    lo: float
    hi: float
    vocab: Optional[str]  # for id features: the key into VOCAB
    missing: bool

    def columns(self) -> List[int]:
        """Indices on the last axis of its block (all four move slots for a move-slot feature)."""
        if self.slot:
            return [MOVE_BASE + MOVE_STRIDE * s + self.offset + k for s in range(4) for k in range(self.size)]
        return list(range(self.offset, self.offset + self.size * self.repeats))

    @property
    def vocab_size(self) -> Optional[int]:
        """The vocabulary size of an id feature; None for other features."""
        return VOCAB[self.vocab] if self.vocab else None


#: Every feature of the layout, by feature id.
FEATURES: Dict[str, Feature] = {f[0]: Feature(*f) for f in _cg.features()}


class Tensors(NamedTuple):
    """One observation (no N axis; seat, kind, decision are ints) or a batch [N, ...]; the fields are
    described in the module docstring."""

    rows: Any
    row_ids: Any
    field: Any
    last: Any
    last_ids: Any
    mask: Any
    opp_prior: Any
    opp_preview: Any
    opp_preview_seen: Any
    seat: Any
    kind: Any
    decision: Any


#: The arrays of one observation that the extension writes (`Tensors` without seat, kind, decision).
ARRAYS: Tuple[str, ...] = Tensors._fields[:9]


def _alloc(shape: Tuple[int, ...], dtype: str, fill: int = 0) -> Any:
    """Allocates an array of `shape` and `dtype` filled with `fill` (numpy, or a memoryview)."""
    if np is not None:
        return np.full(shape, fill, dtype=dtype) if fill else np.zeros(shape, dtype=dtype)
    fmt, size = _FMT[dtype]
    n = 1
    for d in shape:
        n *= d
    if fill:
        one = memoryview(bytearray(size)).cast(fmt)
        one[0] = fill
        raw = bytearray(one.tobytes()) * n
    else:
        raw = bytearray(n * size)
    return memoryview(raw).cast(fmt, shape) if shape else memoryview(raw).cast(fmt)


def _empty(name: str, lead: Tuple[int, ...]) -> Any:
    """Allocates the zeroed array of `Tensors` field `name` with leading axes `lead`."""
    return _alloc(lead + SHAPES[name], DTYPES[name])


def new_tensors(games: int) -> Tensors:
    """Allocates arrays for `games` games, to pass as `out=` to `BatchEnv.observe_tensors` or
    `game_tensors`."""
    return Tensors(*(_empty(k, (games,)) for k in Tensors._fields))


# ---------------------------------------------------------------------------------------------- opp_sets


class OppSets(NamedTuple):
    """The caller's sets for the opponent's three brought, by their token row in the truth order (index 0 =
    row 3 = their active, then the brought ones seen, then the unseen ones, each in preview order); a batch
    adds a leading N. The gym builds the truth from them; what the battle revealed always wins.

    slot    int8  [3]    preview slot 0..5 of each (all three -1: no sets for this game, the player's view)
    moves   int32 [3, 4] move vocab ids, 0 empty
    item    int32 [3]    item vocab id; 1 holds nothing, 0 not given
    ability int32 [3]    ability vocab id, 0 not given
    nature  uint8 [3]    index into `NATURES`
    points  uint8 [3, 6] stat points hp atk def spa spd spe (each <= 32, <= 66 in all)

    A value that is illegal or contradicts what was shown falls back (revealed moves only, the item shown
    or none, the ability shown or the species' first, neutral nature, no points) and is counted
    (`BatchEnv.last_opp_sets_fallbacks`). The labels' `opp_true_*` have this form: `Labels.opp_sets(seat)`."""

    slot: Any
    moves: Any
    item: Any
    ability: Any
    nature: Any
    points: Any


#: Shape of each `OppSets` field for one game.
OPP_SETS_SHAPES: Dict[str, Tuple[int, ...]] = {
    "slot": (OPP_SET_ROWS,),
    "moves": (OPP_SET_ROWS, 4),
    "item": (OPP_SET_ROWS,),
    "ability": (OPP_SET_ROWS,),
    "nature": (OPP_SET_ROWS,),
    "points": (OPP_SET_ROWS, 6),
}
#: Element type of each `OppSets` field.
OPP_SETS_DTYPES: Dict[str, str] = {"slot": "int8", "moves": "int32", "item": "int32", "ability": "int32", "nature": "uint8", "points": "uint8"}


def new_opp_sets(n: Optional[int] = None) -> OppSets:
    """Allocates empty `OppSets` (slot -1: no sets, the player's view): [n, ...] arrays, or one game's
    with n None."""
    lead = () if n is None else (int(n),)
    return OppSets(*(_alloc(lead + OPP_SETS_SHAPES[k], OPP_SETS_DTYPES[k], -1 if k == "slot" else 0) for k in OppSets._fields))


# ---------------------------------------------------------------------------------------------- one Battle


def battle_tensors(battle: Any, damage: bool = True, opp_sets: Optional[OppSets] = None, return_fallbacks: bool = False) -> Any:
    """Observes one Battle (`champions_gym.Battle`): what `BatchEnv.observe_tensors` gives its seat.
    A Battle not at its own request is observed as for a turn (`mask` is then its own legal actions).
    `opp_sets`: one game's `OppSets` (no N axis) as the truth. `return_fallbacks`: return
    ``(tensors, fallbacks)``, the number of `opp_sets` values that fell back."""
    parts = [_empty(k, ()) for k in ARRAYS]
    if opp_sets is None:
        fb = battle.tensors_into(*parts, damage=damage)
    else:
        fb = battle.tensors_into(*parts, damage=damage, opp_sets=tuple(opp_sets))
    t = Tensors(*parts, battle.seat, battle.kind, battle.decision)
    return (t, int(fb or 0)) if return_fallbacks else t


#: Alias of `battle_tensors`.
tensors = battle_tensors


def learnset_table() -> Any:
    """Returns uint8 [species vocab, move vocab]: 1 where the species can learn the move. The table is
    fixed for a given build of the package."""
    shape = (VOCAB["species"], VOCAB["moves"])
    if np is not None:
        t = np.zeros(shape, dtype=np.uint8)
    else:
        t = memoryview(bytearray(shape[0] * shape[1])).cast("B", shape)
    _cg.learnset_into(t)
    return t
