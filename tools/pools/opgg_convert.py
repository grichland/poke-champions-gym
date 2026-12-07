"""op.gg replica teams (scrape.py output) -> CG dated teams {date, source, id, weight, team}."""
import json, re, sys
src, gen, out = sys.argv[1], sys.argv[2], sys.argv[3]
g = open(gen, encoding="utf-8").read()
sp = re.findall(r'SpeciesData \{ id: "([^"]*)", name: "([^"]*)".*?abilities: \[([^\]]*)\].*?is_mega: (true|false), mega_from: (None|Some\(SpeciesId\((\d+)\)\)), mega_stone: (None|Some\(ItemId\((\d+)\)\))', g)
ab = re.findall(r'AbilityData \{ id: "([^"]*)", name: "([^"]*)"', g)
it = re.findall(r'ItemData \{ id: "([^"]*)", name: "([^"]*)"', g)
mv = re.findall(r'MoveData \{ id: "([^"]*)", name: "([^"]*)"', g)
nat = re.findall(r'NatureData \{ id: "([^"]*)", name: "([^"]*)"', g) or re.findall(r'NatureData \{ name: "([^"]*)"', g)
S = {s[0]: i for i, s in enumerate(sp)}
NAME = {s[0]: s[1] for s in sp}
GENDER = dict(re.findall(r'SpeciesData \{ id: "([^"]*)".*?gender: "([^"]*)"', g))
ABN = {a[0]: a[1] for a in ab}; ABL = [a[0] for a in ab]
ITN = {a[0]: a[1] for a in it}; ITL = [a[0] for a in it]
MVN = {a[0]: a[1] for a in mv}
tid = lambda x: re.sub(r"[^a-z0-9]", "", (x or "").lower())
# op.gg names some stones after the species ("scolipedite"): map <base species>ite to the engine's stone
ALIAS = {}
for k, i in S.items():
    if sp[i][3] == "true" and sp[i][7]:
        b = sp[int(sp[i][5])][0]
        ALIAS.setdefault(b + "ite", ITL[int(sp[i][7])])
        ALIAS.setdefault(b.rstrip("e") + "ite", ITL[int(sp[i][7])])
FORM = {"basculegionmale": "basculegion", "greninjabattlebond": "greninjabond", "ninetalesalolan": "ninetalesalola"}
def base_abilities(sid):
    return [ABL[int(n)] for n in re.findall(r"AbilityId\((\d+)\)", sp[S[sid]][2]) if int(n) != 0]
import collections
POOLAB = {}
_c = collections.defaultdict(collections.Counter)
for e in json.load(open(sys.argv[4], encoding="utf-8")):
    for m in (e["team"] if isinstance(e, dict) else e):
        if "species" in m and m.get("ability"):
            _c[tid(m["species"])][tid(m["ability"])] += 1
for k, c in _c.items():
    POOLAB[k] = c.most_common(1)[0][0]
teams, skipped, notes = [], [], []
for t in json.load(open(src, encoding="utf-8")):
    mons, bad = [], None
    for s in t["slots"]:
        p = tid(s["pokemon"]); item = tid(s["item"]); abil = tid(s["ability"])
        moves = [tid(m) for m in s["moves"] if m]
        if (len(moves) < 4 and p != "ditto") or not moves or sum(s["customStats"].values()) == 0:
            bad = f"{s['pokemon']}: {len(moves)} moves, {sum(s['customStats'].values())} stat points"; break
        if item and item not in ITN and item in ALIAS:
            notes.append(f"{t['id']} {s['pokemon']}: item {item} -> {ALIAS[item]}")
            item = ALIAS[item]
        p = FORM.get(p, p)
        if s["pokemon"].startswith("mega-"):  # a Mega form: the base species holding its stone, a base ability
            mid = p[4:]
            cand = [k for k in S if sp[S[k]][3] == "true" and (k == mid.replace("y", "megay") if False else False)]
            mega = None
            for k in S:
                if sp[S[k]][3] != "true": continue
                b = sp[int(sp[S[k]][5])][0]
                suf = k[len(b):]  # mega, megax, megay, megaz, curlymega...
                if tid(b + suf.replace("mega", "")) == mid or tid(b) + suf.replace("mega", "") == mid or tid(b) == mid and suf == "mega":
                    mega = k; break
            if mega is None:
                bad = f"no Mega form for {s['pokemon']}"; break
            b = sp[int(sp[S[mega]][5])][0]
            stone = ITL[int(sp[S[mega]][7])] if sp[S[mega]][7] else None
            if not item: item = stone
            if abil not in base_abilities(b):
                notes.append(f"{t['id']} {s['pokemon']}: ability {abil} is the Mega's; base gets {POOLAB.get(b) or base_abilities(b)[0]}")
                abil = POOLAB.get(b) or base_abilities(b)[0]
            p = b
        if p not in S:
            bad = f"unknown species {s['pokemon']}"; break
        c = s["customStats"]
        mons.append({"species": NAME[p], "item": ITN.get(item, item) if item else "", "ability": ABN.get(abil, abil),
                     "nature": s["nature"].capitalize(), "evs": {"hp": c["hp"], "atk": c["attack"], "def": c["defense"], "spa": c["spAtk"], "spd": c["spDef"], "spe": c["speed"]},
                     "moves": [MVN.get(m, m) for m in moves], "level": 50} | ({"gender": "M"} if GENDER.get(p, "") == "" else {"gender": GENDER[p]} if GENDER[p] in ("M", "F") else {}))
    if bad:
        skipped.append((t["id"], bad)); continue
    teams.append({"date": t["createdAt"][:10], "source": "opgg", "id": "opgg-" + (t.get("teamId") or t["id"]), "weight": 3, "team": mons})
json.dump(teams, open(out, "w", encoding="utf-8"), indent=1, ensure_ascii=False)
print("teams", len(teams), "skipped", skipped)
print("\n".join(notes))
