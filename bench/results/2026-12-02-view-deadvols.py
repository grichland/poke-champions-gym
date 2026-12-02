"""Dead volatile bits under a ruleset (method of docs/investigation/findings/obs07-dead-volatiles.md).
Usage: python dead_vols.py <repo> <ruleset json>"""
import json
import sys
from pathlib import Path

repo = Path(sys.argv[1])
rs = json.load(open(sys.argv[2], encoding="utf-8"))
ids = json.load(open(repo / "data" / "ids.json", encoding="utf-8"))
species = json.load(open(repo / "data" / "species.json", encoding="utf-8"))
inv = {k: {v: n for n, v in ids[k].items()} for k in ("species", "moves", "items", "abilities")}
legal = rs["legal"]
leg_species = {inv["species"][i] for i in legal["species"]}
team_species = {str(i) for i in legal["team_species"]}
leg_moves = {inv["moves"][i] for i in legal["moves"]}
leg_items = {inv["items"][i] for i in legal["items"]}
learnable = set()
for s, ms in rs["learnsets"]["by_species"].items():
    if s in team_species:
        learnable |= {inv["moves"][m] for m in ms}
holders = {}
for s in leg_species:
    for a in species[s]["abilities"].values():
        holders.setdefault(a, []).append(s)

# bit -> setters: ("move", id) | ("ability", id) | ("form", species id)
BITS = {
    "nightmare": [("move", "nightmare")], "laserfocus": [("move", "laserfocus")],
    "telekinesis": [("move", "telekinesis")], "embargo": [("move", "embargo")], "tarshot": [("move", "tarshot")],
    "magmastorm": [("move", "magmastorm")], "clamp": [("move", "clamp")], "thundercage": [("move", "thundercage")],
    "defensecurl": [("move", "defensecurl")], "silktrap": [("move", "silktrap")],
    "burningbulwark": [("move", "burningbulwark")], "obstruct": [("move", "obstruct")],
    "magiccoat": [("move", "magiccoat")],
    **{f"protosynthesis{x}": [("ability", "protosynthesis")] for x in ("", "atk", "def", "spa", "spd", "spe")},
    **{f"quarkdrive{x}": [("ability", "quarkdrive")] for x in ("", "atk", "def", "spa", "spd", "spe")},
    "slowstart": [("ability", "slowstart")],
    "iceface": [("ability", "iceface"), ("form", "eiscuenoice")],
}


def live(kind, x):
    if kind == "move":
        return x in leg_moves and x in learnable, f"legal {x in leg_moves}, learnable {x in learnable}"
    if kind == "ability":
        h = sorted(holders.get(x, []))
        return bool(h), f"holders {h}"
    return x in leg_species, f"form legal {x in leg_species}"


dead, alive = [], []
for bit, setters in BITS.items():
    res = [(k, x) + live(k, x) for k, x in setters]
    ok = any(r[2] for r in res)
    (alive if ok else dead).append(bit)
    print(f"{bit:22s} {'LIVE' if ok else 'dead'}  " + "; ".join(f"{k} {x}: {why}" for k, x, _, why in res))
print(f"\n{rs['name']}: {len(alive)} revived {alive}; {len(dead)} dead")
print("Booster Energy legal:", "boosterenergy" in leg_items)
