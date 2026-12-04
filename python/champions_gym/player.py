"""Players, in poke-env's naming: `teampreview(battle)` and `choose_move(battle)` (alias `choose`).

A Player receives the seat's `Battle` (`_cg.Battle`, read-only): what that seat knows, built from the
battle log events alone, plus the request (`game`, `seat`, `kind`, `mask`, `legal_actions()`). See
`bindings/src/view.rs` for every field. `Request` is the old name of the same object.

Team preview is not an action: `teampreview` returns three roster indices (lead first) and is what a
`BatchEnv` picker or a live Session calls; `choose_move` answers turn and replace requests with an action
0..10 of the shared space.
"""

from __future__ import annotations

import random
from typing import Any, List, Optional, Sequence

from . import _cg
from .env import KIND_NAMES, KIND_PREVIEW

Battle = _cg.Battle
Request = Battle
BUILTIN_PLAYERS = tuple(_cg.BUILTIN_PLAYERS)

Picks = Sequence[int]


def kind_name(battle: Any) -> str:
    return KIND_NAMES[battle.kind]


class Player:
    """Something that chooses. Subclasses implement `teampreview` and `choose_move`.

    `teampreview(battle)` returns three roster indices 0..5, lead first (`BatchEnv(picker=player)` and
    the live Session call it). `choose_move(battle)` returns a turn/replace action 0..10.
    """

    def teampreview(self, battle: Battle) -> Picks:
        raise NotImplementedError

    def choose_move(self, battle: Battle) -> int:
        raise NotImplementedError

    def choose(self, battle: Battle) -> int:
        return self.choose_move(battle)

    def action_for(self, battle: Battle) -> int:
        """The action 0..10 for this turn or replace request (team preview goes to `teampreview`)."""
        if battle.kind == KIND_PREVIEW:
            raise ValueError("team preview is answered by teampreview(battle), not an action")
        return int(self.choose(battle))


class RandomPlayer(Player):
    """Uniform over the legal actions; preview: three different roster indices at random."""

    def __init__(self, seed: Optional[int] = None):
        self.rng = random.Random(seed)

    def teampreview(self, battle: Battle) -> List[int]:
        return self.rng.sample(range(6), 3)

    def choose_move(self, battle: Battle) -> int:
        return self.rng.choice(battle.legal_actions())


class BuiltinPlayer(Player):
    """One of CG's Rust Players by name (`BUILTIN_PLAYERS`: "random", "max_damage", "tower",
    "best_matchup_max_damage", "disciplined", "endgame", "pilot_encore", "pilot_weather", "pilot_hazard",
    "pilot_priority", "lookahead", "pilot_stall", "pilot_pivot", "pilot_sweeper", "pilot_substitute",
    "pilot_status", "pilot_screens", "pilot_trickroom"; a name may carry options after "@" (two turns of
    lookahead: "lookahead@depth=2"; plain "lookahead" is depth 2 averaged over five guessed builds, its other options in
    README "Built-in players"), and every name
    takes `sets=pool|fixed` and `oracle=0|1`, see README "Built-in players"), reading the same Battle. On a
    `BatchEnv` Battle it reads the environment's pool (`sets=pool`) and the opponent's truth (`oracle=1`);
    elsewhere the shipped pool and no truth. As a `BatchEnv` picker it is answered in Rust by its name.

    An action outside the request's mask (possible only when the environment runs the State rule) is
    replaced by the first legal one and counted in `outside_mask`.
    """

    def __init__(self, name: str, seed: int = 0):
        self._p = _cg.RustPlayer(name, seed)
        self.name = name
        self.outside_mask = 0

    def teampreview(self, battle: Battle) -> List[int]:
        return list(self._p.teampreview(battle))

    def choose_move(self, battle: Battle) -> int:
        a = self._p.choose_move(battle)
        if not battle.mask[a]:
            self.outside_mask += 1
            return battle.legal_actions()[0]
        return a


def builtin_player(name: str, seed: int = 0) -> BuiltinPlayer:
    return BuiltinPlayer(name, seed)


def rule_mask(battle: Any, kind: Optional[int] = None, options: str = "rules=1") -> tuple:
    """`lookahead`'s rule masks at a request of `battle` (kind 1 turn, 2 replace; None: its own request) under
    lookahead's rule options: (open actions, 11 entries 0/1; closed actions as (action, rule name))."""
    return _cg.rule_mask(battle, kind, options)
