"""Team pools for the style pilots, picked from the default real-team pool (tools/rig/data/teams.json) by a
role rule per style, written as bench/data/pools/pilot_<style>.json in the same format.

- stall: 3+ members with a recovery move or Regenerator
- pivot: 2+ members with a pivot move
- sweeper: 2+ members with a setup move
- substitute: 1+ member with Substitute
- status: 2+ members with Will-O-Wisp, Thunder Wave, Toxic, Glare, Nuzzle, Yawn or Spore
- screens: 1+ member with Reflect, Light Screen or Aurora Veil, and 1+ with a setup move
- trickroom: 1+ member with Trick Room

Usage: python tools/pools/style_pools.py
"""

import json
import os

ROOT = os.path.join(os.path.dirname(__file__), "..", "..")
RECOVERY = {"recover", "roost", "slackoff", "softboiled", "milkdrink", "synthesis", "moonlight", "morningsun", "rest", "wish", "strengthsap"}
PIVOT = {"uturn", "voltswitch", "flipturn", "partingshot", "chillyreception", "shedtail"}
SETUP = {"dragondance", "swordsdance", "quiverdance", "nastyplot", "calmmind", "shellsmash", "bulkup", "coil", "shiftgear", "bellydrum", "noretreat"}
STATUS = {"willowisp", "thunderwave", "toxic", "glare", "nuzzle", "yawn", "spore"}
SCREENS = {"reflect", "lightscreen", "auroraveil"}


def ident(s):
    return "".join(c for c in s.lower() if c.isalnum())


def count(team, pred):
    return sum(1 for m in team if pred({ident(x) for x in m["moves"]}, ident(m.get("ability") or "")))


RULES = {
    "stall": lambda t: count(t, lambda mv, ab: bool(mv & RECOVERY) or ab == "regenerator") >= 3,
    "pivot": lambda t: count(t, lambda mv, ab: bool(mv & PIVOT)) >= 2,
    "sweeper": lambda t: count(t, lambda mv, ab: bool(mv & SETUP)) >= 2,
    "substitute": lambda t: count(t, lambda mv, ab: "substitute" in mv) >= 1,
    "status": lambda t: count(t, lambda mv, ab: bool(mv & STATUS)) >= 2,
    "trickroom": lambda t: count(t, lambda mv, ab: "trickroom" in mv) >= 1,
    "screens": lambda t: count(t, lambda mv, ab: bool(mv & SCREENS)) >= 1 and count(t, lambda mv, ab: bool(mv & SETUP)) >= 1,
}


def main():
    with open(os.path.join(ROOT, "tools", "rig", "data", "teams.json")) as f:
        teams = json.load(f)
    for style, rule in RULES.items():
        # a team is a list of sets or a dated object holding them under "team" (kept as written)
        picked = [t for t in teams if rule(t["team"] if isinstance(t, dict) else t)]
        out = os.path.join(ROOT, "bench", "data", "pools", "pilot_%s.json" % style)
        with open(out, "w", newline="\n") as f:
            json.dump(picked, f, indent=1)
            f.write("\n")
        print(style, len(picked), "of", len(teams))


if __name__ == "__main__":
    main()
