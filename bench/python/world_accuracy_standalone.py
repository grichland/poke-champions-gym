"""Scores opponent-set predictors on their own, without running a search.

Inputs are the tab-separated export of the world-accuracy test (`env/tests/world_accuracy.rs` run with
`CG_ACC_EXPORT`) and one or more model files in the `CG_ACC_MODEL` format: one JSON object per line with the
battle `b`, the decision `d`, the opposing member `s`, and the predictions `item`, `ab` and `mv`, each a map
from an id to a probability.

A sample is one field of one opposing member at one decision that is hidden at that decision and revealed
by the end of the battle: its item, its ability, or one of its moves. The score of a sample is the
probability the model gives to the true value. For the item and the ability this is the value's share of
the model's distribution; for a move it is the model's probability that the member holds the move. The
reference is the share of the true value for the species in the time-split table of live sightings (the
`obs` rows of the export), which is not conditioned on what the decision has already revealed.

Output is one tab-separated row per field (item, ability, move) and stage (turns 1-3, 4-8, 9+, and all).
It gives the sample count n, then for the reference the mean probability, the mean log score
(-ln max(p, 0.001), lower is better) and the share of samples with p = 0, then for each model its
difference from the reference in the same three figures, each with +-2 standard errors clustered by
battle. Only decisions that every model covers are scored, and a sample is skipped when a model has no
prediction for its field.

usage: python bench/python/world_accuracy_standalone.py export.tsv name=model.jsonl [name=model.jsonl ...]"""
import sys, json, math, collections
L = [l.rstrip('\n').split('\t') for l in open(sys.argv[1], encoding='utf-8')]
truth = {(int(r[1]), int(r[3])): r for r in L if r[0] == 'truth'}
ref = {}
for r in L:
    if r[0] == 'obs':
        hit, n = float(r[15]), float(r[16]); ref[(int(r[1]), int(r[3]), r[4], int(r[6]))] = hit / n if n > 0 else 0.0
dec = {(int(r[1]), int(r[2]), int(r[5])): r for r in L if r[0] == 'dec'}
models = []
for a in sys.argv[2:]:
    name, path = a.split('=', 1); d = {}
    for l in open(path, encoding='utf-8'):
        j = json.loads(l); d[(j['b'], j['d'], j['s'])] = j
    models.append((name, d))
keys = set.intersection(*[set(d) for _, d in models])
def st(t): return 0 if t <= 3 else 1 if t <= 8 else 2
LG = lambda p: -math.log(max(p, 1e-3))
# acc[(field, stage)][battle] holds the battle's sums: the sample count, then three figures (probability,
# log score, count of p = 0) for the reference and for each model in turn. Stage 3 is all turns together.
acc = collections.defaultdict(lambda: collections.defaultdict(lambda: [0] + [0.0] * (3 * (1 + len(models)))))
for k in sorted(keys):
    bi, di, s = k; r = dec.get(k); tr = truth.get((bi, s))
    if r is None or tr is None: continue
    stage = st(int(r[4])); ri, ra = int(r[8]), int(r[9]); rm = {int(x) for x in r[10].split(',') if x}
    samples = []
    if int(tr[5]) and not ri: samples.append(('item', 'item', int(tr[5])))
    if int(tr[6]) and not ra: samples.append(('ability', 'ab', int(tr[6])))
    for m in tr[7].split(','):
        if m and int(m) not in rm: samples.append(('move', 'mv', int(m)))
    for field, key, y in samples:
        ps = [ref.get((bi, s, field, y), 0.0)] + [d[k][key].get(str(y), 0.0) if d[k][key] else None for _, d in models]
        if any(p is None for p in ps): continue
        for sg in (stage, 3):
            a = acc[(field, sg)][bi]; a[0] += 1
            for j, p in enumerate(ps): a[1 + 3 * j] += p; a[2 + 3 * j] += LG(p); a[3 + 3 * j] += p <= 0
print('field\tstage\tn\treference (mean p / log / p=0)\t' + '\t'.join(f'{n} - ref' for n, _ in models))
for (field, sg) in sorted(acc):
    B = acc[(field, sg)]; N = sum(a[0] for a in B.values())
    if N == 0: continue
    refv = [sum(a[1 + c] for a in B.values()) / N for c in range(3)]
    cells = []
    for j in range(1, len(models) + 1):
        parts = []
        for c in range(3):
            m = sum(a[1 + 3 * j + c] - a[1 + c] for a in B.values()) / N
            se = math.sqrt(sum((a[1 + 3 * j + c] - a[1 + c] - m * a[0]) ** 2 for a in B.values())) / N
            parts.append(f'{m:+.3f} ±{2*se:.3f}')
        cells.append(' / '.join(parts))
    print(f"{field}\t{'all' if sg == 3 else ['1-3','4-8','9+'][sg]}\t{N}\t{refv[0]:.3f} / {refv[1]:.3f} / {refv[2]:.3f}\t" + '\t'.join(cells))
