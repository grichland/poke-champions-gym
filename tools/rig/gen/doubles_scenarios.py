#!/usr/bin/env python3
"""Short doubles tapes for effects random battles rarely reach (tools/rig/data/doubles/tapes-scenarios).

Each scenario has two fixed teams (checked by Showdown's validator for gen9championsvgc2026regmd), the first four
brought in order, scripted choices for its first steps (random legal choices after them, or when a scripted
choice is not legal at that point), and a check on the tape. Seeds 1, 2, ... are tried until the check holds; the
tape stops at the step that met it. Tapes have the format of tools/rig/data/doubles/README.md, with `scenario`
and `scenario_seed` in the `new` record.

    RIG_NODE=<node.exe> SHOWDOWN_DIR=<pokemon-showdown checkout> python tools/rig/gen/doubles_scenarios.py
"""
import argparse
import json
import os
import random
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.dirname(HERE))
import driver  # noqa: E402
import doubles_record as rec  # noqa: E402

OUT = os.path.join(driver.REPO, "tools", "rig", "data", "doubles", "tapes-scenarios")
FORMAT = rec.FORMAT
MAX_SEEDS = 80


def mk(species, ability, item, moves, nature="Hardy", evs=None, gender="M"):
    return {"species": species, "item": item, "ability": ability, "moves": moves, "nature": nature,
            "evs": evs or {"hp": 2, "atk": 32, "def": 0, "spa": 32, "spd": 0, "spe": 0}, "level": 50,
            "gender": gender}


# bench fillers, never brought
FILLERS = [mk("Snorlax", "Thick Fat", "", ["Body Slam", "Rest", "Protect", "Yawn"]),
           mk("Corviknight", "Pressure", "", ["Brave Bird", "Roost", "Protect", "Body Press"], gender="F"),
           mk("Toxapex", "Regenerator", "", ["Toxic", "Recover", "Protect", "Baneful Bunker"], gender="F"),
           mk("Hippowdon", "Sand Stream", "", ["Earthquake", "Slack Off", "Protect", "Yawn"], gender="F"),
           mk("Skarmory", "Sturdy", "", ["Brave Bird", "Roost", "Protect", "Spikes"], gender="F")]


# stand-ins for a repeated item (Item Clause): type boosters that change no scenario
SPARE_ITEMS = ["Charcoal", "Mystic Water", "Miracle Seed", "Magnet", "Never-Melt Ice", "Dragon Fang", "Hard Stone",
               "Soft Sand", "Spell Tag", "Twisted Spoon", "Poison Barb", "Sharp Beak", "Silk Scarf", "Metal Coat"]


def team(*sets):
    out = [dict(s) for s in sets]
    seen = set()
    for s in out:
        if s["item"] and s["item"] in seen:
            s["item"] = next(i for i in SPARE_ITEMS if i not in seen)
        seen.add(s["item"])
    names = {s["species"] for s in out}
    for f in FILLERS:
        if len(out) == 6:
            break
        if f["species"] not in names:
            out.append(dict(f))
    return out


def M(move, target=0):
    return ("move", move, target)


def SW(slot):
    return ("switch", slot)


def logs(recs):
    return [line for r in recs for line in r.get("log", [])]


def has(*patterns):
    return lambda recs: all(any(re.search(p, line) for line in logs(recs)) for p in patterns)


def shuffle_of(n, what):
    return lambda recs: any(e.get("key") == "shuffle" and e.get("what") == what and len(e["items"]) == n
                            for r in recs for e in r.get("events", []))


def count_of(pattern, n):
    return lambda recs: sum(1 for line in logs(recs) if re.search(pattern, line)) >= n


def both(*checks):
    return lambda recs: all(c(recs) for c in checks)


def steps_at_least(n):
    return lambda recs: sum(1 for r in recs if r.get("type") == "step") >= n


def alive(state, side):
    return sum(1 for m in state["sides"][side]["pokemon"] if not m["fainted"])


def faints_then_replace(n):
    # n or more Pokemon faint in one step, and a later step replaces on both sides
    def check(recs):
        steps = [r for r in recs if r.get("type") == "step"]
        for i, r in enumerate(steps):
            if sum(1 for line in r["log"] if line.startswith("|faint|")) >= n:
                return any(all(any(c.startswith("switch") for c in x["choices"].get(s, [])) for s in ("p1", "p2"))
                           for x in steps[i + 1:])
        return False
    return check


def one_left_acts(recs):
    # a side with one Pokemon left plays a turn (its empty position passes; foes' targets resolve around it)
    prev = recs[0]["state"]
    for r in recs[1:]:
        if r.get("type") != "step":
            continue
        if any(alive(prev, s) == 1 and "pass" in r["choices"].get(s, [])
               and not any(c.startswith("switch") for c in r["choices"].get(s, [])) for s in ("p1", "p2")) \
                and any(line.startswith("|move|") for line in r["log"]):
            return True
        prev = r["state"]
    return False


def guard_dog(recs):
    st = recs[0]["state"]["sides"]["p1"]
    return any(line.startswith("|-ability|p2") and "Intimidate" in line for line in recs[0]["log"]) and \
        st["pokemon"][st["active"][0]]["boosts"]["atk"] == 1


def spread_double_ko(recs):
    # one spread move knocks out both foes (both faint before the next move), and that side replaces both
    for r in recs:
        if r.get("type") != "step":
            continue
        log = r["log"]
        for i, line in enumerate(log):
            if not (line.startswith("|move|") and "[spread]" in line):
                continue
            foe = "p2" if line.split("|")[2].startswith("p1") else "p1"
            fainted = set()
            for nxt in log[i + 1:]:
                if nxt.startswith("|move|"):
                    break
                if nxt.startswith(f"|faint|{foe}"):
                    fainted.add(nxt.split("|")[2][:3])
            side = r["state"]["sides"][foe]
            if len(fainted) == 2 and all(side["pokemon"][a]["fainted"] for a in side["active"]):
                return True
    return False


T4 = {"hp": 32, "atk": 2, "def": 0, "spa": 32, "spd": 0, "spe": 0}  # equal Speed for equal base Speed
SCENARIOS = [
    {"name": "tie-of-four",
     "about": "four Pokemon of base Speed 60 with equal stats all attack: the turn order is one shuffle of four",
     "p1": team(mk("Primarina", "Torrent", "Leftovers", ["Moonblast", "Hyper Voice", "Protect", "Calm Mind"], evs=T4),
                mk("Sylveon", "Pixilate", "Sitrus Berry", ["Hyper Voice", "Moonblast", "Protect", "Calm Mind"], evs=T4)),
     "p2": team(mk("Clefable", "Magic Guard", "Life Orb", ["Moonblast", "Follow Me", "Protect", "Calm Mind"], evs=T4),
                mk("Incineroar", "Blaze", "Rocky Helmet", ["Flare Blitz", "Darkest Lariat", "Protect", "Fake Out"],
                   evs=T4)),
     "script": [{"p1": [M("moonblast", 1), M("moonblast", 2)], "p2": [M("moonblast", 1), M("darkestlariat", 2)]}],
     "check": shuffle_of(4, "action")},
    {"name": "follow-me-vs-rage-powder",
     "about": "both sides redirect in one turn; each side's attack aims at the foe that is not redirecting",
     "p1": team(mk("Clefable", "Magic Guard", "Leftovers", ["Follow Me", "Moonblast", "Protect", "Calm Mind"]),
                mk("Garchomp", "Rough Skin", "Life Orb", ["Dragon Claw", "Earthquake", "Protect", "Rock Slide"])),
     "p2": team(mk("Volcarona", "Flame Body", "Leftovers", ["Rage Powder", "Bug Buzz", "Protect", "Quiver Dance"]),
                mk("Salamence", "Intimidate", "Life Orb", ["Dragon Claw", "Fly", "Protect", "Rock Slide"])),
     "script": [{"p1": [M("followme"), M("dragonclaw", 2)], "p2": [M("ragepowder"), M("dragonclaw", 2)]}],
     "check": has(r"-singleturn\|p1a: Clefable\|move: Follow Me", r"-singleturn\|p2a: Volcarona\|move: Rage Powder")},
    {"name": "lightning-rod",
     "about": "an Electric move aimed at Gyarados is drawn to its Lightning Rod partner",
     "p1": team(mk("Raichu", "Lightning Rod", "Leftovers", ["Protect", "Nasty Plot", "Thunderbolt", "Fake Out"]),
                mk("Gyarados", "Intimidate", "Sitrus Berry", ["Waterfall", "Protect", "Dragon Dance", "Bounce"])),
     "p2": team(mk("Rotom-Wash", "Levitate", "Leftovers", ["Thunderbolt", "Hydro Pump", "Protect", "Will-O-Wisp"],
                   gender="N"),
                mk("Garchomp", "Rough Skin", "Life Orb", ["Dragon Claw", "Earthquake", "Protect", "Rock Slide"])),
     "script": [{"p1": [M("protect"), M("protect")], "p2": [M("thunderbolt", 2), M("dragonclaw", 2)]},
                {"p1": [M("nastyplot"), M("dragondance")], "p2": [M("thunderbolt", 2), M("protect")]}],
     "check": has(r"ability: Lightning Rod")},
    {"name": "ally-switch",
     "about": "Ally Switch moves the user into the slot a foe is targeting",
     "p1": team(mk("Reuniclus", "Magic Guard", "Leftovers", ["Ally Switch", "Psychic", "Protect", "Trick Room"]),
                mk("Garchomp", "Rough Skin", "Sitrus Berry", ["Dragon Claw", "Earthquake", "Protect", "Rock Slide"])),
     "p2": team(mk("Kingambit", "Defiant", "Black Glasses", ["Kowtow Cleave", "Iron Head", "Protect", "Sucker Punch"]),
                mk("Dragonite", "Inner Focus", "Life Orb", ["Dragon Claw", "Extreme Speed", "Protect", "Fire Punch"])),
     "script": [{"p1": [M("allyswitch"), M("dragonclaw", 1)], "p2": [M("kowtowcleave", 2), M("dragonclaw", 2)]}],
     "check": has(r"^\|swap\|")},
    {"name": "wide-guard",
     "about": "Wide Guard blocks a spread move for both Pokemon",
     "p1": team(mk("Pelipper", "Drizzle", "Damp Rock", ["Wide Guard", "Hurricane", "Protect", "Tailwind"]),
                mk("Metagross", "Clear Body", "Leftovers", ["Iron Head", "Zen Headbutt", "Protect", "Bullet Punch"],
                   gender="N")),
     "p2": team(mk("Garchomp", "Rough Skin", "Life Orb", ["Earthquake", "Rock Slide", "Protect", "Dragon Claw"]),
                mk("Salamence", "Intimidate", "Sitrus Berry", ["Rock Slide", "Dragon Claw", "Protect", "Fly"])),
     "script": [{"p1": [M("wideguard"), M("ironhead", 1)], "p2": [M("rockslide"), M("rockslide")]}],
     "check": has(r"-activate\|p1.: \w+\|move: Wide Guard")},
    {"name": "quick-guard",
     "about": "Quick Guard blocks Fake Out and Extreme Speed",
     "p1": team(mk("Lucario", "Inner Focus", "Leftovers", ["Quick Guard", "Close Combat", "Protect", "Swords Dance"]),
                mk("Garchomp", "Rough Skin", "Sitrus Berry", ["Dragon Claw", "Earthquake", "Protect", "Rock Slide"])),
     "p2": team(mk("Incineroar", "Intimidate", "Sitrus Berry", ["Fake Out", "Flare Blitz", "Protect", "Parting Shot"]),
                mk("Dragonite", "Inner Focus", "Life Orb", ["Extreme Speed", "Dragon Claw", "Protect", "Fire Punch"])),
     "script": [{"p1": [M("quickguard"), M("dragonclaw", 2)], "p2": [M("fakeout", 2), M("extremespeed", 1)]}],
     "check": has(r"-activate\|p1.: \w+\|move: Quick Guard")},
    {"name": "instruct",
     "about": "slow Oranguru makes its partner use its move again",
     "p1": team(mk("Oranguru", "Telepathy", "Leftovers", ["Instruct", "Psychic", "Protect", "Trick Room"]),
                mk("Garchomp", "Rough Skin", "Sitrus Berry", ["Dragon Claw", "Earthquake", "Protect", "Rock Slide"])),
     "p2": team(mk("Primarina", "Torrent", "Leftovers", ["Moonblast", "Hyper Voice", "Protect", "Calm Mind"],
                   gender="F"),
                mk("Kingambit", "Defiant", "Black Glasses", ["Kowtow Cleave", "Iron Head", "Protect", "Sucker Punch"])),
     "script": [{"p1": [M("instruct", -2), M("rockslide")], "p2": [M("calmmind"), M("ironhead", 2)]}],
     "check": has(r"-singleturn\|p1b: Garchomp\|move: Instruct")},
    {"name": "after-you",
     "about": "After You makes the slow partner move next",
     "p1": team(mk("Clefable", "Magic Guard", "Leftovers", ["After You", "Moonblast", "Protect", "Follow Me"]),
                mk("Snorlax", "Thick Fat", "Sitrus Berry", ["Body Slam", "Curse", "Protect", "High Horsepower"])),
     "p2": team(mk("Garchomp", "Rough Skin", "Life Orb", ["Dragon Claw", "Earthquake", "Protect", "Rock Slide"]),
                mk("Dragonite", "Inner Focus", "Leftovers", ["Dragon Claw", "Extreme Speed", "Protect", "Roost"])),
     "script": [{"p1": [M("afteryou", -2), M("bodyslam", 1)], "p2": [M("dragonclaw", 1), M("roost")]}],
     "check": has(r"-activate\|p1b: Snorlax\|move: After You")},
    {"name": "quash",
     "about": "Quash sends a fast foe to the end of the turn",
     "p1": team(mk("Sableye", "Prankster", "Leftovers", ["Quash", "Foul Play", "Protect", "Will-O-Wisp"]),
                mk("Snorlax", "Thick Fat", "Sitrus Berry", ["Body Slam", "Curse", "Protect", "High Horsepower"])),
     "p2": team(mk("Garchomp", "Rough Skin", "Life Orb", ["Dragon Claw", "Earthquake", "Protect", "Rock Slide"]),
                mk("Dragonite", "Inner Focus", "Leftovers", ["Dragon Claw", "Extreme Speed", "Protect", "Roost"])),
     "script": [{"p1": [M("quash", 1), M("bodyslam", 1)], "p2": [M("dragonclaw", 2), M("roost")]}],
     "check": has(r"-activate\|p2a: Garchomp\|move: Quash")},
    {"name": "spread-double-ko",
     "about": "one Earthquake knocks out both foes; that side replaces both positions",
     "p1": team(mk("Garchomp", "Rough Skin", "Life Orb", ["Earthquake", "Rock Slide", "Protect", "Dragon Claw"],
                   nature="Adamant"),
                mk("Salamence", "Intimidate", "Sitrus Berry", ["Protect", "Dragon Claw", "Fly", "Rock Slide"])),
     "p2": team(mk("Raichu", "Static", "Leftovers", ["Nasty Plot", "Thunderbolt", "Protect", "Fake Out"],
                   evs={"hp": 0, "atk": 0, "def": 0, "spa": 32, "spd": 32, "spe": 2}),
                mk("Pincurchin", "Electric Surge", "Light Clay", ["Thunderbolt", "Spikes", "Protect", "Recover"],
                   evs={"hp": 0, "atk": 0, "def": 0, "spa": 32, "spd": 32, "spe": 2})),
     "script": [{"p1": [M("earthquake"), M("protect")], "p2": [M("nastyplot"), M("spikes")]}] +
               [{"p1": [M("earthquake"), M("dragonclaw", 1)], "p2": [M("nastyplot"), M("recover")]}] * 3,
     "check": spread_double_ko},
    {"name": "symbiosis",
     "about": "Florges hands its item to the partner that just ate its Sitrus Berry",
     "p1": team(mk("Florges", "Symbiosis", "Leftovers", ["Moonblast", "Protect", "Calm Mind", "Wish"], gender="F"),
                mk("Garchomp", "Rough Skin", "Sitrus Berry", ["Dragon Claw", "Earthquake", "Protect", "Swords Dance"],
                   evs={"hp": 32, "atk": 2, "def": 32, "spa": 0, "spd": 0, "spe": 0})),
     "p2": team(mk("Baxcalibur", "Thermal Exchange", "Life Orb", ["Icicle Crash", "Ice Shard", "Protect", "Earthquake"]),
                mk("Dragonite", "Inner Focus", "Leftovers", ["Dragon Claw", "Extreme Speed", "Ice Spinner", "Fly"])),
     "script": [{"p1": [M("protect"), M("swordsdance")], "p2": [M("protect"), M("dragonclaw", 2)]}] * 3,
     "check": has(r"ability: Symbiosis")},
    {"name": "healer",
     "about": "Healer cures the partner's burn at the end of a turn (a 30% chance each turn)",
     "p1": team(mk("Audino", "Healer", "Leftovers", ["Protect", "Calm Mind", "Heal Pulse", "Dazzling Gleam"]),
                mk("Garchomp", "Rough Skin", "Sitrus Berry", ["Protect", "Swords Dance", "Dragon Claw", "Earthquake"],
                   evs={"hp": 32, "atk": 2, "def": 32, "spa": 0, "spd": 0, "spe": 0})),
     "p2": team(mk("Rotom-Wash", "Levitate", "Leftovers", ["Will-O-Wisp", "Hydro Pump", "Protect", "Thunderbolt"],
                   gender="N"),
                mk("Kingambit", "Defiant", "Black Glasses", ["Protect", "Swords Dance", "Iron Head", "Sucker Punch"])),
     "script": [{"p1": [M("calmmind"), M("swordsdance")], "p2": [M("willowisp", 2), M("swordsdance")]}] +
               [{"p1": [M("calmmind"), M("protect")], "p2": [M("protect"), M("protect")]},
                {"p1": [M("calmmind"), M("swordsdance")], "p2": [M("willowisp", 2), M("swordsdance")]}] * 3,
     "check": has(r"ability: Healer")},
    {"name": "intimidate-sub-clear-body",
     "about": "Intimidate enters against a Clear Body foe and a foe behind a Substitute",
     "p1": team(mk("Garchomp", "Rough Skin", "Life Orb", ["Protect", "Dragon Claw", "Earthquake", "Rock Slide"]),
                mk("Clefable", "Magic Guard", "Leftovers", ["Protect", "Moonblast", "Follow Me", "Calm Mind"]),
                mk("Incineroar", "Intimidate", "Sitrus Berry", ["Fake Out", "Flare Blitz", "Protect", "Parting Shot"])),
     "p2": team(mk("Metagross", "Clear Body", "Leftovers", ["Iron Head", "Protect", "Zen Headbutt", "Bullet Punch"],
                   gender="N"),
                mk("Gholdengo", "Good as Gold", "Sitrus Berry", ["Substitute", "Make It Rain", "Protect", "Nasty Plot"],
                   gender="N")),
     "script": [{"p1": [M("protect"), M("protect")], "p2": [M("protect"), M("substitute")]},
                {"p1": [SW(2), M("calmmind")], "p2": [M("protect"), M("nastyplot")]}],
     "check": has(r"\|-ability\|p1a: Incineroar\|Intimidate\|boost", r"Clear Body", r"\|-immune\|p2b: Gholdengo")},
    # effects built for doubles that the random tapes did not reach
    {"name": "stalwart-recharge",
     "about": "Stalwart Archaludon's recharge turn while its Hyper Beam target is still in: no random target",
     "p1": team(mk("Archaludon", "Stalwart", "Leftovers", ["Hyper Beam", "Protect", "Dragon Claw", "Snarl"]),
                mk("Garchomp", "Rough Skin", "Sitrus Berry", ["Dragon Claw", "Earthquake", "Protect", "Rock Slide"])),
     "p2": team(mk("Clefable", "Magic Guard", "Leftovers", ["Moonblast", "Follow Me", "Protect", "Helping Hand"]),
                mk("Tyranitar", "Unnerve", "Sitrus Berry", ["Rock Slide", "Protect", "Taunt", "Helping Hand"])),
     "script": [{"p1": [M("hyperbeam", 2), M("dragonclaw", 2)], "p2": [M("helpinghand", -2), M("taunt", 1)]},
                {"p1": [M("hyperbeam", 2), M("protect")], "p2": [M("helpinghand", -2), M("taunt", 1)]}],
     "check": has(r"\|cant\|p1a: Archaludon\|recharge")},
    {"name": "stalwart-recharge-target-gone",
     "about": "Stalwart Archaludon's recharge turn after its Hyper Beam target switched out: a random foe",
     "p1": team(mk("Archaludon", "Stalwart", "Leftovers", ["Hyper Beam", "Protect", "Dragon Claw", "Snarl"]),
                mk("Garchomp", "Rough Skin", "Sitrus Berry", ["Dragon Claw", "Earthquake", "Protect", "Rock Slide"])),
     "p2": team(mk("Clefable", "Magic Guard", "Leftovers", ["Moonblast", "Follow Me", "Protect", "Helping Hand"]),
                mk("Tyranitar", "Unnerve", "Sitrus Berry", ["Rock Slide", "Protect", "Taunt", "Helping Hand"])),
     "script": [{"p1": [M("hyperbeam", 2), M("dragonclaw", 2)], "p2": [M("helpinghand", -2), M("taunt", 1)]},
                {"p1": [M("hyperbeam", 2), M("protect")], "p2": [M("helpinghand", -2), SW(2)]}],
     "check": both(has(r"\|cant\|p1a: Archaludon\|recharge"), has(r"\|switch\|p2b"))},
    {"name": "helping-hand-twice",
     "about": "a foe Instructs the Helping Hand user, so the partner is helped twice (the multiplier restarts)",
     "p1": team(mk("Garchomp", "Rough Skin", "Sitrus Berry", ["Helping Hand", "Protect", "Dragon Claw", "Earthquake"]),
                mk("Snorlax", "Thick Fat", "Leftovers", ["Body Slam", "Protect", "Helping Hand", "Yawn"])),
     "p2": team(mk("Oranguru", "Inner Focus", "Leftovers", ["Instruct", "Protect", "Trick Room", "Hyper Voice"]),
                mk("Clefable", "Magic Guard", "Leftovers", ["Moonblast", "Follow Me", "Protect", "Helping Hand"])),
     "script": [{"p1": [M("helpinghand", -2), M("bodyslam", 1)], "p2": [M("instruct", 1), M("moonblast", 2)]}],
     "check": count_of(r"-singleturn\|p1b: Snorlax\|Helping Hand", 2)},
    {"name": "healing-wish-ally-switch",
     "about": "Healing Wish waits in its position; the hurt partner Ally Switches into it and is healed",
     "p1": team(mk("Gardevoir", "Telepathy", "Leftovers", ["Healing Wish", "Protect", "Moonblast", "Trick Room"]),
                mk("Reuniclus", "Magic Guard", "Sitrus Berry", ["Ally Switch", "Protect", "Body Slam", "Trick Room"])),
     "p2": team(mk("Garchomp", "Rough Skin", "Life Orb", ["Dragon Claw", "Earthquake", "Protect", "Rock Slide"]),
                mk("Tyranitar", "Unnerve", "Leftovers", ["Rock Slide", "Protect", "Taunt", "Helping Hand"])),
     "script": [{"p1": [M("healingwish"), M("bodyslam", 1)], "p2": [M("dragonclaw", 2), M("rockslide")]}, {},
                {"p1": [M("protect"), M("allyswitch")], "p2": [M("protect"), M("protect")]}],
     "check": has(r"\[from\] move: Healing Wish")},
    {"name": "aroma-veil-ally",
     "about": "Aroma Veil keeps Taunt off the holder's partner",
     "p1": team(mk("Aromatisse", "Aroma Veil", "Leftovers", ["Moonblast", "Protect", "Helping Hand", "Trick Room"]),
                mk("Garchomp", "Rough Skin", "Sitrus Berry", ["Dragon Claw", "Earthquake", "Protect", "Rock Slide"])),
     "p2": team(mk("Gardevoir", "Telepathy", "Leftovers", ["Taunt", "Protect", "Moonblast", "Encore"]),
                mk("Tyranitar", "Unnerve", "Leftovers", ["Rock Slide", "Protect", "Taunt", "Helping Hand"])),
     "script": [{"p1": [M("protect"), M("protect")], "p2": [M("taunt", 2), M("taunt", 2)]},
                {"p1": [M("helpinghand", -2), M("dragonclaw", 2)], "p2": [M("taunt", 2), M("taunt", 2)]}],
     "check": has(r"-block\|p1b: Garchomp\|ability: Aroma Veil")},
    {"name": "sweet-veil-ally",
     "about": "Sweet Veil keeps sleep off the holder's partner",
     "p1": team(mk("Slurpuff", "Sweet Veil", "Leftovers", ["Dazzling Gleam", "Protect", "Helping Hand", "Yawn"]),
                mk("Garchomp", "Rough Skin", "Sitrus Berry", ["Dragon Claw", "Earthquake", "Protect", "Rock Slide"])),
     "p2": team(mk("Gardevoir", "Telepathy", "Leftovers", ["Hypnosis", "Protect", "Moonblast", "Encore"]),
                mk("Venusaur", "Overgrow", "Leftovers", ["Sleep Powder", "Protect", "Earthquake", "Helping Hand"])),
     "script": [{"p1": [M("helpinghand", -2), M("dragonclaw", 1)], "p2": [M("hypnosis", 2), M("sleeppowder", 2)]}],
     "check": has(r"\|p1b: Garchomp\|ability: Sweet Veil")},
    {"name": "flower-veil-ally",
     "about": "Flower Veil keeps a foe's stat drop off the holder's Grass partner",
     "p1": team(mk("Florges", "Flower Veil", "Leftovers", ["Moonblast", "Protect", "Helping Hand", "Dazzling Gleam"],
                   gender="F"),
                mk("Venusaur", "Overgrow", "Sitrus Berry", ["Sleep Powder", "Protect", "Earthquake", "Helping Hand"])),
     "p2": team(mk("Incineroar", "Intimidate", "Sitrus Berry", ["Fake Out", "Flare Blitz", "Protect", "Snarl"]),
                mk("Tyranitar", "Unnerve", "Leftovers", ["Rock Slide", "Protect", "Snarl", "Helping Hand"])),
     "script": [{"p1": [M("helpinghand", -2), M("helpinghand", -1)], "p2": [M("snarl"), M("snarl")]}],
     "check": has(r"-block\|p1b: Venusaur\|ability: Flower Veil")},
    {"name": "queenly-majesty-ally",
     "about": "Queenly Majesty stops a foe's priority move aimed at the holder's partner",
     "p1": team(mk("Tsareena", "Queenly Majesty", "Leftovers", ["Taunt", "Protect", "Helping Hand", "Round"], gender="F"),
                mk("Garchomp", "Rough Skin", "Sitrus Berry", ["Dragon Claw", "Earthquake", "Protect", "Rock Slide"])),
     "p2": team(mk("Incineroar", "Blaze", "Sitrus Berry", ["Fake Out", "Flare Blitz", "Protect", "Snarl"]),
                mk("Dragonite", "Inner Focus", "Leftovers", ["Extreme Speed", "Dragon Claw", "Protect", "Rock Slide"])),
     "script": [{"p1": [M("helpinghand", -2), M("dragonclaw", 2)], "p2": [M("fakeout", 2), M("extremespeed", 2)]}],
     "check": has(r"ability: Queenly Majesty")},
    {"name": "armor-tail-ally",
     "about": "Armor Tail stops a foe's priority move aimed at the holder's partner",
     "p1": team(mk("Farigiraf", "Armor Tail", "Leftovers", ["Hyper Voice", "Protect", "Helping Hand", "Trick Room"]),
                mk("Garchomp", "Rough Skin", "Sitrus Berry", ["Dragon Claw", "Earthquake", "Protect", "Rock Slide"])),
     "p2": team(mk("Incineroar", "Blaze", "Sitrus Berry", ["Fake Out", "Flare Blitz", "Protect", "Snarl"]),
                mk("Kingambit", "Defiant", "Black Glasses", ["Sucker Punch", "Iron Head", "Protect", "Kowtow Cleave"])),
     "script": [{"p1": [M("helpinghand", -2), M("dragonclaw", 2)], "p2": [M("fakeout", 2), M("suckerpunch", 2)]}],
     "check": has(r"ability: Armor Tail")},
    {"name": "guard-dog",
     "about": "Guard Dog turns a foe's Intimidate into an Attack boost",
     "p1": team(mk("Mabosstiff", "Guard Dog", "Leftovers", ["Body Slam", "Protect", "Helping Hand", "Taunt"]),
                mk("Garchomp", "Rough Skin", "Sitrus Berry", ["Dragon Claw", "Earthquake", "Protect", "Rock Slide"])),
     "p2": team(mk("Incineroar", "Intimidate", "Sitrus Berry", ["Fake Out", "Flare Blitz", "Protect", "Snarl"]),
                mk("Kingambit", "Defiant", "Black Glasses", ["Sucker Punch", "Iron Head", "Protect", "Kowtow Cleave"])),
     "script": [{"p1": [M("protect"), M("protect")], "p2": [M("protect"), M("protect")]}],
     "check": guard_dog},
    {"name": "red-card-spread",
     "about": "a spread move hits a Red Card holder: the attacker is dragged out",
     "p1": team(mk("Garchomp", "Rough Skin", "Life Orb", ["Rock Slide", "Earthquake", "Protect", "Dragon Claw"]),
                mk("Dragonite", "Inner Focus", "Leftovers", ["Extreme Speed", "Dragon Claw", "Protect", "Rock Slide"])),
     "p2": team(mk("Metagross", "Clear Body", "Red Card", ["Iron Head", "Protect", "Zen Headbutt", "Bullet Punch"],
                   gender="N"),
                mk("Tyranitar", "Unnerve", "Leftovers", ["Rock Slide", "Protect", "Taunt", "Helping Hand"])),
     "script": [{"p1": [M("rockslide"), M("protect")], "p2": [M("helpinghand", -2), M("helpinghand", -1)]}] * 3,
     "check": has(r"\|-enditem\|p2.: Metagross\|Red Card")},
    {"name": "eject-button-spread",
     "about": "a spread move hits an Eject Button holder: it switches out mid-turn",
     "p1": team(mk("Garchomp", "Rough Skin", "Life Orb", ["Rock Slide", "Earthquake", "Protect", "Dragon Claw"]),
                mk("Dragonite", "Inner Focus", "Leftovers", ["Extreme Speed", "Dragon Claw", "Protect", "Rock Slide"])),
     "p2": team(mk("Metagross", "Clear Body", "Eject Button", ["Iron Head", "Protect", "Zen Headbutt", "Bullet Punch"],
                   gender="N"),
                mk("Tyranitar", "Unnerve", "Leftovers", ["Rock Slide", "Protect", "Taunt", "Helping Hand"])),
     "script": [{"p1": [M("rockslide"), M("protect")], "p2": [M("helpinghand", -2), M("helpinghand", -1)]}] * 3,
     "check": both(has(r"\|-enditem\|p2.: Metagross\|Eject Button"), steps_at_least(2))},
    {"name": "follow-me-stalwart-snipe-shot",
     "about": "Follow Me does not pull a Stalwart user's move or Snipe Shot",
     "p1": team(mk("Archaludon", "Stalwart", "Leftovers", ["Dragon Claw", "Protect", "Snarl", "Hyper Beam"]),
                mk("Inteleon", "Torrent", "Life Orb", ["Snipe Shot", "Protect", "Icy Wind", "Sucker Punch"])),
     "p2": team(mk("Clefable", "Magic Guard", "Leftovers", ["Follow Me", "Moonblast", "Protect", "Helping Hand"]),
                mk("Tyranitar", "Unnerve", "Leftovers", ["Rock Slide", "Protect", "Taunt", "Helping Hand"])),
     "script": [{"p1": [M("dragonclaw", 2), M("snipeshot", 2)], "p2": [M("followme"), M("rockslide")]}],
     "check": has(r"-singleturn\|p2a: Clefable\|move: Follow Me", r"\|move\|p1a: Archaludon\|Dragon Claw\|p2b",
                  r"\|move\|p1b: Inteleon\|Snipe Shot\|p2b")},
    {"name": "lightning-rod-ally",
     "about": "Lightning Rod pulls the partner's own Electric move aimed at a foe",
     "p1": team(mk("Rhyperior", "Lightning Rod", "Leftovers", ["Rock Slide", "Protect", "Helping Hand", "Earthquake"]),
                mk("Rotom-Wash", "Levitate", "Leftovers", ["Thunderbolt", "Protect", "Discharge", "Helping Hand"],
                   gender="N")),
     "p2": team(mk("Kingambit", "Defiant", "Black Glasses", ["Sucker Punch", "Iron Head", "Protect", "Kowtow Cleave"]),
                mk("Dragonite", "Inner Focus", "Leftovers", ["Extreme Speed", "Dragon Claw", "Protect", "Rock Slide"])),
     "script": [{"p1": [M("helpinghand", -2), M("thunderbolt", 2)], "p2": [M("ironhead", 1), M("dragonclaw", 1)]}] * 2,
     "check": has(r"ability: Lightning Rod")},
    {"name": "perish-song-four",
     "about": "Perish Song with four Pokemon in: all four faint at once and both sides replace both positions",
     "p1": team(mk("Primarina", "Torrent", "Leftovers", ["Perish Song", "Protect", "Helping Hand", "Moonblast"],
                   gender="F"),
                mk("Snorlax", "Thick Fat", "Leftovers", ["Helping Hand", "Protect", "Body Slam", "Yawn"])),
     "p2": team(mk("Clefable", "Magic Guard", "Leftovers", ["Helping Hand", "Moonblast", "Protect", "Follow Me"]),
                mk("Tyranitar", "Unnerve", "Leftovers", ["Helping Hand", "Protect", "Taunt", "Rock Slide"])),
     "script": [{"p1": [M("perishsong"), M("helpinghand", -1)], "p2": [M("helpinghand", -2), M("helpinghand", -1)]}] +
               [{"p1": [M("helpinghand", -2), M("helpinghand", -1)],
                 "p2": [M("helpinghand", -2), M("helpinghand", -1)]}] * 3,
     "check": faints_then_replace(4)},
    {"name": "intimidate-two-foes",
     "about": "Intimidate on entry lowers both foes; Defiant answers",
     "p1": team(mk("Incineroar", "Intimidate", "Sitrus Berry", ["Fake Out", "Flare Blitz", "Protect", "Snarl"]),
                mk("Garchomp", "Rough Skin", "Sitrus Berry", ["Dragon Claw", "Earthquake", "Protect", "Rock Slide"])),
     "p2": team(mk("Kingambit", "Defiant", "Black Glasses", ["Sucker Punch", "Iron Head", "Protect", "Kowtow Cleave"]),
                mk("Dragonite", "Multiscale", "Leftovers", ["Extreme Speed", "Dragon Claw", "Protect", "Rock Slide"])),
     "script": [{"p1": [M("protect"), M("protect")], "p2": [M("protect"), M("protect")]}],
     "check": has(r"-unboost\|p2a: Kingambit\|atk", r"-unboost\|p2b: Dragonite\|atk", r"\|Defiant\|boost")},
    {"name": "setters-tie",
     "about": "two terrain setters and two weather setters of equal Speed enter together",
     "p1": team(mk("Indeedee", "Psychic Surge", "Leftovers", ["Helping Hand", "Protect", "Hyper Voice", "Trick Room"],
                   evs=T4),
                mk("Abomasnow", "Snow Warning", "Leftovers", ["Helping Hand", "Protect", "Rock Slide", "Icy Wind"],
                   evs={"hp": 32, "atk": 2, "def": 0, "spa": 31, "spd": 0, "spe": 1})),
     "p2": team(mk("Rillaboom", "Grassy Surge", "Leftovers", ["Fake Out", "Protect", "Hyper Voice", "Taunt"],
                   evs={"hp": 22, "atk": 2, "def": 0, "spa": 32, "spd": 0, "spe": 10}),
                mk("Tyranitar", "Sand Stream", "Leftovers", ["Helping Hand", "Protect", "Rock Slide", "Taunt"],
                   evs={"hp": 32, "atk": 2, "def": 0, "spa": 32, "spd": 0, "spe": 0})),
     "script": [{"p1": [M("protect"), M("protect")], "p2": [M("protect"), M("protect")]}],
     "check": has(r"Psychic Terrain", r"Grassy Terrain", r"-weather\|Snow", r"-weather\|Sandstorm")},
    {"name": "trick-room-four",
     "about": "Trick Room with four Pokemon in, then a turn under it",
     "p1": team(mk("Reuniclus", "Magic Guard", "Leftovers", ["Trick Room", "Protect", "Body Slam", "Helping Hand"]),
                mk("Snorlax", "Thick Fat", "Leftovers", ["Body Slam", "Protect", "Helping Hand", "Yawn"])),
     "p2": team(mk("Garchomp", "Rough Skin", "Sitrus Berry", ["Dragon Claw", "Earthquake", "Protect", "Rock Slide"]),
                mk("Dragonite", "Inner Focus", "Leftovers", ["Extreme Speed", "Dragon Claw", "Protect", "Rock Slide"])),
     "script": [{"p1": [M("trickroom"), M("bodyslam", 1)], "p2": [M("dragonclaw", 1), M("dragonclaw", 2)]},
                {"p1": [M("bodyslam", 1), M("bodyslam", 2)], "p2": [M("dragonclaw", 1), M("rockslide")]}],
     "check": both(has(r"-fieldstart\|move: Trick Room"), steps_at_least(2))},
    {"name": "explosion-multi-faint",
     "about": "Explosion knocks out several Pokemon at once; both sides replace",
     "p1": team(mk("Metagross", "Clear Body", "Life Orb", ["Explosion", "Protect", "Iron Head", "Rock Slide"],
                   gender="N", nature="Adamant"),
                mk("Dragonite", "Inner Focus", "Leftovers", ["Extreme Speed", "Dragon Claw", "Protect", "Rock Slide"])),
     "p2": team(mk("Inteleon", "Torrent", "Leftovers", ["Snipe Shot", "Protect", "Icy Wind", "Sucker Punch"],
                   evs={"hp": 0, "atk": 0, "def": 0, "spa": 32, "spd": 32, "spe": 2}),
                mk("Gardevoir", "Telepathy", "Leftovers", ["Moonblast", "Protect", "Taunt", "Helping Hand"],
                   evs={"hp": 0, "atk": 0, "def": 0, "spa": 32, "spd": 32, "spe": 2})),
     "script": [{"p1": [M("explosion"), M("protect")], "p2": [M("icywind"), M("helpinghand", -1)]}] * 3,
     "check": faints_then_replace(3)},
    {"name": "one-left-empty-position",
     "about": "a side with one Pokemon left plays on; its empty position passes",
     "p1": team(mk("Garchomp", "Rough Skin", "Life Orb", ["Rock Slide", "Earthquake", "Protect", "Dragon Claw"],
                   nature="Adamant"),
                mk("Dragonite", "Inner Focus", "Life Orb", ["Extreme Speed", "Dragon Claw", "Protect", "Rock Slide"],
                   nature="Adamant")),
     "p2": team(mk("Inteleon", "Torrent", "Leftovers", ["Snipe Shot", "Protect", "Icy Wind", "Sucker Punch"],
                   evs={"hp": 0, "atk": 0, "def": 0, "spa": 32, "spd": 32, "spe": 2}),
                mk("Gardevoir", "Telepathy", "Leftovers", ["Moonblast", "Protect", "Taunt", "Helping Hand"],
                   evs={"hp": 0, "atk": 0, "def": 0, "spa": 32, "spd": 32, "spe": 2}),
                mk("Glimmora", "Toxic Debris", "Leftovers", ["Dazzling Gleam", "Protect", "Rock Slide", "Explosion"],
                   evs={"hp": 0, "atk": 0, "def": 0, "spa": 32, "spd": 32, "spe": 2}),
                mk("Kingambit", "Defiant", "Black Glasses", ["Sucker Punch", "Iron Head", "Protect", "Kowtow Cleave"],
                   evs={"hp": 0, "atk": 32, "def": 0, "spa": 0, "spd": 32, "spe": 2})),
     "script": [{"p1": [M("rockslide"), M("extremespeed", 1)]}] * 10,
     "check": one_left_acts},
    {"name": "round-pair",
     "about": "two Rounds in one turn: the second user moves right after the first",
     "p1": team(mk("Primarina", "Torrent", "Leftovers", ["Round", "Protect", "Helping Hand", "Moonblast"], gender="F"),
                mk("Snorlax", "Thick Fat", "Leftovers", ["Round", "Protect", "Body Slam", "Yawn"])),
     "p2": team(mk("Garchomp", "Rough Skin", "Sitrus Berry", ["Dragon Claw", "Earthquake", "Protect", "Rock Slide"]),
                mk("Dragonite", "Inner Focus", "Leftovers", ["Extreme Speed", "Dragon Claw", "Protect", "Rock Slide"])),
     "script": [{"p1": [M("round", 1), M("round", 1)], "p2": [M("protect"), M("dragonclaw", 2)]}],
     "check": has(r"\[from\] move: Round")},
    {"name": "magnetic-flux",
     "about": "Magnetic Flux raises both Plus Pokemon of the side",
     "p1": team(mk("Ampharos", "Plus", "Leftovers", ["Magnetic Flux", "Protect", "Dazzling Gleam", "Thunderbolt"]),
                mk("Dedenne", "Plus", "Sitrus Berry", ["Protect", "Dazzling Gleam", "Helping Hand", "Thunderbolt"])),
     "p2": team(mk("Garchomp", "Rough Skin", "Life Orb", ["Dragon Claw", "Earthquake", "Protect", "Rock Slide"]),
                mk("Dragonite", "Inner Focus", "Leftovers", ["Extreme Speed", "Dragon Claw", "Protect", "Rock Slide"])),
     "script": [{"p1": [M("magneticflux"), M("helpinghand", -1)], "p2": [M("protect"), M("protect")]}],
     "check": count_of(r"-boost\|p1.: \w+\|def\|1", 2)},
    {"name": "mean-look-two-foes",
     "about": "one Mean Look user traps both foes, then faints: both are free again",
     "p1": team(mk("Gengar", "Cursed Body", "Leftovers", ["Mean Look", "Protect", "Sludge Bomb", "Shadow Ball"],
                   evs={"hp": 0, "atk": 0, "def": 0, "spa": 32, "spd": 0, "spe": 32}),
                mk("Snorlax", "Thick Fat", "Sitrus Berry", ["Curse", "Protect", "Body Slam", "Helping Hand"])),
     "p2": team(mk("Tyranitar", "Unnerve", "Leftovers", ["Crunch", "Rock Slide", "Protect", "Helping Hand"]),
                mk("Kingambit", "Defiant", "Black Glasses", ["Kowtow Cleave", "Iron Head", "Protect", "Sucker Punch"])),
     "script": [{"p1": [M("meanlook", 1), M("protect")], "p2": [M("protect"), M("protect")]},
                {"p1": [M("meanlook", 2), M("protect")], "p2": [M("protect"), M("protect")]},
                {"p1": [M("shadowball", 1), M("bodyslam", 1)], "p2": [M("crunch", 1), M("kowtowcleave", 1)]}],
     "check": both(count_of(r"-activate\|p2.: \w+\|trapped", 2), has(r"\|faint\|p1a: Gengar"))},
    {"name": "curse-no-guard-tie",
     "about": "a non-Ghost's Curse runs no Accuracy event (two No Guard foes of equal Speed would draw its order)",
     "p1": team(mk("Snorlax", "Thick Fat", "Leftovers", ["Curse", "Protect", "Body Slam", "Helping Hand"]),
                mk("Garchomp", "Rough Skin", "Sitrus Berry", ["Dragon Claw", "Earthquake", "Protect", "Rock Slide"])),
     "p2": team(mk("Machamp", "No Guard", "Leftovers", ["Protect", "Close Combat", "Bulldoze", "Rock Slide"], evs=T4),
                mk("Golurk", "No Guard", "Sitrus Berry", ["Protect", "Bulldoze", "Rock Slide", "Shadow Punch"],
                   evs=T4)),
     "script": [{"p1": [M("curse"), M("protect")], "p2": [M("protect"), M("protect")]}],
     "check": has(r"\|move\|p1a: Snorlax\|Curse")},
]


def resolve(state, opts, side, spec):
    """One side's scripted choice in contract form, or None when it is not legal now."""
    o = opts.get(side, {})
    if o.get("kind") != "turn" or not spec or len(spec) != len(o["active"]):
        return None
    out = []
    for pos, (po, c) in enumerate(zip(o["active"], spec)):
        if c == "pass" or po["kind"] == "pass":
            if po["kind"] != "pass":
                return None
            out.append("pass")
        elif c[0] == "switch":
            if c[1] not in po.get("switches", []):
                return None
            out.append(f"switch {c[1]}")
        else:
            slot = state["sides"][side]["active"][pos]
            ids = [m["id"] for m in state["sides"][side]["pokemon"][slot]["moves"]]
            if c[1] not in ids or ids.index(c[1]) not in po.get("moves", []):
                return None
            j = po["moves"].index(ids.index(c[1]))
            if c[2] not in po["targets"][j]:
                return None
            out.append(f"move {ids.index(c[1])} {rec.fmt_target(c[2])}")
    return out


def play(oracle, sc, seed, tape_path):
    rng = random.Random(f"scenario:{sc['name']}:{seed}")
    bid = "scn"
    picks = {"p1": [0, 1, 2, 3], "p2": [0, 1, 2, 3]}
    req = {"op": "new", "id": bid, "format": FORMAT, "seed": [seed, 2, 3, 4],
           "teams": {"p1": sc["p1"], "p2": sc["p2"]}, "picks": picks}
    oracle.ask({"op": "release", "id": bid})
    r = oracle.ask(req)
    if not r.get("ok"):
        raise RuntimeError(f"{sc['name']}: {r}")
    recs = [{"type": "new", "battle": 0, "scenario": sc["name"], "scenario_seed": seed, "about": sc["about"],
             "request": req, "events": r["events"], "log": r["log"], "state": r["state"]}]
    state, opts = r["state"], r["options"]
    limit = len(sc["script"]) + 6
    met = False
    for step in range(limit):
        if state.get("ended"):
            break
        sd_req = oracle.ask({"op": "requests", "id": bid}).get("requests")
        spec = sc["script"][step] if step < len(sc["script"]) else {}
        choices = rec.choose(rng, opts)
        for s in driver.SIDES:
            c = resolve(state, opts, s, spec.get(s))
            if c is not None:
                choices[s] = c
        sreq = {"op": "step", "id": bid, "choices": choices}
        r = oracle.ask(sreq)
        if not r.get("ok"):
            raise RuntimeError(f"{sc['name']} step {step}: {r}")
        recs.append({"type": "step", "step": step, "options": opts, "showdown": sd_req, "request": sreq,
                     "choices": choices, "events": r["events"], "log": r["log"], "state": r["state"]})
        state, opts = r["state"], r["options"]
        if sc["check"](recs):
            met = True
            break
    oracle.ask({"op": "release", "id": bid})
    if not met:
        return False
    recs.append({"type": "end", "battle": 0, "steps": len(recs) - 1, "turn": state.get("turn"),
                 "winner": state.get("winner"), "capped": not state.get("ended"), "options": opts})
    tape = rec.Tape(tape_path)
    for x in recs:
        tape.write(x)
    tape.close()
    return True


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--out-dir", default=OUT)
    ap.add_argument("--only", default="", help="comma-separated scenario names")
    args = ap.parse_args()
    os.makedirs(args.out_dir, exist_ok=True)
    scs = [s for s in SCENARIOS if not args.only or s["name"] in args.only.split(",")]
    pool = os.path.join(HERE, "doubles_pool.js")
    teams = [t for s in scs for t in (s["p1"], s["p2"])]
    r = subprocess.run([driver.NODE, pool, "validate"], input=json.dumps(teams), capture_output=True, text=True,
                       encoding="utf-8", check=True)
    problems = json.loads(r.stdout)
    bad = {scs[i // 2]["name"]: p for i, p in enumerate(problems) if p}
    if bad:
        print(json.dumps({"invalid_teams": bad}, indent=1))
        sys.exit(1)
    oracle = driver.Proc("oracle", [driver.NODE, driver.ORACLE])
    out = {}
    for sc in scs:
        path = os.path.join(args.out_dir, f"{sc['name']}.jsonl.gz")
        for seed in range(1, MAX_SEEDS + 1):
            if play(oracle, sc, seed, path):
                out[sc["name"]] = seed
                break
        else:
            out[sc["name"]] = None
    oracle.close()
    print(json.dumps({"scenarios": out}, indent=1))
    sys.exit(0 if all(out.values()) else 1)


if __name__ == "__main__":
    main()
