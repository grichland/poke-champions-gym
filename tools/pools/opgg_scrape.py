"""Scrape op.gg Pokemon Champions replica teams (singles, newest first) back to a cutoff date."""
import json, re, sys, time, urllib.request
out_dir, cutoff = sys.argv[1], sys.argv[2]  # cutoff ISO date, e.g. 2026-12-02
URL = "https://op.gg/pokemon-champions/replica-teams?battleFormat=SINGLE&page={}"
dec = json.JSONDecoder()
teams, seen = [], set()
for page in range(1, 200):
    req = urllib.request.Request(URL.format(page), headers={"User-Agent": "Mozilla/5.0"})
    html = urllib.request.urlopen(req, timeout=60).read().decode("utf-8")
    chunks = re.findall(r'self\.__next_f\.push\(\[1,"(.*?)"\]\)', html, flags=re.S)
    s = "".join(chunks).encode().decode("unicode_escape", errors="ignore")
    i = s.find('"teamCodes":[')
    if i < 0:
        print("page", page, "no teamCodes; stop"); break
    arr, _ = dec.raw_decode(s[i + len('"teamCodes":'):])
    if not arr:
        print("page", page, "empty; stop"); break
    old = 0
    for t in arr:
        if t["id"] in seen: continue
        seen.add(t["id"])
        if t["createdAt"][:10] < cutoff: old += 1; continue
        teams.append({k: t.get(k) for k in ("id", "teamId", "battleFormat", "createdAt", "updatedAt", "favoriteCount", "slots")} | {"author": (t.get("author") or {}).get("nickname")})
    print("page", page, "teams", len(arr), "older", old, "kept", len(teams), "last", arr[-1]["createdAt"])
    if old == len(arr): break
    time.sleep(1.5)
json.dump(teams, open(out_dir + "/opgg_singles.json", "w", encoding="utf-8"), indent=1)
print("total", len(teams))
