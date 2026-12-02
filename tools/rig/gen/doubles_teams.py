#!/usr/bin/env python3
"""Generates legal Reg M-D teams biased to cover the moves and abilities that matter in doubles (and, with --focus md,
the Pokémon, items, Mega stones and moves Reg M-D added).

What matters comes from Showdown's data (tools/rig/gen/doubles_pool.js): moves whose target type only means something
with two a side (spread, ally, ally side, random target), moves and abilities whose handlers read allies, several
foes, redirection, the turn order or spread hits, plus a short named list; all kept only when a legal species can
have them. Each team: six species (Species Clause), each built around the least covered relevant move or ability
it can have, a second relevant move when it has one, two attacking moves, a legal item (no item twice, Mega stones
only on their species), stat points and nature from a validated ladder set (tools/rig/data/teams.json). Every team
is checked by Showdown's own validator for the format (default gen9championsvgc2026regmd); a rejected team is drawn
again. The legal species, items and moves come from the format's CG ruleset file (doubles_pool.js).

--focus md: each team gets --focus-per-team Pokémon Reg M-D added (MD_SPECIES, the least used first), each of them
one of its new moves when it learns one (80%), its new Mega stone when it has one (half the time), and any set an
M-D item (MD_ITEMS, the least used first) with chance --item-rate. --commander N: N teams hold Dondozo and a
Tatsugiri with Commander (the three forms in turn). --relevance none drops the doubles bias (for a singles pool,
with --format gen9championsbssregmd).

The 300-team pool tools/rig/data/doubles/teams.json (= python/champions_gym/data/teams_doubles.json) was made under
Reg M-C, before --format, --focus and the ruleset source existed:
    python tools/rig/gen/doubles_teams.py --teams 300 --seed 1 --out tools/rig/data/doubles/teams.json
The Reg M-D pools (data/rulesets/README.md, "Team pools under Reg M-D"):
    RIG_NODE=<node.exe> SHOWDOWN_DIR=<pokemon-showdown checkout> \\
        python tools/rig/gen/doubles_teams.py --teams 300 --seed 1 --focus md --commander 45 \\
        --out python/champions_gym/data/teams_doubles_regmd.json
    RIG_NODE=<node.exe> SHOWDOWN_DIR=<pokemon-showdown checkout> \\
        python tools/rig/gen/doubles_teams.py --format gen9championsbssregmd --relevance none --teams 430 \\
        --seed 1 --focus md --out python/champions_gym/data/teams_regmd.json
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

# What Reg M-D added (the rows appended to data/ids.json for it): Showdown ids of the team species, item names
# (stones apart), move ids.
MD_SPECIES = ["cobalion", "cryogonal", "dondozo", "flamigo", "flygon", "grafaiai", "greninjabond", "grumpig", "heatran",
              "kecleon", "latias", "latios", "porygonz", "regice", "regidrago", "regieleki", "regigigas", "regirock",
              "registeel", "seviper", "tatsugiri", "tatsugiridroopy", "tatsugiristretchy", "terrakion", "virizion",
              "zangoose"]
MD_ITEMS = ["Adrenaline Orb", "Assault Vest", "Choice Band", "Choice Specs", "Flame Orb", "Mirror Herb", "Toxic Orb",
            "Weakness Policy"]
MD_STONES = ["Heatranite", "Latiasite", "Latiosite", "Tatsugirinite"]
MD_MOVES = ["conversion", "conversion2", "crushgrip", "doodle", "dragonenergy", "lusterpurge", "magmastorm",
            "mistball", "orderup", "thundercage"]
TATSUGIRI = ["tatsugiri", "tatsugiridroopy", "tatsugiristretchy"]
# Abilities Showdown allows that --focus md leaves out: base Greninja's Battle Bond (its "S" slot). In Champions
# Battle Bond comes with the Greninja-Bond form (MD_SPECIES), which the M-D pools use instead.
SKIP_ABILITIES = {("greninja", "battlebond")}


def node(mode, stdin=None, fmt=None):
    cmd = [driver.NODE, POOL_JS, mode] + (["--format", fmt] if fmt else [])
    r = subprocess.run(cmd, input=stdin, capture_output=True, text=True, encoding="utf-8", cwd=driver.REPO)
    if r.returncode:
        raise RuntimeError(r.stderr[-2000:])
    return json.loads(r.stdout)


class Generator:
    def __init__(self, data, donors, rng, relevance=True, focus=False, focus_per_team=2.0, item_rate=0.12):
        self.d, self.rng = data, rng
        self.donors = donors
        self.moves = data["moves"]
        self.rel_moves = {m for m, v in self.moves.items() if v["why"]} if relevance else set()
        self.rel_abilities = {a for a, v in data["abilities"].items() if v["why"]} if relevance else set()
        for sp in data["species"] if focus else []:
            sp["abilities"] = [a for a in sp["abilities"] if (sp["id"], a) not in SKIP_ABILITIES]
        self.species = data["species"]
        self.by_id = {sp["id"]: sp for sp in self.species}
        self.focus, self.focus_per_team, self.item_rate = focus, focus_per_team, item_rate
        if focus:
            missing = [x for x in MD_SPECIES if x not in self.by_id] + [
                x for x in MD_ITEMS if x not in data["items"]] + [x for x in MD_MOVES if x not in self.moves]
            if missing:
                raise SystemExit("--focus md: not legal in %s: %s" % (data["format"], missing))
        self.fcov = collections.Counter()  # M-D content by (kind, id) in the teams drawn and not rejected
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

    def fleast(self, kind, keys):
        """The least used M-D content of a kind among keys (ties at random)."""
        keys = list(keys)
        if not keys:
            return None
        low = min(self.fcov[(kind, x)] for x in keys)
        return self.rng.choice([x for x in keys if self.fcov[(kind, x)] == low])

    def team(self, commander=False):
        chosen, nums, items, sets = [], set(), set(), []
        forced = []  # (species, ability or None): the M-D Pokémon of this team, built first
        if commander:
            forced += [(self.by_id["dondozo"], None), (self.by_id[self.fleast("commander", TATSUGIRI)], "commander")]
        if self.focus:
            n = int(self.focus_per_team) + (self.rng.random() < self.focus_per_team % 1)
            while len(forced) < n:
                taken = {sp["num"] for sp, _ in forced}
                free = [x for x in MD_SPECIES if self.by_id[x]["num"] not in taken]
                forced.append((self.by_id[self.fleast("species", free)], None))
        while len(sets) < 6:
            k = None
            if forced:
                sp, ability = forced.pop(0)
            else:
                ability = None
                free = [k for k in self.targets if any(sp["num"] not in nums for sp in self.learners[k])]
                k = self.least(free) if free and self.rng.random() < 0.9 else None
                if k:
                    sp = self.rng.choice([s for s in self.learners[k] if s["num"] not in nums])
                else:
                    sp = self.rng.choice([s for s in self.species if s["num"] not in nums])
            nums.add(sp["num"])
            moves, item = [], ""
            if self.focus and sp["id"] in MD_SPECIES:
                new = [m for m in sp["moves"] if m in MD_MOVES]
                if new and self.rng.random() < 0.8:
                    moves.append(self.fleast("move", new))
                stones = [s for s in sp["stones"] if s in MD_STONES and s not in items]
                if stones and self.rng.random() < 0.5:
                    item = self.rng.choice(stones)
            if k and k[0] == "move":
                if k[1] not in moves:
                    moves.append(k[1])
            elif k and k[0] == "ability":
                ability = k[1]
            elif k and k[0] == "mega" and not item:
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
                new = [i for i in MD_ITEMS if i not in items] if self.focus else []
                if new and self.rng.random() < self.item_rate:
                    item = self.fleast("item", new)
                elif stones and self.rng.random() < 0.3:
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
        if self.focus or commander:  # the M-D Pokémon were built first: mix the order
            order = list(range(6))
            self.rng.shuffle(order)
            sets, chosen = [sets[i] for i in order], [chosen[i] for i in order]
        self.fcount(chosen, 1)  # counted when drawn, so the next team of the batch sees it; undone if rejected
        return sets, chosen

    def fcount(self, chosen, sign):
        if any(sp["id"] == "dondozo" for sp, _, _, _ in chosen):
            for sp, _, ability, _ in chosen:
                if sp["id"] in TATSUGIRI and ability == "commander":
                    self.fcov[("commander", sp["id"])] += sign
                    self.fcov[("commander", "teams")] += sign
        for sp, moves, ability, item in chosen:
            if sp["id"] in MD_SPECIES:
                self.fcov[("species", sp["id"])] += sign
            if item in MD_ITEMS or item in MD_STONES:
                self.fcov[("item", item)] += sign
            for m in moves:
                if m in MD_MOVES:
                    self.fcov[("move", m)] += sign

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


def to_id(name):
    return "".join(c for c in name.lower() if c.isalnum())


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--teams", type=int, default=300)
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--out", default=os.path.join(driver.REPO, "tools", "rig", "data", "doubles", "teams.json"))
    ap.add_argument("--format", default="gen9championsvgc2026regmd", help="Showdown format (validator, legal sets)")
    ap.add_argument("--relevance", choices=["doubles", "none"], default="doubles",
                    help="bias toward doubles-relevant moves and abilities (none: no bias, for singles)")
    ap.add_argument("--focus", choices=["none", "md"], default="none", help="md: cover what Reg M-D added")
    ap.add_argument("--focus-per-team", type=float, default=2.0, help="M-D Pokémon per team (mean)")
    ap.add_argument("--item-rate", type=float, default=0.12, help="chance a set gets an M-D item")
    ap.add_argument("--commander", type=int, default=0, help="teams with Dondozo and a Commander Tatsugiri")
    args = ap.parse_args()
    data = node("data", fmt=args.format)
    with open(driver.TEAMS, encoding="utf-8") as f:
        donors = json.load(f)
    plain = args.focus == "none" and args.relevance == "doubles" and args.commander == 0
    seed = f"doubles-teams:{args.seed}" if plain else f"teams:{args.format}:{args.relevance}:{args.focus}:{args.seed}"
    gen = Generator(data, donors, random.Random(seed), relevance=args.relevance == "doubles",
                    focus=args.focus == "md", focus_per_team=args.focus_per_team, item_rate=args.item_rate)
    teams, rejected, reasons = [], 0, collections.Counter()
    while len(teams) < args.teams:
        size = min(50, args.teams - len(teams))
        # Commander teams spread evenly: once n teams are accepted, about n * commander / teams of them
        want = -(-(len(teams) + size) * args.commander // args.teams)
        need = max(0, min(size, want - gen.fcov[("commander", "teams")]))
        batch = [gen.team(commander=i < need) for i in range(size)]
        problems = node("validate", json.dumps([t for t, _ in batch]), fmt=args.format)
        for (t, chosen), prob in zip(batch, problems):
            if prob:
                rejected += 1
                gen.fcount(chosen, -1)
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
    } if gen.rel_moves else {"teams": len(teams), "rejected_by_validator": rejected,
                             "reject_reasons": dict(reasons.most_common(8)),
                             "species_used": len({s["species"] for t in teams for s in t})}
    if args.focus == "md" or args.commander:
        sp_ids = [{to_id(s["species"]) for s in t} for t in teams]
        stats.update({
            "format": data["format"], "legal_from": data["legal_from"], "rng_seed": seed,
            "md_species_teams": {x: sum(x in ids for ids in sp_ids) for x in MD_SPECIES},
            "md_item_teams": {x: sum(any(s["item"] == x for s in t) for t in teams) for x in MD_ITEMS + MD_STONES},
            "md_move_sets": {m: gen.fcov[("move", m)] for m in MD_MOVES},
            "teams_with_md_content": sum(1 for t, ids in zip(teams, sp_ids) if ids & set(MD_SPECIES) or any(
                s["item"] in MD_ITEMS + MD_STONES for s in t)),
            "commander_teams": sum(1 for t, ids in zip(teams, sp_ids) if "dondozo" in ids and any(
                to_id(s["species"]) in TATSUGIRI and s["ability"] == "Commander" for s in t)),
            "commander_by_form": {f: gen.fcov[("commander", f)] for f in TATSUGIRI},
        })
    print(json.dumps(stats, indent=1))


if __name__ == "__main__":
    main()
