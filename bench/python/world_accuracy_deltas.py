"""Summary table of the world-accuracy harness's output (env/tests/world_accuracy.rs): each
configuration's difference from a base configuration, printed as a Markdown table.

usage: python bench/python/world_accuracy_deltas.py BASE OUT.tsv... [--only=c1,c2] [--from=I]
       [--to=J] [--gaps]
The base configuration's row is absolute: per field, the mean probability of the truth, the log
score and the share of observations with probability 0. The other rows are differences from the
base, plus or minus two standard errors of the paired difference clustered by battle. ESS is the
mean effective sample size of the worlds per decision, followed in brackets by its ratio to the
world count. --only keeps the named configurations. --from and --to select battles by index (from
inclusive, to exclusive). --gaps adds a table of why the truth was in no world: the value was in
no build of the table, or it was in a build that was not drawn."""
import sys, math, collections
args=[a for a in sys.argv[1:] if not a.startswith('--')]
base=args[0]; paths=args[1:]
only=None; lo=0; hi=10**9
for a in sys.argv:
    if a.startswith('--only='): only=a[7:].split(',')
    if a.startswith('--from='): lo=int(a[7:])
    if a.startswith('--to='): hi=int(a[5:])
# config -> (battle, field, stage) -> [n, sum p, sum log, count p=0, brier]
rows=collections.defaultdict(dict)
times=collections.defaultdict(lambda:[0,0,0])
for path in paths:
    for line in open(path,encoding='utf-8'):
        f=line.rstrip('\n').split('\t')
        if f[0]=='#time':
            t=times[f[1]]; t[0]+=int(f[3]); t[1]+=int(f[4]); t[2]+=int(f[5]); continue
        c,b,fld,st=f[0],int(f[1]),f[2],int(f[3])
        if not (lo<=b<hi): continue
        rows[c][(b,fld,st)]=[int(f[4]),float(f[5]),float(f[6]),int(f[7]),float(f[8])]
# Sums of configuration `c` for field `fld` over the stages:
# battle -> [n, sum p, sum log, count p=0].
def per_battle(c,fld):
    d=collections.defaultdict(lambda:[0,0.0,0.0,0])
    for (b,f,s),a in rows[c].items():
        if f==fld:
            x=d[b]; x[0]+=a[0]; x[1]+=a[1]; x[2]+=a[2]; x[3]+=a[3]
    return d
# Absolute values of `c` for `fld`: ([mean p, mean log score, share p=0], n), or None without data.
def absval(c,fld):
    d=per_battle(c,fld); N=sum(x[0] for x in d.values())
    if N==0: return None
    return [sum(x[i] for x in d.values())/N for i in (1,2,3)], N
# Differences of `c` from the base for `fld`, over the battles both have with equal counts: a list
# of
# (mean difference, two standard errors clustered by battle) for mean p, log score and share p=0.
def delta(c,fld):
    a=per_battle(c,fld); r=per_battle(base,fld)
    bs=[b for b in a if b in r and a[b][0]==r[b][0]]
    N=sum(a[b][0] for b in bs)
    if N==0: return None
    out=[]
    for i in (1,2,3):
        dd={b:a[b][i]-r[b][i] for b in bs}
        m=sum(dd.values())/N
        se=math.sqrt(sum((dd[b]-m*a[b][0])**2 for b in bs))/N
        out.append((m,2*se))
    return out
# Mean effective sample size of `c` per decision, and its mean ratio to the world count.
def ess(c):
    d=per_battle(c,'ess'); N=sum(x[0] for x in d.values())
    return (sum(x[1] for x in d.values())/N, sum(x[2] for x in d.values())/N) if N else (float('nan'),)*2
confs=[c for c in rows if only is None or c in only]
print("| config | item mean p | item log | item p=0 | ability log | move mean p | move log | move p=0 | brought log | ESS | ms/decision | table ms/battle |")
print("|---|---|---|---|---|---|---|---|---|---|---|---|")
for c in confs:
    cells=[]
    if c==base or '--abs' in sys.argv and c==base:
        for fld in ('item','ability','move','brought'):
            v=absval(c,fld)
            if fld=='ability' or fld=='brought': cells.append(f"{v[0][1]:.3f}")
            else: cells += [f"{v[0][0]:.3f}", f"{v[0][1]:.3f}", f"{v[0][2]:.3f}"]
    else:
        for fld in ('item','ability','move','brought'):
            d=delta(c,fld)
            if d is None: cells += ['']*(1 if fld in('ability','brought') else 3); continue
            if fld in ('ability','brought'): cells.append(f"{d[1][0]:+.3f} ±{d[1][1]:.3f}")
            else: cells += [f"{d[0][0]:+.3f} ±{d[0][1]:.3f}", f"{d[1][0]:+.3f} ±{d[1][1]:.3f}", f"{d[2][0]:+.3f} ±{d[2][1]:.3f}"]
    e=ess(c); t=times.get(c,[0,0,0]); nb=len({b for (b,f,s) in rows[c]})
    ms=t[1]/1000/t[0] if t[0] else float('nan')
    print(f"| {c} | "+" | ".join(cells)+f" | {e[0]:.1f} ({e[1]:.2f}) | {ms:.2f} | {t[2]/1000/max(nb,1):.1f} |")
if '--gaps' in sys.argv:
    print("\n| config | item in no build | item undrawn | move in no build | move undrawn |\n|---|---|---|---|---|")
    for c in confs:
        def share(f0,fld):
            z=per_battle(c,f0); n=per_battle(c,fld)
            return sum(x[0] for x in z.values())/max(1,sum(x[0] for x in n.values()))
        print(f"| {c} | {share('item0_absent','item'):.3f} | {share('item0_undrawn','item'):.3f} | {share('move0_absent','move'):.3f} | {share('move0_other','move'):.3f} |")
