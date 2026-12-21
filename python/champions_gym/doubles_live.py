"""The doubles live session: the game controller's messages (contracts/LIVE-DOUBLES.md section 2) in,
the package's replies (section 6) out.

    import champions_gym as cg
    s = cg.DoublesSession(ruleset=cg.DEFAULT_DOUBLES_RULESET, player="random")
    for msg in messages:                    # dicts or JSON text, in the order the controller sends them
        reply = s.handle(msg)               # a dict, or None

The session core is Rust (`env::doubles::live::session`): it reads the messages, keeps the lines and the
online reader, builds each request's pair mask and writes the replies. This class calls the player, the picker
and their hooks. `handle` never raises: an error is a reply.

Threads: one `handle` at a time (a lock held for the whole call; the player is called inside it, on the calling
thread). `status()` and `open_request()` read a copy published before each player call and after each message,
and take no lock.

As a process: `python -m champions_gym.doubles_live --ruleset R [--player P] [--player-args JSON] [--seed N]
[--log-dir D] [--picker P] [--versions N] [--options S] [--builds F] [--brings F]` reads one JSON
message per line on stdin and writes exactly one line per input line on stdout (the reply, or `null`).
"""

from __future__ import annotations

import argparse
import importlib
import json
import numbers
import random
import sys
import threading
import time
from dataclasses import dataclass, field
from typing import Any, Dict, List, Optional, Tuple, Union

import numpy as np

from . import _cg

#: Joint actions of one doubles seat: 45 single actions per position, squared (pair = left * 45 + right).
N_PAIRS = 2025
_MASK64 = (1 << 64) - 1

# The one built-in player and the values each of its options accepts.
_BUILTIN = {"random": {"order": ("first",), "probe": ("1",)}}
_PICKERS = ("random", "tower", "max_damage")


class VersionsError(RuntimeError):
    """The versions of a request could not be built (recorded as an anomaly of source `versions`)."""


def builtin_doubles_players() -> List[str]:
    """Returns the built-in doubles live players (options in the one-name form: `random@order=first`)."""
    return sorted(_BUILTIN)


def doubles_live_spec() -> Dict[str, Any]:
    """Returns the doubles live contract's machine-readable spec: version, message types, error codes
    and its hash."""
    return json.loads(_cg.doubles_live_spec())


def request_points(lines: List[str], seat: int) -> List[Dict[str, Any]]:
    """Returns where each request of `seat` stands in a whole game's lines (for tools; the offline reader):
    `[{"kind", "when", "turn", "at_line", "asked"}]`."""
    return json.loads(_cg.doubles_request_points([str(x) for x in lines], int(seat)))


def played_picks(lines: List[str]) -> List[List[int]]:
    """Returns each side's four as played in a whole game's lines, `[[p1 four], [p2 four]]` (for tools)."""
    return json.loads(_cg.doubles_played_picks([str(x) for x in lines]))


def check_reply(reply: Any) -> str:
    """Returns the kind of a reply as the contract names it; raises ValueError naming the first field
    that does not follow the contract."""
    return _cg.doubles_check_reply(reply if isinstance(reply, str) else json.dumps(reply))


def _split_name(spec: str) -> Tuple[str, Dict[str, str]]:
    """Splits "name@k=v,k=v" into (name, {k: v})."""
    base, _, rest = spec.partition("@")
    opts: Dict[str, str] = {}
    for part in filter(None, rest.split(",")):
        k, eq, v = part.partition("=")
        if not eq:
            raise ValueError("player %r: option %r is not key=value" % (spec, part))
        opts[k] = v
    return base, opts


def _check_builtin(spec: str) -> Tuple[str, Dict[str, str]]:
    """Splits a built-in player spec and checks its name and option values."""
    base, opts = _split_name(spec)
    allowed = _BUILTIN.get(base)
    if allowed is None:
        raise ValueError("no built-in doubles player %r (built-in: %s; or give 'module:attr')" % (base, ", ".join(builtin_doubles_players())))
    for k, v in opts.items():
        if v not in allowed.get(k, ()):
            raise ValueError("player %r: option %s=%s (known: %s)" % (spec, k, v, ", ".join("%s=%s" % (a, "|".join(b)) for a, b in allowed.items())))
    return base, opts


class RandomDoublesPlayer:
    """The built-in `random` doubles player: a seeded pair of the mask, the ranking a seeded order of
    the legal pairs. `order="first"`: the lowest legal pair, the ranking in pair order. `probe`: as
    `random`, after building the request's versions and calling `observe_open(seat)` on them once."""

    def __init__(self, seed: int = 0, order: Optional[str] = None, probe: bool = False, name: str = "random") -> None:
        self.seed = int(seed) & _MASK64
        self.order = order
        self.probe = bool(probe)
        self.name = name

    def choose(self, request: "DoublesRequest") -> Dict[str, Any]:
        """Returns ``{"pair", "ranking"}`` for the request."""
        legal = [int(p) for p in np.flatnonzero(request.pair_mask.reshape(-1))]
        if self.probe:
            v = request.versions()
            v.observe_open(request.seat)
        if self.order == "first":
            return {"pair": legal[0], "ranking": legal}
        s = _cg.mix_seed(_cg.mix_seed(self.seed, int(request.decision) & _MASK64), int(request.seq) & _MASK64)
        ranking = list(legal)
        random.Random(s).shuffle(ranking)
        return {"pair": ranking[0], "ranking": ranking}


def load_doubles_player(spec: Any, player_args: Optional[Dict[str, Any]] = None, seed: int = 0) -> Any:
    """Resolves a doubles player spec: a built-in name (checked), "module:attr" (a class or factory
    called with `player_args`), or an object with `choose(request)`, returned as it is."""
    args = dict(player_args or {})
    if not isinstance(spec, str):
        if args:
            raise TypeError("player_args need a player given as a name or a 'module:attr' path")
        if not callable(getattr(spec, "choose", None)):
            raise TypeError("a player needs choose(request) -> dict")
        return spec
    if ":" not in spec.split("@", 1)[0]:
        _, opts = _check_builtin(spec)
        if args:
            raise TypeError("built-in player %r takes no player_args" % spec)
        return RandomDoublesPlayer(seed, order=opts.get("order"), probe=opts.get("probe") == "1", name=spec)
    mod, attr = spec.split(":", 1)
    obj: Any = importlib.import_module(mod)
    for part in attr.split("."):
        obj = getattr(obj, part)
    if isinstance(obj, type) or not callable(getattr(obj, "choose", None)):
        if not callable(obj):
            raise TypeError("%s is neither a player, a class nor a factory" % spec)
        obj = obj(**args)
    elif args:
        raise TypeError("%s is a player object; player_args need a class or factory" % spec)
    if not callable(getattr(obj, "choose", None)):
        raise TypeError("%s gives no choose(request)" % spec)
    return obj


def _team_set(s: Dict[str, Any]) -> Dict[str, Any]:
    """Converts a `battle_start.own_team` set to the team-file form (points as evs)."""
    keys = ("hp", "atk", "def", "spa", "spd", "spe")
    p = s.get("points") or {}
    evs = dict(p) if isinstance(p, dict) else dict(zip(keys, p))
    o = {k: s[k] for k in ("species", "item", "ability", "moves", "nature") if s.get(k) is not None}
    o["evs"] = {k: int(evs.get(k, 0)) for k in keys}
    o["gender"] = s.get("gender") or "M"
    return o


@dataclass
class DoublesRequest:
    """The request the player is asked (contracts/LIVE-DOUBLES.md section 5.3). `pair_mask` [45, 45] is
    the game's offer cut over the reference board, never the engine's truth; `own_four` is as played
    (the first at the game's left lead position)."""

    seq: int
    kind: int
    when: str
    turn: int
    seat: int
    battle: str
    pair_mask: np.ndarray
    mask_source: str
    refused: List[int]
    retry: bool
    own_team: List[Dict[str, Any]]
    own_four: List[int]
    own_mirror: bool
    seed: int
    decision: int
    deadline_ms: Optional[int]
    episode: int = 0
    key: int = 0
    lines_at: int = 0
    _session: Any = field(default=None, repr=False, compare=False)
    _t0: float = field(default=0.0, repr=False, compare=False)
    _versions: Dict[Any, Any] = field(default_factory=dict, repr=False, compare=False)

    def elapsed_ms(self) -> int:
        """Milliseconds since the request message reached the session."""
        return int((time.monotonic() - self._t0) * 1000)

    def versions(self, n: Optional[int] = None, options: Optional[str] = None) -> Any:
        """Returns the guessed versions of the opponent at this request (`doubles_versions`), built once
        per request and arguments. Raises VersionsError when they cannot be built."""
        s = self._session
        k = (n, options)
        if k in self._versions:
            return self._versions[k]
        from .versions import doubles_versions

        lines = s.lines()[: self.lines_at] if s is not None else []
        try:
            v = doubles_versions(
                lines=lines,
                seat=self.seat,
                ruleset=s.ruleset if s is not None else "",
                own_team=[_team_set(x) for x in self.own_team],
                decision=None,
                own_four=self.own_four,
                own_options=self.pair_mask,
                tables=s.tables if s is not None else None,
                versions=n if n is not None else (s.versions if s is not None else 8),
                options=options if options is not None else (s.options if s is not None else ""),
                episode=self.episode,
                key=self.key,
            )
        except Exception as e:
            if s is not None:
                s._core.note_anomaly("versions", "%s" % type(e).__name__)
            raise VersionsError("%s: %s" % (type(e).__name__, e)) from e
        self._versions[k] = v
        return v

    def history(self, depth: int = 15) -> Any:
        """Returns our seat's earlier decisions under each version (`DoublesVersions.history`)."""
        return self.versions().history(depth)


class DoublesSession:
    """One doubles live battle at a time. Every argument is a keyword; `ruleset` has no default.

    `player`: a built-in name (`builtin_doubles_players()`, options in the one-name form), "module:attr" (a
    class or factory called with `player_args`), or an object with `choose(request) -> {"pair", "ranking"?,
    "notes"?}`. Optional hooks: `new_battle(tag, resend)`, `battle_end(result)`, `observe(request, pair, how)`
    (a request answered without asking), `status()`, `decision_notes()`. A hook that fails is recorded, never
    raised.
    `picker`: `random` (seeded by the session's seed and the battle tag), a built-in doubles player's name
    (`tower`, `max_damage`: asked on the preview view, seeded as the environment seeds it) or an object with
    `picks(ctx)` giving four roster indices; the session orders them (leads in roster order, then the other two).
    `tables` (`doubles_tables(...)`), `versions`, `options` go to the versions of a request unchanged. Other
    keywords are ignored and listed in `ignored_options`.

    The reference board of a request's mask is the guessed versions of the opponent, drawn from `tables`; a
    request whose mask holds one pair is answered with it without versions. Without `tables` there is no
    reference board: a turn request is answered with no orders (`notes.last_resort`, an anomaly of source
    `versions`) and the controller plays the turn alone; previews and replaces are answered.
    """

    # The reference board: `none` here (the guessed versions when `tables` are given). The stand-ins
    # of `_BoardSession` are for tests and checks.
    _board: Tuple[str, Optional[str]] = ("none", None)

    def __init__(self, *, ruleset: str, player: Any = "random", player_args: Optional[Dict[str, Any]] = None, seed: int = 0, log_dir: Optional[str] = None,
                 picker: Any = "random", picker_args: Optional[Dict[str, Any]] = None, tables: Optional[Any] = None, versions: int = 8, options: str = "",
                 max_refusals: int = 32, **kwargs: Any) -> None:  # fmt: skip
        if not isinstance(ruleset, str) or not ruleset:
            raise TypeError("ruleset: a ruleset name or path")
        self.ruleset = ruleset
        self.seed = int(seed) & _MASK64
        self._player = load_doubles_player(player, player_args, self.seed)
        self.player_name = player if isinstance(player, str) and ":" not in player.split("@", 1)[0] else str(getattr(self._player, "name", None) or type(self._player).__name__)
        if isinstance(picker, str):
            if picker_args:
                raise TypeError("picker %r takes no picker_args" % picker)
            if picker not in _PICKERS:
                raise ValueError("no built-in doubles picker %r (built-in: %s; or an object with picks(ctx))" % (picker, ", ".join(_PICKERS)))
            self._picker: Any = None
            picker_name = picker
        else:
            if not callable(getattr(picker, "picks", None)):
                raise TypeError("a picker needs picks(ctx) -> four roster indices")
            self._picker = picker
            picker_name = str(getattr(picker, "name", None) or type(picker).__name__)
        if tables is not None and not callable(getattr(tables, "cache_counts", None)):
            raise TypeError("tables: the result of doubles_tables(...), or None")
        self.tables = tables
        self.versions = int(versions)
        self.options = str(options)
        self.log_dir = log_dir
        self.ignored_options = sorted(kwargs)
        if kwargs:
            print("champions_gym.doubles_live: ignored options %s" % ", ".join(self.ignored_options), file=sys.stderr)
        self._core = _cg.DoublesLiveCore(
            ruleset,
            seed=self.seed,
            player=self.player_name,
            picker=picker_name,
            versions=self.versions,
            max_refusals=int(max_refusals),
            log_dir=log_dir,
            board=self._board[0],
            truth=self._board[1],
            tables=getattr(tables, "_t", None),
            options=self.options,
        )
        self._lock = threading.RLock()
        self._start: Optional[Dict[str, Any]] = None
        self._snap_status: Dict[str, Any] = json.loads(self._core.status())["status"]
        self._snap_open: Optional[DoublesRequest] = None
        self._t0 = time.monotonic()

    # ------------------------------------------------------------------ the protocol

    def handle(self, message: Union[Dict[str, Any], str, bytes]) -> Optional[Dict[str, Any]]:
        """Handles one message and returns its reply: a dict, or None (no reply). Never raises, except
        for KeyboardInterrupt, SystemExit and GeneratorExit."""
        with self._lock:
            self._t0 = time.monotonic()
            try:
                text = self._text(message)
                start = None
                if '"battle_start"' in text:
                    try:
                        obj = json.loads(text)
                        if isinstance(obj, dict) and obj.get("type") == "battle_start":
                            start = obj
                    except ValueError:
                        pass
                step = self._core.handle(text)
                # A battle_start the core refused leaves the battle held as it was.
                if start is not None and step[0] != 1:
                    self._start = start
                out = self._run(*step)
            except (KeyboardInterrupt, SystemExit, GeneratorExit):
                raise
            except BaseException as e:  # never raise into the controller (a Rust panic is a BaseException)
                self._core.note_anomaly("internal", "handle: %s" % type(e).__name__)
                out = self._answer_none()
            self._publish(None)
            return out

    def _text(self, message: Any) -> str:
        """Returns a message as text (JSON for a dict)."""
        if isinstance(message, (bytes, bytearray)):
            return bytes(message).decode("utf-8", errors="replace")
        if isinstance(message, str):
            return message
        try:
            return json.dumps(message, ensure_ascii=False)
        except (TypeError, ValueError):
            return repr(message)

    def _run(self, code: int, payload: Optional[str], mask: Optional[bytes]) -> Optional[Dict[str, Any]]:
        """Drives the core's steps until it has a reply: 0 none, 1 the reply, 2 ask the player, 3 ask
        the picker."""
        while True:
            self._dispatch()
            if code == 0:
                return None
            if code == 1:
                return json.loads(payload)
            if code == 2:
                req = self._request(json.loads(payload), mask)
                self._publish(req)
                pair, ranking, notes = self._choose(req)
                code, payload, mask = self._core.answer(req.seq, pair, ranking, notes)
            elif code == 3:
                code, payload, mask = self._core.answer_picks(self._pick(json.loads(payload)))
            else:
                raise RuntimeError("step %r" % code)

    def _answer_none(self) -> Optional[Dict[str, Any]]:
        """After an internal error: answers the open request with no pair of the player (a last
        resort)."""
        o = self._core.open_request()
        if o is None:
            return None
        try:
            code, payload, _ = self._core.answer(json.loads(o[0])["seq"], -1, [], None)
            return json.loads(payload) if code == 1 else None
        except BaseException:
            return None

    def _request(self, o: Dict[str, Any], mask: bytes) -> DoublesRequest:
        """Builds the `DoublesRequest` from the core's request object and pair mask."""
        team = list((self._start or {}).get("own_team") or [])
        return DoublesRequest(
            seq=int(o["seq"]),
            kind=int(o["kind"]),
            when=o["when"],
            turn=int(o["turn"]),
            seat=int(o["seat"]),
            battle=o["battle"],
            pair_mask=np.frombuffer(mask, dtype=np.uint8).reshape(45, 45).copy(),
            mask_source=o["mask_source"],
            refused=[int(x) for x in o["refused"]],
            retry=bool(o["retry"]),
            own_team=json.loads(json.dumps(team)),
            own_four=[int(x) for x in o["own_four"]],
            own_mirror=bool(o["own_mirror"]),
            seed=int(o["seed"]),
            decision=int(o["decision"]),
            deadline_ms=o.get("deadline_ms"),
            episode=int(o["episode"]),
            key=int(o["key"]),
            lines_at=int(o["lines_at"]),
            _session=self,
            _t0=self._t0,
        )

    def _choose(self, req: DoublesRequest) -> Tuple[int, List[int], Optional[str]]:
        """Asks the player and returns its pair, ranking and notes. A failure or a value of another type
        is an anomaly (`python`) and gives no pair (the session then uses the ranking, else a last
        resort)."""
        try:
            r = self._player.choose(req)
        except (KeyboardInterrupt, SystemExit, GeneratorExit):
            raise
        except BaseException as e:
            self._core.note_anomaly("python", "seq %d: player raised %s" % (req.seq, type(e).__name__))
            return -1, [], None
        if not isinstance(r, dict):
            self._core.note_anomaly("python", "seq %d: player gave %s, not a dict" % (req.seq, type(r).__name__))
            return -1, [], None
        pair = r.get("pair")
        if not isinstance(pair, numbers.Integral) or isinstance(pair, bool):
            self._core.note_anomaly("python", "seq %d: pair is %s, not an int" % (req.seq, type(pair).__name__))
            pair = -1
        elif not 0 <= int(pair) < N_PAIRS:
            self._core.note_anomaly("python", "seq %d: pair outside 0..%d" % (req.seq, N_PAIRS - 1))
            pair = -1
        ranking: List[int] = []
        rk = r.get("ranking")
        if rk is not None:
            try:
                ints = [int(x) for x in rk if isinstance(x, numbers.Integral) and not isinstance(x, bool)]
            except TypeError:
                ints = []
                self._core.note_anomaly("python", "seq %d: ranking is not a list" % req.seq)
            ranking = [x for x in ints if 0 <= x < N_PAIRS]
            if len(ranking) < len(ints):
                self._core.note_anomaly("python", "seq %d: ranking items outside 0..%d" % (req.seq, N_PAIRS - 1))
        notes = r.get("notes")
        if notes is None:
            notes = self._hook("decision_notes")
        text = None
        if notes is not None:
            try:
                text = json.dumps(notes, allow_nan=False)
            except (TypeError, ValueError):
                self._core.note_anomaly("python", "seq %d: notes are not JSON" % req.seq)
        return int(pair), ranking, text

    def _pick(self, ctx: Dict[str, Any]) -> List[int]:
        """Asks the Python picker for four roster indices; a failure is an anomaly and gives none."""
        start = self._start or {}
        c = {"battle": ctx.get("battle"), "seed": int(ctx.get("seed", 0)), "own_team": start.get("own_team"), "opp_preview": start.get("opp_preview"), "seat": start.get("seat")}
        try:
            p = [int(x) for x in self._picker.picks(c)]
        except (KeyboardInterrupt, SystemExit, GeneratorExit):
            raise
        except BaseException as e:
            self._core.note_anomaly("python", "picker raised %s" % type(e).__name__)
            return []
        return p

    def _dispatch(self) -> None:
        """Makes the hook calls the core asked for, in order."""
        for e in json.loads(self._core.take_events()):
            h = e.get("hook")
            if h == "new_battle":
                self._hook("new_battle", e.get("tag"), e.get("resend", False))
            elif h == "battle_end":
                self._hook("battle_end", e.get("result"))
            elif h == "observe":
                req = {k: e.get(k) for k in ("seq", "kind", "when", "turn")}
                self._hook("observe", req, e.get("pair"), e.get("how"))
            elif h == "observe_picks":
                self._hook("observe", {"kind": 0}, None, e.get("how"))

    def _hook(self, name: str, *args: Any) -> Any:
        """Calls the player's optional hook `name`; a failure is an anomaly, never raised."""
        f = getattr(self._player, name, None)
        if not callable(f):
            return None
        try:
            return f(*args)
        except (KeyboardInterrupt, SystemExit, GeneratorExit):
            raise
        except BaseException as e:
            self._core.note_anomaly("python", "hook %s raised %s" % (name, type(e).__name__))
            return None

    def _publish(self, req: Optional[DoublesRequest]) -> None:
        """Publishes the status and open-request copies that `status()` and `open_request()` read."""
        s = json.loads(self._core.status())["status"]
        s["player_status"] = self._hook("status")
        self._snap_status = s
        self._snap_open = req

    # ------------------------------------------------------------------ what the session holds

    def status(self, battle: Optional[str] = None) -> Dict[str, Any]:
        """Returns the `status` body (contracts/LIVE-DOUBLES.md section 6.4) as published last; takes no
        lock."""
        s = dict(self._snap_status)
        s["held"] = s.get("battle") is not None and (battle is None or battle == s.get("battle"))
        return s

    def open_request(self) -> Optional[DoublesRequest]:
        """Returns the request the player is being asked, or None; takes no lock."""
        return self._snap_open

    def lines(self) -> List[str]:
        """Returns a copy of the lines held, header first."""
        with self._lock:
            return list(self._core.lines())

    @property
    def anomalies(self) -> List[Dict[str, Any]]:
        """Everything that did not fit, as ``{"source", "at", "what"}``."""
        with self._lock:
            return [{"source": s, "at": at, "what": w} for s, at, w in self._core.anomalies]

    @property
    def corrections(self) -> List[Dict[str, Any]]:
        """What the log put right, as ``{"at", "what"}``."""
        with self._lock:
            return [{"at": at, "what": w} for at, w in self._core.corrections]

    @property
    def tag(self) -> Optional[str]:
        """The `battle` tag of the battle held, or None."""
        with self._lock:
            return self._core.tag

    @property
    def ended(self) -> bool:
        """Whether the battle held has ended."""
        with self._lock:
            return self._core.ended

    @property
    def restarts(self) -> int:
        """How many times the battle held was resent from its `battle_start`."""
        with self._lock:
            return self._core.restarts

    def close(self) -> None:
        """Does nothing: nothing is held open between messages (the record is closed at `battle_end`)."""

    def __enter__(self) -> "DoublesSession":
        return self

    def __exit__(self, *exc: Any) -> None:
        self.close()


class _BoardSession(DoublesSession):
    """A session on a stand-in reference board, for tests and checks only, never a live battle.
    `board="test_offer"`: the offer alone, every move at either foe whatever the move; `board="truth"`
    with `truth` (`{"teams": [six sets of p1, six of p2], "four": [p1's four as played, p2's]}`): the
    true sheets of both sides."""

    def __init__(self, *, board: str, truth: Optional[Dict[str, Any]] = None, **kwargs: Any) -> None:
        self._board = (board, None if truth is None else json.dumps(truth))
        super().__init__(**kwargs)


def main(argv: Optional[List[str]] = None) -> int:
    """Runs a DoublesSession over stdin and stdout (see the module docstring); returns the exit code."""
    ap = argparse.ArgumentParser(prog="python -m champions_gym.doubles_live", description="CG doubles live session: JSON lines on stdin, one reply line per input line on stdout.")
    ap.add_argument("--ruleset", required=True)
    ap.add_argument("--player", default="random")
    ap.add_argument("--player-args", default=None, help="JSON object of keyword arguments for module:Class")
    ap.add_argument("--seed", type=int, default=0)
    ap.add_argument("--log-dir", default=None)
    ap.add_argument("--picker", default="random")
    ap.add_argument("--versions", type=int, default=8)
    ap.add_argument("--options", default="")
    ap.add_argument("--builds", default=None, help="builds file of the versions")
    ap.add_argument("--brings", default=None, help="counts file of the versions")
    a = ap.parse_args(argv)
    stdin = open(sys.stdin.fileno(), "r", encoding="utf-8", errors="replace", newline=None, closefd=False)
    stdout = open(sys.stdout.fileno(), "w", encoding="utf-8", newline="\n", closefd=False)
    try:
        tables = None
        if a.builds is not None or a.brings is not None:
            from .versions import doubles_tables

            tables = doubles_tables(a.builds, a.brings)
        session = DoublesSession(
            ruleset=a.ruleset,
            player=a.player,
            player_args=json.loads(a.player_args) if a.player_args else None,
            seed=a.seed,
            log_dir=a.log_dir,
            picker=a.picker,
            versions=a.versions,
            options=a.options,
            tables=tables,
        )
    except Exception as e:
        print("champions_gym.doubles_live: %s" % e, file=sys.stderr)
        return 2
    board = "guessed versions" if tables is not None else "no reference board (no --builds/--brings): turn requests get no orders"
    print("champions_gym.doubles_live: player %s, seed %d; %s" % (session.player_name, a.seed, board), file=sys.stderr)
    with session:
        for line in stdin:
            line = line.rstrip("\r\n")
            reply = session.handle(line)
            stdout.write(json.dumps(reply, ensure_ascii=False) + "\n")
            stdout.flush()
    return 0


if __name__ == "__main__":
    sys.exit(main())
