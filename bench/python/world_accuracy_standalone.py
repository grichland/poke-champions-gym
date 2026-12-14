"""Phase 3: score predictors standalone. For each (decision, opposing member) of a model file (CG_ACC_MODEL
format), each field not yet shown at the decision and shown by the end: the model's probability of the truth
(item, ability: its distribution; move: its probability that the move is held) against the reference, the
time-split live table's share for the species (export.tsv `obs` rows; not conditioned on the decision's
reveals). Prints, per model, field and stage, n, mean p / log score / p=0 of the reference, and the model's
differences with +-2 SE clustered by battle. Only decisions every model covers are scored.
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
# per (field, stage): per battle sums: n, then for ref and each model: p, log, zeros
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
