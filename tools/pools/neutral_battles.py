"""Puts neutral battle tags back into the pool after ingest_ladder.py (skill pool-ingest, step 4).

usage: python tools/pools/neutral_battles.py <pool before, e.g. git show HEAD:...teams.json> python/champions_gym/data/teams.json <map out> [<map in>]

pcsa's export has real battle ids, outcomes, our team name and rating; CG's pool keeps tags b0001... and nulls
(0.9.0.dev19 privacy pass). The map (real id -> tag) holds real ids: keep it OUTSIDE every git work tree
(C:/Users/grich/Data/cg-private/battle-map.json on the desktop). Old battles keep their tag (from the map in, else
matched by team); new battles get the next tags in id (time) order. The same map replaces ids in the .md copies.
"""
import json, sys
before_p, pool_p, map_out = sys.argv[1:4]
seed_p = sys.argv[4] if len(sys.argv) > 4 else None
old = {t['id']: t for t in json.load(open(before_p, encoding='utf-8')) if isinstance(t, dict) and t.get('source') == 'pcsa-ladder'}
raw = open(pool_p, 'rb').read(); crlf = b'\r\n' in raw
pool = json.loads(raw.decode('utf-8'))
m = json.load(open(seed_p)) if seed_p else {}
for t in pool:
    if isinstance(t, dict) and t.get('id') in old and t.get('source') == 'pcsa-ladder':
        ob = old[t['id']]['battles']
        nb = t['battles']
        ob_by_date = {}
        if len(ob) == len(nb):
            for x, y in zip(ob, nb):
                if y['battle'] in m and m[y['battle']] != x['battle']: sys.exit('conflict %s' % y['battle'])
                m[y['battle']] = x['battle']
unmapped_old = 0
nxt = max(int(v[1:]) for v in m.values()) + 1 if m else 1
real = sorted({b['battle'] for t in pool if isinstance(t, dict) for b in t.get('battles', [])} - set(m))
# any unmatched battle of an old team (team's battle list grew) also gets a new tag, in id (time) order
for r in real:
    m[r] = 'b%04d' % nxt; nxt += 1
for t in pool:
    if not isinstance(t, dict) or t.get('source') != 'pcsa-ladder': continue
    for b in t['battles']:
        b['battle'] = m[b['battle']]; b['outcome'] = None; b['our_team'] = None; b['rating'] = None
    for b in t.get('brings', []):
        b['battle'] = m[b['battle']]
nl = '\r\n' if crlf else '\n'
txt = '[' + nl + (',' + nl).join(json.dumps(t, ensure_ascii=False, separators=(',', ':')) for t in pool) + nl + ']' + nl
open(pool_p, 'wb').write(txt.encode('utf-8'))
json.dump(m, open(map_out, 'w'), indent=0)
print('mapped', len(m), 'new tags', len(real), 'last', 'b%04d' % (nxt - 1))
