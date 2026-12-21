"""The `lookahead` player with a caller's scorer in place of its built-in reward
(contracts/SCORER.md).

    import champions_gym as cg
    from champions_gym.scorer import ScorerPlayer
    p = ScorerPlayer("lookahead@worlds=5,rowsfirst=1", scorer="mypkg.scorer:load", scorer_args={"checkpoint": "x.pt"})
    cg.play_games(p, "tower", 200)                         # a Player like any other (rows first: rowsfirst=1)
    Session(player="lookahead", player_args={"scorer": "mypkg.scorer:load", "scorer_args": {...}})

The scorer protocol:

    scorer.scale -> (bottom, top), or a method returning it: a lost game is worth bottom, a won one top.
    scorer.history -> int (optional, default 0), or a method: earlier requests of ours wanted before each
        world's root (re-observed with that world's current builds).
    scorer.info -> dict (optional), or a method: as a policy's (champions_gym.neural): "contract",
        "layout_hash", "shapes", "vocab"; checked against this build when given.
    scorer.score(batch) -> (values [N], odds [N, 14]) or (values, odds, notes), or a dict with "values",
        "odds" and optionally "notes" and "ours": values for us, the opponent's 14 actions' odds (read at the
        roots and at the positions searched further), an optional dict of the scorer's own notes
        (`notes.search.scorer.notes`) and optionally our own 14 actions' odds [N, 14] in our observation's
        numbering (the entries of `mask`; read where depth 3 and up keeps our best actions, `keepours`).
        Called once per searched turn of a decision (depth d: at most d calls), from one thread at a time.

`batch` (`ScorerBatch`): `battle_key`, `turn` (ints), `worlds` (list of str), `n`, `call` (1 for a
decision's first call), `offset` (the positions of the decision's earlier calls) and `preview` (True for a
team preview's batch: one position per our option and their world, contracts/SCORER.md section 2.2), the positions' fields
as int32 arrays [N] (`world`, `root`, `root_index`, `ours`, `theirs`, `our_action`, `their_action`,
`history`, `after`, `between`, `prev`, `level`, `parent`) and `obs`, a `champions_gym.Tensors` with a
leading N. Fields are read as attributes or by key (`batch["rows"]`, `batch["root"]`). Arrays are numpy
arrays when numpy is installed (read-only), else typed memoryviews.
"""

from __future__ import annotations

import importlib
import json
import math
import threading
from array import array
from typing import Any, Dict, List, Optional

from . import _cg
from .obs import DTYPES, SHAPES, Tensors, _FMT
from .player import KIND_PREVIEW, Player

try:
    import numpy as np
except ImportError:  # works without numpy, through memoryviews
    np = None

#: The positions' fields, in the order the extension sends them.
POSITION_FIELDS = ("world", "root", "root_index", "ours", "theirs", "our_action", "their_action", "history", "after", "between", "prev", "level", "parent")


def _arr(buf: bytes, dtype: str, shape: tuple) -> Any:
    """Wraps `buf` as an array of `dtype` and `shape`, read-only, without copying."""
    if np is not None:
        a = np.frombuffer(buf, dtype=dtype)
        return a.reshape(shape)
    return memoryview(buf).cast(_FMT[dtype][0], shape)


class ScorerBatch:
    """One decision's positions (contracts/SCORER.md section 3)."""

    def __init__(self, battle_key: int, turn: int, worlds: List[str], n: int, positions: Dict[str, Any], obs: Tensors, call: int = 1, offset: int = 0, preview: bool = False):
        self.battle_key = battle_key
        self.preview = preview
        self.turn = turn
        self.worlds = worlds
        self.n = n
        self.obs = obs
        self.call = call
        self.offset = offset
        for k, v in positions.items():
            setattr(self, k, v)

    def __len__(self) -> int:
        return self.n

    def __getattr__(self, name: str) -> Any:
        # The arrays of `obs` can be read on the batch itself (batch.rows).
        if name in Tensors._fields:
            return getattr(self.__dict__["obs"], name)
        raise AttributeError(name)

    def __getitem__(self, key: str) -> Any:
        if key in Tensors._fields:
            return getattr(self.obs, key)
        if key in POSITION_FIELDS or key in _BATCH_KEYS:
            return getattr(self, key)
        raise KeyError(key)

    def keys(self) -> List[str]:
        """Every key `batch[key]` accepts."""
        return list(_BATCH_KEYS) + list(POSITION_FIELDS) + list(Tensors._fields)


_BATCH_KEYS = ("battle_key", "turn", "worlds", "n", "obs", "call", "offset", "preview")


def _batch(raw: tuple) -> ScorerBatch:
    """Builds a `ScorerBatch` from the tuple the extension sends."""
    key, turn, worlds, n, pos, arrays, call, offset, preview = raw
    positions = {k: _arr(b, "int32", (n,)) for k, b in zip(POSITION_FIELDS, pos)}
    obs = Tensors(*(_arr(b, DTYPES[k], (n,) + SHAPES[k]) for k, b in zip(Tensors._fields, arrays)))
    return ScorerBatch(int(key), int(turn), list(worlds), int(n), positions, obs, int(call), int(offset), bool(preview))


def _floats(x: Any, n: int, name: str, cols: int = 0) -> Any:
    """Returns `x` as a flat float32 buffer: [n] values, or [n, cols] with `cols`. Any other shape is
    refused, so that odds given as [14, N] are not read as other positions' odds."""
    want = (n, cols) if cols else (n,)
    shape = getattr(x, "shape", None)
    if shape is not None:
        if tuple(shape) != want:
            raise ValueError("scorer %s: shape %s, need %s" % (name, tuple(shape), want))
    elif cols:
        if len(x) != n or any(len(r) != cols for r in x):
            raise ValueError("scorer %s: shape [%d, ...], need %s" % (name, len(x), want))
    elif len(x) != n:
        raise ValueError("scorer %s: %d values, need %d" % (name, len(x), n))
    n = n * (cols or 1)
    if np is not None:
        a = np.ascontiguousarray(np.asarray(x, dtype=np.float32).reshape(-1))
    else:
        flat: List[float] = []

        def walk(y: Any) -> None:
            if isinstance(y, (int, float)):
                flat.append(float(y))
            else:
                for z in (y.tolist() if isinstance(y, memoryview) else y):
                    walk(z)

        walk(x)
        a = array("f", flat)
    if len(a) != n:
        raise ValueError("scorer %s: %d values, need %d" % (name, len(a), n))
    return a


def _score(scorer: Any, raw: tuple) -> tuple:
    """The callback the extension calls: builds the batch, calls `score`, and returns its answers as
    float32 buffers (our odds None when not given)."""
    b = _batch(raw)
    out = scorer.score(b)
    if isinstance(out, dict):
        if "values" not in out or "odds" not in out:
            raise TypeError("scorer.score's dict needs 'values' and 'odds' (and optionally 'notes', 'ours')")
        bad = set(out) - {"values", "odds", "notes", "ours"}
        if bad:
            raise TypeError("scorer.score's dict: unknown keys %s" % sorted(bad))
        v, o, notes, ours = out["values"], out["odds"], out.get("notes"), out.get("ours")
    elif isinstance(out, (tuple, list)) and len(out) in (2, 3):
        v, o, notes, ours = out[0], out[1], out[2] if len(out) == 3 else None, None
    else:
        raise TypeError("scorer.score must return (values, odds), (values, odds, notes) or a dict")
    notes = _notes_text(notes) if notes is not None else None
    q = _floats(ours, b.n, "ours", 14) if ours is not None else None
    return _floats(v, b.n, "values"), _floats(o, b.n, "odds", 14), notes, q


def _plain(x: Any) -> Any:
    """Returns `x` with numpy scalars and arrays as Python numbers and lists, and non-finite floats
    as None."""
    if np is not None:
        if isinstance(x, np.ndarray):
            return _plain(x.tolist())
        if isinstance(x, np.generic):
            return _plain(x.item())
    if isinstance(x, float):
        return x if math.isfinite(x) else None
    if isinstance(x, dict):
        return {str(k): _plain(v) for k, v in x.items()}
    if isinstance(x, (list, tuple)):
        return [_plain(v) for v in x]
    return x


def _notes_text(notes: Any) -> str:
    """Returns the scorer's notes as JSON text; never fails the decision."""
    try:
        return json.dumps(_plain(notes), allow_nan=False)
    except (TypeError, ValueError, RecursionError) as e:  # a cycle or very deep nesting: RecursionError
        return json.dumps("notes not serialisable: %s" % str(e)[:100])


def _value(obj: Any, name: str, default: Any) -> Any:
    """Reads attribute `name` of `obj`, calling it when it is a method."""
    v = getattr(obj, name, default)
    return v() if callable(v) else v


def _spec(scorer: Any) -> tuple:
    """Returns (bottom, top, history) of a scorer."""
    lo, hi = _value(scorer, "scale", None) or (None, None)
    return float(lo), float(hi), int(_value(scorer, "history", 0) or 0)


def check_scorer(scorer: Any) -> None:
    """Refuses an object without `score` and `scale`, or whose `info` disagrees with this build."""
    if not callable(getattr(scorer, "score", None)):
        raise TypeError("a scorer needs score(batch)")
    if getattr(scorer, "scale", None) is None:
        raise TypeError("a scorer needs scale: (bottom, top)")
    info = _value(scorer, "info", None)
    if info is not None:
        from .neural import ModelMismatch, check_info

        bad = check_info(dict(info))
        if bad:
            raise ModelMismatch("scorer info: " + "; ".join(bad))


def load_scorer(spec: Any, scorer_args: Optional[Dict[str, Any]] = None) -> Any:
    """Loads and checks a scorer given as a "package.module:attr" path (a class or factory is called
    with `scorer_args`) or as an object."""
    args = dict(scorer_args or {})
    if not isinstance(spec, str):
        if args:
            raise TypeError("scorer_args need a scorer given as a 'module:attr' path")
        obj = spec
    else:
        if ":" not in spec:
            raise ValueError("scorer %r: need 'package.module:attr'" % spec)
        mod, attr = spec.split(":", 1)
        obj = importlib.import_module(mod)
        for part in attr.split("."):
            obj = getattr(obj, part)
        if isinstance(obj, type) or not callable(getattr(obj, "score", None)):
            if not callable(obj):
                raise TypeError("%s is neither a scorer, a class nor a factory" % spec)
            obj = obj(**args)
        elif args:
            raise TypeError("%s is a scorer object; scorer_args need a class or factory" % spec)
    check_scorer(obj)
    return obj


class ScorerPlayer(Player):
    """`lookahead` (a name with options: "lookahead@worlds=5,blend=0.8") with `scorer` (an object or a
    "package.module:attr" path, called with `scorer_args`) as its reward: contracts/SCORER.md. A Player for
    `play_games`, `BatchEnv` pickers and a live `Session` (`player_args={"scorer": ..., "scorer_args": ...}`).
    Its search runs on the calling thread with the GIL held; one decision at a time (a lock)."""

    def __init__(self, name: str = "lookahead", scorer: Any = None, scorer_args: Optional[Dict[str, Any]] = None, seed: int = 0):
        if scorer is None:
            raise TypeError("ScorerPlayer needs a scorer")
        self.scorer = load_scorer(scorer, scorer_args)
        self.name = name
        self._core = _cg.ScoredLookahead(name, self.scorer, seed)
        self._lock = threading.Lock()
        self.outside_mask = 0

    def teampreview(self, battle: Any) -> List[int]:
        """Returns three roster indices, lead first: the preview with the scorer (contracts/SCORER.md
        section 2.2; its notes in `search_notes()`), or the built-in matchup preview when that fails."""
        with self._lock:
            return list(self._core.teampreview(battle))

    def choose_move(self, battle: Any) -> int:
        """Searches with the scorer and returns an action 0..10; an action outside the mask is replaced
        by the first legal one and counted in `outside_mask`."""
        with self._lock:
            a = int(self._core.choose_move(battle))
        if not battle.mask[a]:
            self.outside_mask += 1
            return battle.legal_actions()[0]
        return a

    def observe(self, battle: Any, action: Any = None, how: str = "played") -> None:
        """Records a request answered without asking this player (a restart's replay) for the scorer's
        history."""
        if battle.kind != KIND_PREVIEW:
            with self._lock:
                self._core.observe(battle)

    def new_battle(self, tag: Any = None, resend: bool = False) -> None:
        """Forgets the previous battle's history, unless the Session only resent the same battle."""
        if not resend:
            with self._lock:
                self._core.forget()

    def battle_end(self, result: Any = None) -> None:
        """Forgets the battle's history."""
        with self._lock:
            self._core.forget()

    def search_notes(self) -> Optional[Dict[str, Any]]:
        """Returns the last decision's search notes (`notes.search`), None when none ran."""
        with self._lock:
            j = self._core.search_notes()
        return json.loads(j) if j else None

    def status(self) -> Dict[str, Any]:
        """Returns the player's part of the Session's `status` answer (`player_status`): the scorer's
        `info` as it gave it, its history and scale, the blend, and running counts (decisions, scorer calls and errors, fallback answers;
        team previews: those asked of the scorer, its failed preview calls, those the matchup preview answered).
        `last_error` is the cause of the latest fallback answer (a failed scorer call, a panic in the search,
        any other failed search; at preview prefixed "preview: "), as `errors` keeps them."""
        with self._lock:
            c = dict(self._core.counts())
            errors = list(self._core.errors()[1])
            blend = self._core.blend
        lo, hi, history = _spec(self.scorer)
        info = _value(self.scorer, "info", None)
        try:
            info = json.loads(json.dumps(info, default=str)) if info is not None else None
        except (TypeError, ValueError):
            info = repr(info)
        return {
            "name": self.name,
            "scorer": type(self.scorer).__module__ + "." + type(self.scorer).__qualname__,
            "info": info,
            "history": history,
            "scale": [lo, hi],
            "blend": blend,
            "decisions": c.get("decisions", 0),
            "searched": c.get("scorer_decisions", 0),
            "scorer_calls": c.get("scorer_calls", 0),
            "scorer_errors": c.get("scorer_errors", 0),
            "fallback": c.get("fallback", 0),
            "previews": c.get("scorer_previews", 0),
            "preview_errors": c.get("scorer_preview_errors", 0),
            "preview_fallback": c.get("preview_fallback", 0),
            "last_error": errors[-1][:200] if errors else None,
        }

    def counts(self) -> Dict[str, int]:
        """Returns rule firings and the scorer's counts: decisions, calls, positions, history positions, leaves
        through replacements, microseconds building the positions (`scorer_obs_us`) and in the call."""
        with self._lock:
            return dict(self._core.counts())

    @property
    def errors(self) -> List[str]:
        """The causes of the last fallback answers, team previews' included (at most 100; `error_count` counts
        them all, as `fallback` + `preview_fallback` do). KeyboardInterrupt and SystemExit are not failures."""
        with self._lock:
            return list(self._core.errors()[1])

    @property
    def error_count(self) -> int:
        """All fallback answers so far, previews included."""
        with self._lock:
            return int(self._core.errors()[0])


def load(name: str = "lookahead", scorer: Any = None, scorer_args: Optional[Dict[str, Any]] = None, seed: int = 0) -> ScorerPlayer:
    """Returns ``ScorerPlayer(name, scorer, scorer_args, seed)``, for loading by a "module:attr" path."""
    return ScorerPlayer(name, scorer, scorer_args, seed)


class Material:
    """A reference scorer for checks, not a player: material from the arrays (HP fractions F3-1 plus one per
    Pokémon standing, G1-4, per side, ours less theirs over 6, so -1..1) and uniform odds over the
    opponent's live `opp_prior` actions. `history`: earlier requests asked for (not used)."""

    scale = (-1.0, 1.0)

    def __init__(self, history: int = 0):
        from .obs import FEATURES

        self.history = int(history)
        self._hp = FEATURES["F3-1"].offset
        self._own = FEATURES["G1-4.1"].offset
        self._opp = FEATURES["G1-4.2"].offset

    def score(self, b: ScorerBatch) -> tuple:
        """Returns (values [N], odds [N, 14]) for the batch."""
        o = b.obs
        n = b.n
        values = [0.0] * n
        odds = [[0.0] * 14 for _ in range(n)]
        if np is not None:
            hp = np.clip(o.rows[:, :, self._hp], 0, None)
            m = (hp[:, :3].sum(1) + 3 * o.field[:, self._own]) - (hp[:, 3:].sum(1) + 3 * o.field[:, self._opp])
            live = (o.opp_prior > 0).astype(np.float32)
            return np.clip(m / 6, -1, 1), live / np.maximum(live.sum(1, keepdims=True), 1)
        for i in range(n):
            hp = [max(0.0, o.rows[i, r, self._hp]) for r in range(6)]
            m = (sum(hp[:3]) + 3 * o.field[i, self._own]) - (sum(hp[3:]) + 3 * o.field[i, self._opp])
            values[i] = max(-1.0, min(1.0, m / 6))
            live = [k for k in range(14) if o.opp_prior[i, k] > 0]
            for k in live:
                odds[i][k] = 1.0 / len(live)
        return values, odds
