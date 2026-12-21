"""Build predictors for the world-accuracy harness (env/tests/world_accuracy.rs): gradient-boosted
trees (LightGBM) that predict each opposing member's item and ability at every turn decision.

The battle's evidence enters as numeric features. A model is retrained for each battle day D on
the earlier days only, so every prediction is out of sample. The predictions are scored on their
own and written in the form the harness reads through CG_ACC_MODEL (its configuration tokens
`mitemE` and `mionlyE`).

Rows: one per (decision, opposing member seen by the battle's end) from export.tsv (the `dec` and
`ev` rows the harness writes with CG_ACC_EXPORT), plus the pool's teams first met (or dated) before
D and the undated plain teams as preview-only rows (feature `pool` = 1). A row counts for a head
(item or ability) only if the battle showed that field by its end and had not yet shown it at the
decision. The trees start from the species' prior (init_score: the log of the smoothed share of
each class for the species among the training rows' members, one count per member and battle) and
learn corrections from: the stage, the turn, the species of their lead and of our active member,
the revealed ability and item, the count of revealed moves, Mega, HP, entries, each fact bit, the
damage ratios and the speed bounds.

usage: python bench/python/world_accuracy_builds.py export.tsv out_prefix [--rounds N]
       [--threads N] [--noev]    (needs numpy and lightgbm)
writes out_prefix.jsonl (the CG_ACC_MODEL lines), out_prefix.std.tsv (per scored row: battle, day,
head, stage, and the probability of the truth under the model, the species' prior and the
harness's reference table) and out_prefix.imp.tsv (feature gains of the last day's models).
--noev drops the evidence features except our active member's species."""
import sys, json, math, time, collections, argparse
import numpy as np, lightgbm as lgb

ap = argparse.ArgumentParser()
ap.add_argument('export'); ap.add_argument('out'); ap.add_argument('--rounds', type=int, default=60)
ap.add_argument('--threads', type=int, default=3); ap.add_argument('--noev', action='store_true')
A = ap.parse_args()
L = [l.rstrip('\n').split('\t') for l in open(A.export, encoding='utf-8')]
teams = [r for r in L if r[0] == 'team']
battles = {int(r[1]): r for r in L if r[0] == 'battle'}
truth = {(int(r[1]), int(r[3])): r for r in L if r[0] == 'truth'}
ev = {(int(r[1]), int(r[2]), int(r[3])): r for r in L if r[0] == 'ev'}
decs = [r for r in L if r[0] == 'dec']
# Reference for the standalone comparison: the share of the truth in the time-split table built
# with the live weights (the fifth table of the export's `obs` rows).
ref = {}
for r in L:
    if r[0] == 'obs':
        hit, n = float(r[15]), float(r[16])
        ref[(int(r[1]), int(r[3]), r[4], int(r[6]))] = hit / n if n > 0 else 0.0
f = lambda x: float('nan') if x == 'nan' else float(x)
NBITS = 22
EVN = ['ours', 'mega', 'hp', 'entries', 'dmg_them', 'dmg_them_noitem', 'n_them', 'dmg_us', 'dmg_us_noitem', 'n_us', 'spd_lo', 'spd_hi', 'n_lo', 'n_hi', 'spd_rmax', 'spd_lo_over_max'] + [f'fact{k}' for k in range(NBITS)]
NAMES = ['species', 'lead', 'stage', 'turn', 'rev_item', 'rev_ab', 'n_rev_moves', 'pool'] + EVN
CAT = ['species', 'lead', 'ours', 'rev_item', 'rev_ab']
# Stage of the battle from the turn number: 0 for turns up to 3, 1 for turns 4 to 8, 2 after that.
def stage(t): return 0 if t <= 3 else 1 if t <= 8 else 2
# The evidence features of one `ev` row, in the order of EVN; None gives the "no evidence" values.
def evfeat(e):
    if e is None: return [0, 0, 100, 0] + [float('nan')] * 2 + [0] + [float('nan')] * 2 + [0, float('nan'), float('nan'), 0, 0, float('nan'), float('nan')] + [0] * NBITS
    bits = int(e[5]); lo, rmax = f(e[15]), float(e[19])
    return [int(e[4]), int(e[6]), float(e[7]), int(e[8]), f(e[9]), f(e[10]), int(e[11]), f(e[12]), f(e[13]), int(e[14]), lo, f(e[16]), int(e[17]), int(e[18]), rmax, lo - rmax] + [(bits >> k) & 1 for k in range(NBITS)]
# Each row: (day, battle, decision, slot, features, item, ability, revealed item, revealed ability,
# stage).
rows = []
for r in decs:
    bi, di, day, turn, slot, sp = map(int, r[1:7]); ri, ra = int(r[8]), int(r[9]); rm = [x for x in r[10].split(',') if x]
    tr = truth.get((bi, slot))
    if tr is None: continue
    b = battles[bi]; six = [int(x) for x in b[3].split(',')]; lead = int(b[4])
    x = [sp, six[lead] if lead >= 0 else 0, stage(turn), turn, ri, ra, len(rm), 0] + evfeat(ev.get((bi, di, slot)))
    if A.noev: x = x[:8] + [x[8]] + [float('nan')] * (len(EVN) - 1)
    rows.append((day, bi, di, slot, x, int(tr[5]), int(tr[6]), ri, ra, stage(turn)))
pool = []
for t in teams:
    first = int(t[2]) if t[3] != 'plain' else -10**9
    for m in t[4].split(' '):
        sp, it, ab = map(int, m.split(':')[:3])
        pool.append((first, [sp, 0, 3, 0, 0, 0, 0, 1] + evfeat(None), it, ab))
days = sorted({r[0] for r in rows})
out = open(A.out + '.jsonl', 'w', encoding='utf-8'); std = open(A.out + '.std.tsv', 'w', encoding='utf-8')
imp = collections.Counter(); t0 = time.time(); ttrain = tpred = 0.0
for D in days:
    test = [r for r in rows if r[0] == D]
    trd = [r for r in rows if r[0] < D]; trp = [p for p in pool if p[0] < D]
    if len(trd) < 500 or not test: continue
    pred = {}
    for head, li, rvi in (('item', 5, 7), ('ab', 6, 8)):
        # Training rows: the label was shown by the battle's end and not yet at the decision.
        X = [r[4] for r in trd if r[li] and not r[rvi]] + [p[1] for p in trp if p[li - 3]]
        Y = [r[li] for r in trd if r[li] and not r[rvi]] + [p[li - 3] for p in trp if p[li - 3]]
        # Prior counts per species: one per member and battle, and one per pool member.
        cnt = collections.defaultdict(collections.Counter); seenm = set()
        for r in trd:
            if r[li] and (r[1], r[3]) not in seenm: seenm.add((r[1], r[3])); cnt[r[4][0]][r[li]] += 1
        for p in trp:
            if p[li - 3]: cnt[p[1][0]][p[li - 3]] += 1
        glob = collections.Counter(); [glob.update(c) for c in cnt.values()]
        classes = sorted(k for k, v in glob.items() if v >= 3); ci = {c: i for i, c in enumerate(classes)}; K = len(classes)
        gv = np.array([glob[c] for c in classes], float); gv /= gv.sum()
        def prior(sp):
            c = cnt.get(sp, {}); n = sum(c.get(k, 0) for k in classes)
            v = np.array([c.get(k, 0) for k in classes], float) + 1.0 * gv
            return np.log(v / (n + 1.0))
        keep = [k for k, y in enumerate(Y) if y in ci]
        Xa = np.array([X[k] for k in keep], float); Ya = np.array([ci[Y[k]] for k in keep])
        init = np.stack([prior(int(x[0])) for x in Xa])
        t1 = time.time()
        ds = lgb.Dataset(Xa, Ya, init_score=init.ravel(order='F'), feature_name=NAMES, categorical_feature=CAT, free_raw_data=False)
        params = dict(objective='multiclass', num_class=K, learning_rate=0.05, num_leaves=15, min_data_in_leaf=40, feature_fraction=0.8,
                      bagging_fraction=0.8, bagging_freq=1, lambda_l2=5.0, cat_smooth=20, max_cat_to_onehot=8, num_threads=A.threads, verbose=-1, seed=1)
        m = lgb.train(params, ds, num_boost_round=A.rounds)
        ttrain += time.time() - t1
        if D == days[-1]:
            for n, g in zip(NAMES, m.feature_importance('gain')): imp[(head, n)] += g
        t1 = time.time()
        Xt = np.array([r[4] for r in test], float)
        z = m.predict(Xt, raw_score=True) + np.stack([prior(int(x[0])) for x in Xt])
        z -= z.max(1, keepdims=True); P = np.exp(z); P /= P.sum(1, keepdims=True)
        # The species' prior alone (the trees' starting point), for the standalone comparison.
        Z0 = np.stack([prior(int(x[0])) for x in Xt]); Z0 -= Z0.max(1, keepdims=True); P0 = np.exp(Z0); P0 /= P0.sum(1, keepdims=True)
        tpred += time.time() - t1
        for k, r in enumerate(test):
            d = pred.setdefault((r[1], r[2], r[3]), {})
            top = np.argsort(-P[k])[:40]
            d[head] = {str(classes[j]): round(float(P[k, j]), 5) for j in top if P[k, j] > 1e-4}
            y, shown = r[5 if head == 'item' else 6], r[7 if head == 'item' else 8]
            if y and not shown:
                pm = float(P[k, ci[y]]) if y in ci else 0.0; p0 = float(P0[k, ci[y]]) if y in ci else 0.0
                pt = ref.get((r[1], r[3], 'item' if head == 'item' else 'ability', y), 0.0)
                std.write(f"{r[1]}\t{D}\t{head}\t{r[9]}\t{pm:.6f}\t{p0:.6f}\t{pt:.6f}\n")
    for (bi, di, s), d in pred.items():
        out.write(json.dumps({"b": bi, "d": di, "s": s, "item": d.get('item', {}), "ab": d.get('ab', {}), "mv": {}}) + '\n')
    print(D, len(trd), len(trp), len(test), f"{time.time()-t0:.0f}s", flush=True)
print(f"train {ttrain:.1f}s predict {tpred:.2f}s", flush=True)
with open(A.out + '.imp.tsv', 'w', encoding='utf-8') as g:
    for (h, n), v in sorted(imp.items(), key=lambda x: -x[1]): g.write(f"{h}\t{n}\t{v:.1f}\n")
