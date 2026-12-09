"""Doubles quickstart: the built-in tower player (seat 0) against max_damage (seat 1) on Reg M-D."""

import champions_gym as cg

env = cg.DoublesEnv(games=256, seed=1, threads=4)  # ruleset "regmd-doubles", the shipped 2,500-team pool
wins = done = 0
while done < 1000:
    seat, kind, pos = env.pending()  # who is asked: seat, 0 preview / 1 turn / 2 replace, 0 left / 1 right
    masks = env.masks()  # [256, 90] legal actions of each pending decision
    obs = env.observe()  # what a model would read (contracts/MODEL-DOUBLES.md)
    tower, max_damage = env.builtin_actions("tower"), env.builtin_actions("max_damage")
    actions = [tower[g] if seat[g] == 0 else max_damage[g] for g in range(env.games)]
    assert all(masks[g, actions[g]] for g in range(env.games))
    env.act(actions)
    r = env.results()  # games that ended in this act; they restart with new teams
    for g in range(env.games):
        if r.done[g]:
            done += 1
            wins += r.winner[g] == 0
print("tower vs max_damage: %d games, tower won %.1f%%" % (done, 100.0 * wins / done))
