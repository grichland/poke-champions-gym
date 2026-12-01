#!/usr/bin/env python3
"""Generates legal Reg M-C doubles teams biased to cover the moves and abilities that matter in doubles.

What matters comes from Showdown's data (tools/rig/gen/doubles_pool.js): moves whose target type only means something
with two a side (spread, ally, ally side, random target), moves and abilities whose handlers read allies, several
foes, redirection, the turn order or spread hits, plus a short named list; all kept only when a legal species can
have them. Each team: six species (Species Clause), each built around the least covered relevant move or ability
it can have, a second relevant move when it has one, two attacking moves, a legal item (no item twice, Mega stones
only on their species), stat points and nature from a validated ladder set (tools/rig/data/teams.json). Every team
is checked by Showdown's own validator for gen9championsvgc2026regmc; a rejected team is drawn again.

    RIG_NODE=<node.exe> SHOWDOWN_DIR=<pokemon-showdown checkout> \\
        python tools/rig/gen/doubles_teams.py --teams 300 --seed 1 --out tools/rig/data/doubles/teams.json
"""
import argparse
import collections
import json
import os
import random
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.dirname(HERE))
import driver  # noqa: E402

POOL_JS = os.path.join(HERE, "doubles_pool.js")


def node(mode, stdin=None):
    r = subprocess.run([driver.NODE, POOL_JS, mode], input=stdin, capture_output=True, text=True, encoding="utf-8",
                       cwd=driver.REPO)
    if r.returncode:
        raise RuntimeError(r.stderr[-2000:])
    return json.loads(r.stdout)


class Generator:
    def __init__(self, data, donors, rng):
        self.d, self.rng = data, rng
        self.donors = donors
        self.moves = data["moves"]
        self.rel_moves = {m for m, v in self.moves.items() if v["why"]}
        self.rel_abilities = {a for a, v in data["abilities"].items() if v["why"]}
        self.species = data["species"]
        self.learners = collections.defaultdict(list)
        for sp in self.species:
            for m in sp["moves"]:
                if m in self.rel_moves:
                    self.learners[("move", m)].append(sp)
            for a in sp["abilities"]:
                if a in self.rel_abilities:
                    self.learners[("ability", a)].append(sp)
            for a in sp["megaAbilities"]:
                if a in self.rel_abilities:
                    self.learners[("mega", a)].append(sp)
        self.cov = collections.Counter()  # by (kind, id); "mega" counts toward the ability
        self.targets = sorted(self.learners)

    def least(self, keys):
        keys = list(keys)
        if not keys:
            return None
        low = min(self.cov[self.key(k)] for k in keys)
        return self.rng.choice([k for k in keys if self.cov[self.key(k)] == low])

    @staticmethod
    def key(k):
        return ("ability", k[1]) if k[0] == "mega" else k

    def attacks(self, sp, exclude):
        pool = [m for m in sp["moves"] if m not in exclude and self.moves[m]["category"] != "Status"
                and (self.moves[m]["basePower"] or 0) > 0]
        # spread attacks count toward coverage and get chosen more
        spread = [m for m in pool if m in self.rel_moves]
        out = []
        while len(out) < 2 and pool:
            if spread and self.rng.random() < 0.5:
                m = self.least([("move", x) for x in spread if x not in out])
                m = m[1] if m else None
            else:
                m = self.rng.choice(pool)
            if m and m not in out:
                out.append(m)
                pool = [x for x in pool if x != m]
                spread = [x for x in spread if x != m]
        return out

    def team(self):
        chosen, nums, items, sets = [], set(), set(), []
        while len(sets) < 6:
            free = [k for k in self.targets if any(sp["num"] not in nums for sp in self.learners[k])]
            k = self.least(free) if free and self.rng.random() < 0.9 else None
            if k:
                sp = self.rng.choice([s for s in self.learners[k] if s["num"] not in nums])
            else:
                sp = self.rng.choice([s for s in self.species if s["num"] not in nums])
            nums.add(sp["num"])
            moves, ability, item = [], None, ""
            if k and k[0] == "move":
                moves.append(k[1])
            elif k and k[0] == "ability":
                ability = k[1]
            elif k and k[0] == "mega":
                stones = [s for s in sp["stones"] if s not in items]
                if stones:
                    item = self.rng.choice(stones)
            if ability is None:
                rel = [("ability", a) for a in sp["abilities"] if a in self.rel_abilities]
                pick = self.least(rel) if rel and self.rng.random() < 0.7 else None
                ability = pick[1] if pick else self.rng.choice(sp["abilities"])
            # a second relevant move
            rel = [("move", m) for m in sp["moves"] if m in self.rel_moves and m not in moves]
            if rel and self.rng.random() < 0.8:
                moves.append(self.least(rel)[1])
            moves += self.attacks(sp, set(moves))
            rest = [m for m in sp["moves"] if m not in moves]
            self.rng.shuffle(rest)
            moves += rest[:4 - len(moves)]
            moves = moves[:4]
            if not item:
                stones = [s for s in sp["stones"] if s not in items]
                if stones and self.rng.random() < 0.3:
                    item = self.rng.choice(stones)
                else:
                    item = self.rng.choice([i for i in self.d["items"] if i not in items])
            items.add(item)
            donor = self.rng.choice(self.rng.choice(self.donors))
            gender = sp["gender"] if sp["gender"] in ("M", "F", "N") else self.rng.choice(["M", "F"])
            sets.append({"species": sp["species"], "item": item, "ability": self.d["abilities"].get(
                ability, {"name": ability})["name"], "moves": [self.moves[m]["name"] for m in moves],
                "nature": donor.get("nature") or self.rng.choice(self.d["natures"]), "evs": dict(donor["evs"]),
                "level": 50, "gender": gender})
            chosen.append((sp, moves, ability, item))
        return sets, chosen

    def count(self, chosen):
        for sp, moves, ability, item in chosen:
            for m in moves:
                if m in self.rel_moves:
                    self.cov[("move", m)] += 1
            if ability in self.rel_abilities:
                self.cov[("ability", ability)] += 1
            for st in [item] if item in sp["stones"] else []:
                for a in sp["megaAbilities"]:
                    if a in self.rel_abilities and ("mega", a) in self.learners:
                        self.cov[("ability", a)] += 1


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--teams", type=int, default=300)
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--out", default=os.path.join(driver.REPO, "tools", "rig", "data", "doubles", "teams.json"))
    args = ap.parse_args()
    data = node("data")
    with open(driver.TEAMS, encoding="utf-8") as f:
        donors = json.load(f)
    gen = Generator(data, donors, random.Random(f"doubles-teams:{args.seed}"))
    teams, rejected, reasons = [], 0, collections.Counter()
    while len(teams) < args.teams:
        batch = [gen.team() for _ in range(min(50, args.teams - len(teams)))]
        problems = node("validate", json.dumps([t for t, _ in batch]))
        for (t, chosen), prob in zip(batch, problems):
            if prob:
                rejected += 1
                for p in prob:
                    reasons[p.split(":")[0][:80]] += 1
                continue
            gen.count(chosen)
            teams.append(t)
    os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
    with open(args.out, "w", encoding="utf-8", newline="\n") as f:
        f.write("[\n" + ",\n".join(json.dumps(t, separators=(",", ":"), ensure_ascii=False) for t in teams) + "\n]\n")
    cm = {k[1]: v for k, v in gen.cov.items() if k[0] == "move"}
    ca = {k[1]: v for k, v in gen.cov.items() if k[0] == "ability"}
    reach_m = {k[1] for k in gen.learners if k[0] == "move"}
    reach_a = {k[1] for k in gen.learners if k[0] in ("ability", "mega")}
    stats = {
        "teams": len(teams), "rejected_by_validator": rejected, "reject_reasons": dict(reasons.most_common(8)),
        "relevant_moves": len(gen.rel_moves), "relevant_moves_reachable": len(reach_m),
        "relevant_moves_covered": sum(1 for m in reach_m if cm.get(m)),
        "move_copies_min_median_max": [min(cm.get(m, 0) for m in reach_m), sorted(cm.get(m, 0) for m in reach_m)[
            len(reach_m) // 2], max(cm.values())],
        "relevant_abilities": len(gen.rel_abilities), "relevant_abilities_reachable": len(reach_a),
        "relevant_abilities_covered": sum(1 for a in reach_a if ca.get(a)),
        "ability_copies_min_median_max": [min(ca.get(a, 0) for a in reach_a), sorted(ca.get(a, 0) for a in reach_a)[
            len(reach_a) // 2], max(ca.values())],
        "not_covered": sorted([m for m in reach_m if not cm.get(m)] + [a for a in reach_a if not ca.get(a)]),
        "unreachable_abilities": sorted(gen.rel_abilities - reach_a),
        "species_used": len({s["species"] for t in teams for s in t}),
    }
    print(json.dumps(stats, indent=1))


if __name__ == "__main__":
    main()
