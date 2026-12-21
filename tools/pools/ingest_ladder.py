"""Replaces the pool's `pcsa-ladder` teams with the live-play client's export in the weighted team format
(skill pool-ingest, step 4).

usage: python tools/pools/ingest_ladder.py python/champions_gym/data/teams.json <client>/network/trainer/data/seen_teams_o.json YYYY-MM-DD

Keeps the plain and opgg teams and the ladder block's place; copies the export's teams unchanged in its order;
`added` is the old value for a known id, else the date given. Keeps the file's line endings. Run
neutral_battles.py next.
"""
import json, sys
pool_p, o_p, today = sys.argv[1], sys.argv[2], sys.argv[3]
raw = open(pool_p, 'rb').read()
crlf = b'\r\n' in raw
pool = json.loads(raw.decode('utf-8'))
o = json.load(open(o_p, encoding='utf-8'))
old = {t['id']: t for t in pool if isinstance(t, dict) and t.get('source') == 'pcsa-ladder'}
keep = [t for t in pool if not (isinstance(t, dict) and t.get('source') == 'pcsa-ladder')]
new_ids = {t['id'] for t in o}
added = updated = same = 0
out_l = []
for t in o:
    t = dict(t)
    if t['id'] in old:
        prev = old[t['id']]
        t['added'] = prev.get('added', today)
        p2 = {k: v for k, v in prev.items() if k != 'added'}
        if p2 == {k: v for k, v in t.items() if k != 'added'}: same += 1
        else: updated += 1
    else:
        t['added'] = today; added += 1
    # key order as in the pool: added after id
    out_l.append({k: t[k] for k in ['date', 'source', 'id', 'added', 'battles', 'brings', 'team'] if k in t} | {k: v for k, v in t.items() if k not in ('date','source','id','added','battles','brings','team')})
dropped = [i for i in old if i not in new_ids]
first = next(n for n,t in enumerate(pool) if isinstance(t, dict) and t.get('source') == 'pcsa-ladder')
res = keep[:first] + out_l + keep[first:]
nl = '\r\n' if crlf else '\n'
txt = '[' + nl + (',' + nl).join(json.dumps(t, ensure_ascii=False, separators=(',', ':')) for t in res) + nl + ']' + nl
open(pool_p, 'wb').write(txt.encode('utf-8'))
src = {}
for t in res:
    s = t.get('source', 'plain') if isinstance(t, dict) else 'plain'; src[s] = src.get(s, 0) + 1
print(json.dumps({'total': len(res), 'by_source': src, 'ladder_new': added, 'ladder_updated': updated, 'ladder_same': same, 'ladder_dropped': len(dropped), 'crlf': crlf}))
