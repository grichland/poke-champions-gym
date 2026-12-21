"""A match runner: plays N singles games between two Players with strict turn-taking, asking one seat
per game at each step. Each Player gets its seat's Battle."""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any, List, Optional, Union

from .env import N_ACTIONS, BatchEnv, mix_seed
from .player import BuiltinPlayer, Player


@dataclass
class GameRecord:
    """One finished game of `play_games`."""

    winner: int  # 0 or 1; -1 tie or truncated
    turns: int
    truncated: bool
    team_ids: Optional[tuple] = None  # pool indices of (seat 0's, seat 1's) team
    team_names: Optional[tuple] = None  # their team objects' "id" (None without one)
    team_builds: Optional[tuple] = None  # per team, the build alternative drawn per member (-1 a plain set)


@dataclass
class MatchResult:
    """The games of one `play_games` call and the refusals counted over them."""

    games: List[GameRecord] = field(default_factory=list)
    refusals: int = 0  # orders the State refused that the Battle allowed (the seat was asked again)

    @property
    def wins(self) -> List[int]:
        """Games won by seat 0 and by seat 1."""
        return [sum(g.winner == s for g in self.games) for s in (0, 1)]

    @property
    def ties(self) -> int:
        """Games that ended in a tie (truncated games not included)."""
        return sum(g.winner < 0 and not g.truncated for g in self.games)

    @property
    def truncated(self) -> int:
        """Games stopped at `max_steps`."""
        return sum(g.truncated for g in self.games)


def _player(p: Union[Player, str], seed: int) -> Player:
    """Returns `p`, or the built-in player named `p`."""
    return BuiltinPlayer(p, seed) if isinstance(p, str) else p


def _picker(p: Player) -> Any:
    """A Player's team preview as a BatchEnv picker: a built-in one by name (in Rust), else its
    `teampreview`; seeded random picks when it has none."""
    if isinstance(p, BuiltinPlayer):
        return p.name
    if type(p).teampreview is Player.teampreview or not callable(getattr(p, "teampreview", None)):
        return None
    return p.teampreview


def play_games(
    p0: Union[Player, str],
    p1: Union[Player, str],
    n_games: int,
    teams: Optional[str] = None,
    seed: int = 0,
    batch: int = 256,
    team_mode: str = "real",
    max_steps: int = 1000,
    rule: str = "battle",
    recent: Optional[int] = None,
    since: Optional[str] = None,
    picker: Any = None,
) -> MatchResult:
    """Plays `n_games` games, `p0` on seat 0 and `p1` on seat 1, `batch` at a time. A Player may be given by
    the name of a built-in one (`BUILTIN_PLAYERS`). Each batch slot plays one game; slots that
    finished early are stepped with their first legal action until the batch is done. `teams`: a teams.json
    path, or None for the pool shipped with the package; `recent`, `since`: only its most recent teams
    (`BatchEnv`). Team preview: each Player's `teampreview` (a
    built-in one's in Rust), or seeded random picks for a Player without one; `picker` (a `BatchEnv` picker,
    or a pair) replaces them, e.g. ``"observed"`` or ``"observed:tower"`` (the teams' recorded brings).
    Teams are drawn by the file's own ``"weight"`` when it gives them; each `GameRecord` carries the teams
    played (`team_ids`, `team_names`, `team_builds`)."""
    players = (_player(p0, mix_seed(seed, 100)), _player(p1, mix_seed(seed, 101)))
    out = MatchResult()
    rnd = 0
    while len(out.games) < n_games:
        b = min(batch, n_games - len(out.games))
        pk = (_picker(players[0]), _picker(players[1])) if picker is None else picker
        env = BatchEnv(teams, b, mix_seed(seed, rnd), team_mode, max_steps, rule, picker=pk, recent=recent, since=since)
        rnd += 1
        finished = [False] * b
        left = b
        actions = [0] * b
        while left:
            # Raw bytes from the extension: indexable per game with or without numpy.
            seat, kind, mask = env._e.observe()
            for g in range(b):
                if finished[g]:
                    actions[g] = mask[g * N_ACTIONS : (g + 1) * N_ACTIONS].index(1)
                    continue
                actions[g] = players[seat[g]].action_for(env._e.battle(g))
            env.act(actions)
            r = env.results()
            ended = None
            for g in range(b):
                if r.done[g] and not finished[g]:
                    finished[g] = True
                    left -= 1
                    if ended is None:
                        ended = env._e.ended_teams()
                    ids, builds, names = ended
                    tid = (int.from_bytes(ids[g * 8 : g * 8 + 4], "little"), int.from_bytes(ids[g * 8 + 4 : g * 8 + 8], "little"))
                    tb = tuple(tuple((x - 256 if x > 127 else x) for x in builds[g * 12 + 6 * s : g * 12 + 6 * s + 6]) for s in (0, 1))
                    out.games.append(GameRecord(int(r.winner[g]), int(r.turns[g]), bool(r.truncated[g]), tid, tuple(names[g]), tb))
        out.refusals += env._e.counters()[0]
    return out
