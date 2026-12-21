"""Champions Gym: a Pokémon Champions battle simulator with a batched Python interface.

The package wraps the Rust engine (the compiled ``_cg`` extension) and exposes the singles
environment (``BatchEnv``, ``Game``), the doubles environment (``DoublesEnv``), observation
encoders, built-in players, a match runner, and the singles and doubles live-play sessions.
Everything listed in ``__all__`` is the public API; ``docs/guide.md`` is the user manual.
"""

__version__ = "1.1.0"

from .env import (
    KIND_NONE,
    KIND_PREVIEW,
    KIND_REPLACE,
    KIND_TURN,
    N_ACTIONS,
    N_TURN_ACTIONS,
    TEAMS,
    BatchEnv,
    CGError,
    EndedTeams,
    Game,
    Labels,
    Outcome,
    Outcomes,
    Readout,
    DEFAULT_SINGLES_RULESET,
    RULESETS,
    Results,
    check_teams,
    game_from_battle,
    game_tensors,
    mix_seed,
    picks_ok,
    team_problems,
)
from .doubles import (
    DEFAULT_DOUBLES_RULESET,
    DOUBLES_BUILTIN_PLAYERS,
    DOUBLES_N_ACTIONS,
    DOUBLES_N_PREVIEW_ACTIONS,
    DOUBLES_N_TURN_ACTIONS,
    DOUBLES_TEAMS,
    DoublesEnv,
    DoublesResults,
    DoublesSnapshot,
    doubles_describe_action,
    doubles_move_action,
    doubles_pair,
    doubles_preview_action,
    doubles_preview_picks,
    doubles_twin_check,
    doubles_unpair,
)
from .doubles import DoublesLabels, DoublesObs, doubles_obs_spec, new_doubles_obs
from .doubles import DoublesOpenObs, doubles_open_check, doubles_open_spec, new_doubles_open_obs
from .doubles import DoublesCellOrigin, DoublesCells, doubles_cell_seed
from .replays import DoublesReplays, ReplayLabels, ReplayResults, new_replay_labels
from .versions import SINGLE_PAIR, DoublesTables, DoublesVersions, DoublesVersionsHistory, doubles_tables, doubles_versions
from .obs import DTYPES, FEATURES, NATURES, SHAPES, VOCAB, Feature, OppSets, Tensors, learnset_table, new_opp_sets, new_tensors, tensors
from .player import BUILTIN_PLAYERS, Battle, BuiltinPlayer, Player, RandomPlayer, Request, builtin_player, rule_mask
from .runner import GameRecord, MatchResult, play_games

__all__ = [
    "__version__",
    "BUILTIN_PLAYERS",
    "Battle",
    "BatchEnv",
    "BuiltinPlayer",
    "CGError",
    "DOUBLES_BUILTIN_PLAYERS",
    "DOUBLES_N_ACTIONS",
    "DOUBLES_N_PREVIEW_ACTIONS",
    "DOUBLES_N_TURN_ACTIONS",
    "DOUBLES_TEAMS",
    "DTYPES",
    "DoublesEnv",
    "DoublesResults",
    "DoublesSnapshot",
    "EndedTeams",
    "FEATURES",
    "Feature",
    "Game",
    "GameRecord",
    "Labels",
    "KIND_NONE",
    "KIND_PREVIEW",
    "KIND_REPLACE",
    "KIND_TURN",
    "MatchResult",
    "N_ACTIONS",
    "N_TURN_ACTIONS",
    "NATURES",
    "OppSets",
    "Outcome",
    "Outcomes",
    "Player",
    "RandomPlayer",
    "Request",
    "RULESETS",
    "DEFAULT_SINGLES_RULESET",
    "DEFAULT_DOUBLES_RULESET",
    "Readout",
    "Results",
    "SHAPES",
    "TEAMS",
    "Tensors",
    "VOCAB",
    "builtin_player",
    "check_teams",
    "doubles_describe_action",
    "doubles_move_action",
    "doubles_pair",
    "doubles_preview_action",
    "doubles_preview_picks",
    "doubles_twin_check",
    "doubles_unpair",
    "game_from_battle",
    "game_tensors",
    "learnset_table",
    "mix_seed",
    "new_opp_sets",
    "new_tensors",
    "picks_ok",
    "play_games",
    "rule_mask",
    "team_problems",
    "tensors",
]

__all__ += ["DoublesLabels", "DoublesObs", "doubles_obs_spec", "new_doubles_obs"]
__all__ += ["DoublesOpenObs", "doubles_open_check", "doubles_open_spec", "new_doubles_open_obs"]
__all__ += ["DoublesCellOrigin", "DoublesCells", "doubles_cell_seed"]
__all__ += ["DoublesReplays", "ReplayLabels", "ReplayResults", "new_replay_labels"]
__all__ += ["DoublesTables", "DoublesVersions", "DoublesVersionsHistory", "SINGLE_PAIR", "doubles_tables", "doubles_versions"]

# The doubles live session is imported on first use, so that `python -m champions_gym.doubles_live`
# finds it not yet imported and runs it exactly once, as ``__main__``.
_DOUBLES_LIVE = ("DoublesRequest", "DoublesSession", "VersionsError", "builtin_doubles_players", "doubles_live_spec")
__all__ += list(_DOUBLES_LIVE)


def __getattr__(name):
    if name in _DOUBLES_LIVE:
        from . import doubles_live

        return getattr(doubles_live, name)
    raise AttributeError("module %r has no attribute %r" % (__name__, name))
