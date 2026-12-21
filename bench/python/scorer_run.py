"""Plumbing check of `lookahead` with a Python scorer (contracts/SCORER.md), on one thread.

Plays `--games` games of `ScorerPlayer(--name, scorer=Material(history=--history))` against
`--opponent` through `play_games`, half in each seat. Prints the win rate with its standard error
sqrt(p(1-p)/n) and the scorer player's time per decision in ms, split into the search (worlds,
States, mapping, blend), building the positions (steps, their events, the arrays) and the scorer's
call (the batch handed to Python, the material sums, the answers read back). `Material` is a toy
scorer, so the win rate shows that the path works and says nothing about playing strength.

Usage: PYTHONPATH=python python bench/python/scorer_run.py [--games 300] [--seed 4411] [--history 15]
       [--name lookahead] [--opponent tower] [--batch 16]
"""

import argparse
import math
import time

import champions_gym as cg
from champions_gym.scorer import Material, ScorerPlayer


class Timed(ScorerPlayer):
    """A `ScorerPlayer` that sums the wall time (`secs`) and count (`asked`) of its decisions."""
    def __init__(self, *a, **k):
        super().__init__(*a, **k)
        self.secs = 0.0
        self.asked = 0

    def choose_move(self, battle):
        t = time.perf_counter()
        a = super().choose_move(battle)
        self.secs += time.perf_counter() - t
        self.asked += 1
        return a


def main():
    """Plays the games and prints the win rate, the search counts and the time split."""
    ap = argparse.ArgumentParser()
    ap.add_argument("--games", type=int, default=300)
    ap.add_argument("--seed", type=int, default=4411)
    ap.add_argument("--history", type=int, default=15)
    ap.add_argument("--name", default="lookahead")
    ap.add_argument("--opponent", default="tower")
    ap.add_argument("--batch", type=int, default=16)
    a = ap.parse_args()
    p = Timed(a.name, scorer=Material(history=a.history))
    t0 = time.perf_counter()
    half = a.games // 2
    r0 = cg.play_games(p, a.opponent, half, seed=a.seed, batch=a.batch)
    r1 = cg.play_games(a.opponent, p, a.games - half, seed=a.seed + 1, batch=a.batch)
    wall = time.perf_counter() - t0
    wins = r0.wins[0] + r1.wins[1]
    n = len(r0.games) + len(r1.games)
    pr = wins / n
    c = p.counts()
    total = 1000 * p.secs / p.asked
    obs_ms = c["scorer_obs_us"] / 1000 / p.asked
    sc_ms = c["scorer_us"] / 1000 / p.asked
    dec = max(c["scorer_decisions"], 1)
    print("%s (Material, history %d) vs %s: %d games, win rate %.1f%% +- %.1f, wall %.1f s, errors %d" % (a.name, a.history, a.opponent, n, 100 * pr, 100 * math.sqrt(pr * (1 - pr) / n), wall, len(p.errors)))
    print("decisions asked %d, searched %d, calls %d; per searched decision: positions %.1f (history %.1f, through replacements %.1f), game-over lines %.1f, lines left out at the cap %d" % (
        p.asked, c["scorer_decisions"], c["scorer_calls"], c["scorer_positions"] / dec, c["scorer_history"] / dec, c["scorer_replaced"] / dec, c["scorer_ended"] / dec, c["scorer_capped"]))
    print("ms per decision asked: total %.3f = search %.3f + positions (steps, events, arrays) %.3f + scorer call %.3f" % (total, total - obs_ms - sc_ms, obs_ms, sc_ms))


if __name__ == "__main__":
    main()
