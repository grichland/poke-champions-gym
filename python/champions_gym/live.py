"""The singles live session: the game controller's messages (contracts/LIVE.md section 2) in, the
package's answers (section 3) out.

    from champions_gym.live import Session
    s = Session(player="tower")             # a built-in name, "module:Class", or a Player object
    for msg in messages:                    # dicts (or JSON text), in the order the controller sends them
        reply = s.handle(msg)               # {"picks": [...]}, {"seq": N, "order": {...}, "notes": {...}}, or None

The Battle is built by the Rust Builder, the same code that builds training Battles. `handle` never
raises: a message it cannot read gets `{"error": ...}` and the session stays usable. A restart resends the
battle from `battle_start` (same `battle` tag): requests already answered get the same answers.

Threads: a Session may be made on one thread and used from any other, one call at a time. Calls from
several threads at once are serialised by a lock held for the whole call (a Python Player is called
inside it, on the calling thread, with the GIL as usual).

`{"type": "status"}` (optional `"battle"`) is not part of a battle: it is answered with
`{"status": {...}}` (the battle held, anomalies, corrections, the open request, contract and package
versions), changes nothing and is not written to the record. Every picks or order reply carries the running
counts `notes.anomalies` and `notes.corrections`.

As a process: `python -m champions_gym.live --player tower [--seed N] [--log-dir D] [--player-args JSON]`
reads one JSON message per line on stdin and writes exactly one line per input line on stdout (the reply,
or `null`), flushed per line; diagnostics go to stderr.
"""

from __future__ import annotations

import argparse
import importlib
import json
import os
import re
import sys
import threading
from typing import Any, Dict, List, Optional, Union

from . import _cg

# Request kinds, as the extension numbers them.
KIND_PREVIEW = 0
KIND_TURN = 1
KIND_REPLACE = 2


def builtin_names() -> List[str]:
    """Returns the built-in players a live Session can run (`BUILTIN_PLAYERS` filtered by the live
    registry)."""
    return [n for n in _cg.BUILTIN_PLAYERS if _cg.live_has_player(n)]


class Session:
    """One live battle at a time. Every argument is a keyword a config can give.

    `player`: a built-in player's name (`builtin_names()`), "module:attr" (a class or factory, called
    with `player_args` as keyword arguments, or a Player object), or a Player object: one with
    `choose_move(battle)` (an action 0..10) and optionally `teampreview(battle)` (three roster indices,
    lead first), like `champions_gym.Player`. The object gets the same `champions_gym.Battle` the rest of
    the package uses; `champions_gym.tensors(battle)` works on it (turn and replace requests).
    An unknown name or a broken path raises here, not at the first request.
    `fallback`: the built-in player that answers a preview request when the Player has no `teampreview`,
    raises in it, or gives picks that are not three different roster indices (None: the first three).
    Team preview is not a model decision: a NeuralPlayer's `teampreview` gives its own fallback's picks.
    `seed`: a built-in player's source for request `seq` is seeded `mix_seed(seed, seq)`.
    `log_dir`: every message and every reply is appended to `<log_dir>/<battle tag>.jsonl`, one JSON
    line each, flushed per line, and closed at `battle_end` (the file reads back with the `replay` tool).
    Other keywords are accepted for later versions, ignored, and listed in `ignored_options`.

    Optional Player hooks (contracts/LIVE.md section 3), each called when the object has it: `new_battle(tag,
    resend)` at an accepted `battle_start` (`resend`: the battle held, sent again); `battle_end(result)`;
    `observe(battle, action, how)` for a request answered without asking (replayed, `played`, given picks,
    repeated after a resend), with the Battle as it was at that request; `status()` for the `status`
    answer's `player_status`; `decision_notes()` for `notes.model` of the reply it was just asked for;
    `search_notes()` for its `notes.search`. `player="lookahead@..."` with `player_args={"scorer":
    "module:attr", "scorer_args": {...}}` is lookahead with that scorer (`champions_gym.scorer`).
    """

    def __init__(self, player: Any = "tower", seed: int = 0, log_dir: Optional[str] = None, player_args: Optional[Dict[str, Any]] = None,
                 fallback: Optional[str] = "tower", **options: Any):  # fmt: skip
        if fallback is not None and not _cg.live_has_player(fallback):
            raise ValueError("fallback %r is not a built-in player (%s)" % (fallback, ", ".join(builtin_names())))
        self.fallback = fallback
        player = load_player(player, player_args, seed)
        if isinstance(player, str):
            self._builtin: Optional[str] = player
            self._player: Any = None
            self.player_name = player
        else:
            if not (callable(getattr(player, "choose_move", None)) or callable(getattr(player, "choose", None))):
                raise TypeError("player needs choose_move(battle) (and optionally teampreview(battle))")
            self._builtin = None
            self._player = player
            self.player_name = str(getattr(player, "name", None) or type(player).__name__)
        self.seed = int(seed)
        self.log_dir = log_dir
        self.ignored_options = sorted(options)
        if options:
            print("champions_gym.live: ignored options %s" % ", ".join(self.ignored_options), file=sys.stderr)
        self.last_reply: Optional[Dict[str, Any]] = None
        self._core = _cg.LiveCore()
        self._errors: List[str] = []
        self._log = None
        self._log_tag: Optional[str] = None
        self._closing = False
        self._lock = threading.RLock()

    # ------------------------------------------------------------------ the protocol

    def handle(self, message: Union[Dict[str, Any], str, bytes]) -> Optional[Dict[str, Any]]:
        """Handles one message and returns its answer: picks, an order, None (no answer), or
        ``{"error": ...}``. Never raises, except for KeyboardInterrupt, SystemExit and GeneratorExit."""
        with self._lock:
            try:
                status = self._status_query(message)
                if status is not None:
                    return status
                reply = self._handle(message)
            except (KeyboardInterrupt, SystemExit, GeneratorExit):
                raise
            except BaseException as e:  # never raise into the controller (a Rust panic is a BaseException)
                self._errors.append("handle: %s: %s" % (type(e).__name__, e))
                reply = {"error": "internal error: %s: %s" % (type(e).__name__, e)}
            if reply is not None:
                self.last_reply = reply
                self._write(reply)
            if self._closing:
                # The battle's record is complete; a later message for it appends to the same file.
                self._closing = False
                self.close()
            return reply

    def _handle(self, message: Any) -> Optional[Dict[str, Any]]:
        """`handle` without the lock and the error guard: records the message, feeds it to the core,
        calls the Player's hooks, asks for an answer when one is due and adds the running counts."""
        if isinstance(message, (bytes, bytearray)):
            message = bytes(message).decode("utf-8", errors="replace")
        if isinstance(message, str):
            text = message
            try:
                obj = json.loads(text)
            except ValueError:
                obj = None
        elif isinstance(message, dict):
            obj = message
            text = json.dumps(message, ensure_ascii=False)
        else:
            self._open_log(None)
            self._write({"unparsed": repr(message)})
            return {"error": "message is not a JSON object"}
        tag = obj.get("battle") if isinstance(obj, dict) else None
        if isinstance(obj, dict) and obj.get("type") == "battle_start" or self._log_tag is None:
            self._open_log(tag if isinstance(tag, str) else None)
        self._write(obj if obj is not None else {"unparsed": text})
        prev_tag, prev_restarts = self._core.tag, self._core.restarts
        step, reply, seq, kind = self._core.handle(text)
        typ = obj.get("type") if isinstance(obj, dict) else None
        self._closing = typ == "battle_end"
        if typ == "battle_start" and step == 0:
            resend = prev_tag is not None and prev_tag == self._core.tag and self._core.restarts > prev_restarts
            self._hook("new_battle", self._core.tag, resend=resend)
        elif typ == "battle_end" and step == 0:
            self._hook("battle_end", obj.get("result"))
        if step == 0:
            return None
        if step == 1:
            out = json.loads(reply)
            self._observe()
        else:
            out = json.loads(self._ask(seq, kind))
        if isinstance(out, dict) and "error" not in out and ("order" in out or "picks" in out or "replayed" in out):
            notes = out.get("notes")
            if not isinstance(notes, dict):
                notes = out["notes"] = {}
            a, c = self._core.counts()
            notes["anomalies"] = a + len(self._errors)
            notes["corrections"] = c
            if step == 2 and self._player is not None:
                m = self._hook("decision_notes")
                if m is not None:
                    notes["model"] = m
                s = self._hook("search_notes")
                if isinstance(s, dict):
                    notes["search"] = s
        return out

    def _hook(self, name: str, *args: Any, **kw: Any) -> Any:
        """Calls the Player's optional hook `name`; a failure is recorded, never raised."""
        f = getattr(self._player, name, None) if self._player is not None else None
        if not callable(f):
            return None
        try:
            return f(*args, **kw)
        except (KeyboardInterrupt, SystemExit, GeneratorExit):
            raise
        except BaseException as e:
            self._errors.append("player %s.%s raised %s: %s" % (self.player_name, name, type(e).__name__, e))
            return None

    def _observe(self) -> None:
        """Reports a request answered without asking the Player: its optional `observe(battle, action,
        how)` gets the Battle as it was at that request and what was played (preview: the three
        picks)."""
        if self._player is None or not callable(getattr(self._player, "observe", None)):
            return
        ans = self._core.answered()
        if ans is None:
            return
        battle, action, picks, how = ans
        if battle.kind == KIND_PREVIEW:
            action = [int(x) for x in picks] if picks else None
        self._hook("observe", battle, action, how)

    def _status_query(self, message: Any) -> Optional[Dict[str, Any]]:
        """Returns the answer to ``{"type": "status"}``, else None (a battle message)."""
        obj = message
        if isinstance(message, (str, bytes, bytearray)):
            text = bytes(message).decode("utf-8", errors="replace") if not isinstance(message, str) else message
            if '"status"' not in text:
                return None
            try:
                obj = json.loads(text)
            except ValueError:
                return None
        if not (isinstance(obj, dict) and obj.get("type") == "status"):
            return None
        return {"status": self.status(obj.get("battle"))}

    def status(self, battle: Optional[str] = None) -> Dict[str, Any]:
        """Returns what the Session holds (the `status` message's answer). `held` is false when `battle` names
        another battle than the one held."""
        from . import __version__

        with self._lock:
            o = self._core.open_request()
            kinds = {KIND_PREVIEW: "preview", KIND_TURN: "turn", KIND_REPLACE: "replace"}
            return {
                "battle": self._core.tag,
                "held": battle is None or battle == self._core.tag,
                "ended": self._core.ended,
                "restarts": self._core.restarts,
                "messages": self._core.messages,
                "open_request": None if o is None else {"seq": o[0], "kind": kinds.get(o[1], o[1])},
                "anomalies": self.anomalies,
                "corrections": self.corrections,
                "player": self.player_name,
                "player_status": self._hook("status"),
                "contract": _cg.CONTRACT_VERSION,
                "version": __version__,
            }

    def _ask(self, seq: int, kind: int) -> str:
        """Asks the player for request `seq` and returns the reply text; a failing Python player falls
        back (the fallback's picks, or the first legal action) and the failure is recorded."""
        if self._builtin is not None:
            return self._core.builtin(self._builtin, self.seed)
        p = self._player
        battle = self._core.battle()
        try:
            if kind == KIND_PREVIEW:
                tp = getattr(p, "teampreview", None)
                if not callable(tp):
                    return self._preview_fallback()
                r = tp(battle)
                picks = [int(x) for x in r]
                if len(picks) != 3 or not _cg.picks_ok(tuple(picks)):
                    self._errors.append("seq %d: player %s gave picks %r" % (seq, self.player_name, r))
                    return self._preview_fallback()
                return self._core.answer_picks(picks, self.player_name)
            f = getattr(p, "choose_move", None) or p.choose
            return self._core.answer(int(f(battle)), self.player_name)
        except (KeyboardInterrupt, SystemExit, GeneratorExit):
            raise
        except BaseException as e:  # the player failed: the fallback's picks or the first legal action, recorded
            self._errors.append("seq %d: player %s raised %s: %s" % (seq, self.player_name, type(e).__name__, e))
            if kind == KIND_PREVIEW:
                return self._preview_fallback()
            return self._core.answer(-1, self.player_name)

    def _preview_fallback(self) -> str:
        """Answers the open preview with the Session's fallback player (the first three without one)."""
        if self.fallback is None:
            return self._core.answer_picks([], self.player_name)
        return self._core.builtin(self.fallback, self.seed)

    # ------------------------------------------------------------------ what the session holds

    @property
    def battle(self) -> Any:
        """The Battle now, with the open request's `kind` and `mask` (kind 3 and an empty mask with none)."""
        with self._lock:
            return self._core.battle()

    def game(self, opponent: List[Dict[str, Any]], seat: int = 0, genders: Optional[List[Optional[str]]] = None, seed: int = 0) -> tuple:
        """Builds an engine Game at the open turn or replace request, for lookahead: ``(game, rejected)``.

        `opponent`: one dict per opposing Pokémon brought, lead first (the one that led must be first and
        every one seen must be there): ``{"slot": preview index 0..5, "moves": [...], "item": str ("" for
        none), "ability": str, "nature": str, "points": [hp, atk, def, spa, spd, spe] or a dict, "gender":
        "M"/"F"}``; every key but `slot` may be left out. What the Battle revealed (moves used, item,
        ability, Mega) always wins over a guess. Each guess that is not used is in `rejected` as
        ``(pokemon, field, reason)``: an unknown id, a move the species cannot learn, an ability or Mega
        Stone it cannot have, more than 32 points in a stat or 66 in all, or a guess the Battle
        contradicts. Fallbacks: the revealed moves only; the revealed item, else none; the revealed
        ability, else the species' first; nature Serious; no points. `genders`: ours by team index ("M"
        or "F"; the Battle does not hold them). `seat`: our seat in the Game (0 or 1).

        The Game's State holds what the Battle knows (`champions_gym.env.UNKNOWN` lists what it cannot
        and the rule used). Our seat's views (`game.battle(seat)`, `game.tensors(seat)`) are this
        Session's Battle, continued with the rows of each step; the opposing seat's Battle is not known
        and raises. A replace request is built as a replacement between turns: the rows of its turn
        have not been read yet (the live order), so the State is the Battle's last turn with our active
        (or the one already sent in this turn) to be replaced. The Pokemon that led, as the Battle saw it,
        is put first: under an opposing Illusion that is the disguise, so true guesses with the real lead
        first get one `(pokemon, "brought", "it led: put first")` entry and the State follows what was
        seen. A move our Battle forbids (a refusal at this request included) is not offered by the State;
        one refused bench member still is (the State has no flag for it). Raises CGError when no Game can
        be built (no open request, a seen Pokémon missing from `opponent`, a Pokémon with no move known
        or guessed)."""
        from .env import Game

        with self._lock:
            g, rejected = self._core.game(list(opponent), seat, None if genders is None else list(genders), seed)
        return Game(g), rejected

    def legal_actions(self) -> List[int]:
        """Returns the open turn or replace request's legal actions 0..10 (preview: none)."""
        with self._lock:
            return self._core.legal_actions()

    def legal_orders(self) -> List[tuple]:
        """Returns ``[(action, order dict)]`` of the open turn or replace request: what each legal
        action is sent as."""
        with self._lock:
            return [(a, json.loads(o)) for a, o in self._core.legal_orders()]

    @property
    def open_request(self) -> Optional[tuple]:
        """(seq, kind) of the open request (kind 0 preview, 1 turn, 2 replace), or None."""
        with self._lock:
            return self._core.open_request()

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

    @property
    def corrections(self) -> List[Dict[str, Any]]:
        """What the log put right: the picks (contracts/LIVE.md section 5, rule 32, or a later preview fallback)
        and our recorded choice where a row of ours names another (rule 31). Not anomalies."""
        with self._lock:
            return [{"at": at, "what": w} for at, w in self._core.corrections()]

    @property
    def anomalies(self) -> List[Dict[str, Any]]:
        """Everything that did not fit: the Builder's anomalies ("builder"), protocol problems ("session"),
        caught errors ("internal", "python")."""
        with self._lock:
            out = [{"source": s, "at": at, "what": w} for s, at, w in self._core.anomalies()]
            out += [{"source": "python", "at": None, "what": w} for w in self._errors]
            return out

    # ------------------------------------------------------------------ the record

    def _open_log(self, tag: Optional[str]) -> None:
        """Opens (appending) the record of battle `tag` in `log_dir`, closing another battle's."""
        if not self.log_dir:
            return
        name = re.sub(r"[^A-Za-z0-9._-]", "_", tag) if tag else "unknown"
        if self._log is not None and name == self._log_tag:
            return
        self.close()
        try:
            os.makedirs(self.log_dir, exist_ok=True)
            self._log = open(os.path.join(self.log_dir, name + ".jsonl"), "a", encoding="utf-8", newline="\n")
            self._log_tag = name
        except OSError as e:
            self._errors.append("log: %s" % e)
            self._log = None

    def _write(self, obj: Any) -> None:
        """Appends one JSON line to the open record; a failure is recorded, never raised."""
        if self._log is None:
            return
        try:
            self._log.write(json.dumps(obj, ensure_ascii=False) + "\n")
            self._log.flush()
        except (OSError, TypeError, ValueError) as e:
            self._errors.append("log: %s" % e)

    def close(self) -> None:
        """Closes the open record file, if any. The Session stays usable."""
        with self._lock:
            self._close()

    def _close(self) -> None:
        """`close` without the lock."""
        if self._log is not None:
            try:
                self._log.close()
            except OSError:
                pass
        self._log = None
        self._log_tag = None

    def __enter__(self) -> "Session":
        return self

    def __exit__(self, *exc: Any) -> None:
        self.close()


def load_player(spec: Any, player_args: Optional[Dict[str, Any]] = None, seed: int = 0) -> Any:
    """Resolves a player spec: a built-in name (checked; returned as the name, or as a `ScorerPlayer`
    with a ``"scorer"`` argument), "module:attr" (a class or factory is called with `player_args`), or
    an object, returned as it is."""
    args = dict(player_args or {})
    if not isinstance(spec, str):
        if args:
            raise TypeError("player_args need a player given as a name or a 'module:attr' path")
        return spec
    # A ':' after the '@' is part of an option (a builds file path), not module:attr.
    if ":" not in spec.split("@", 1)[0]:
        scorer = args.pop("scorer", None) if spec.split("@", 1)[0] == "lookahead" else None
        scorer_args = args.pop("scorer_args", None) if scorer is not None else None
        if args and spec.split("@", 1)[0] == "lookahead" and set(args) <= {"builds", "brings", "leads"}:
            for key in ("builds", "brings", "leads"):
                if key in args:
                    path = str(args.pop(key))
                    if "," in path:
                        raise ValueError("lookahead %s file path %r: no commas" % (key, path))
                    spec = spec + ("," if "@" in spec else "@") + key + "=" + path
        if args:
            raise TypeError("built-in player %r takes no player_args (lookahead takes {'builds': FILE, 'brings': FILE, 'leads': FILE, 'scorer': 'module:attr', 'scorer_args': {...}})" % spec)
        if scorer is not None:
            from .scorer import ScorerPlayer

            return ScorerPlayer(spec, scorer=scorer, scorer_args=scorer_args, seed=seed)
        if not _cg.live_has_player(spec):
            raise ValueError("no built-in player %r (built-in: %s; or give 'module:attr')" % (spec, ", ".join(builtin_names())))
        return spec
    mod, attr = spec.split(":", 1)
    obj: Any = importlib.import_module(mod)
    for part in attr.split("."):
        obj = getattr(obj, part)
    if isinstance(obj, type) or not (callable(getattr(obj, "choose_move", None)) or callable(getattr(obj, "choose", None))):
        if not callable(obj):
            raise TypeError("%s is neither a Player, a class nor a factory" % spec)
        return obj(**args)
    if args:
        raise TypeError("%s is a Player object; player_args need a class or factory" % spec)
    return obj


def main(argv: Optional[List[str]] = None) -> int:
    """Runs a Session over stdin and stdout (see the module docstring); returns the exit code."""
    ap = argparse.ArgumentParser(prog="python -m champions_gym.live", description="CG live session: JSON lines on stdin, one reply line per input line on stdout.")
    ap.add_argument("--player", default="tower", help="a built-in player's name, or module:Class (or module:factory)")
    ap.add_argument("--player-args", default=None, help="JSON object of keyword arguments for module:Class")
    ap.add_argument("--seed", type=int, default=0)
    ap.add_argument("--log-dir", default=None)
    a = ap.parse_args(argv)
    stdin = open(sys.stdin.fileno(), "r", encoding="utf-8", errors="replace", newline=None, closefd=False)
    stdout = open(sys.stdout.fileno(), "w", encoding="utf-8", newline="\n", closefd=False)
    try:
        session = Session(a.player, seed=a.seed, log_dir=a.log_dir, player_args=json.loads(a.player_args) if a.player_args else None)
    except Exception as e:
        print("champions_gym.live: %s" % e, file=sys.stderr)
        return 2
    print("champions_gym.live: player %s, seed %d, log %s" % (session.player_name, a.seed, a.log_dir), file=sys.stderr)
    with session:
        for line in stdin:
            line = line.rstrip("\r\n")
            reply = session.handle(line) if line.strip() else {"error": "empty line"}
            stdout.write(json.dumps(reply, ensure_ascii=False) + "\n")
            stdout.flush()
    return 0


if __name__ == "__main__":
    sys.exit(main())
