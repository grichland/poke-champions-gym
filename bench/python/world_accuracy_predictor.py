"""Linear build predictor for the world-accuracy harness (env/tests/world_accuracy.rs): logistic
regression on hashed one-hot features that predicts each opposing member's item, ability and moves.

The item and the ability each get a softmax over their classes; every move gets its own sigmoid.
The model is retrained for each battle day D on what was known before D only: the earlier days'
battles (each turn decision a row, labelled by what the battle showed by its end), the pool's teams
first met (or dated) before D, and the undated plain teams (full sets, as preview rows). Features:
the species; the other preview species; their lead; the revealed item, ability and moves; the turn
stage; each also crossed with the species. A move the battle did not show is a negative with
weight 0.3 in a battle row, because the member may still carry it, and with weight 1 in a pool row.

usage: python bench/python/world_accuracy_predictor.py export.tsv model.jsonl
       (needs numpy and torch)
export.tsv is what the harness writes with CG_ACC_EXPORT; model.jsonl is what it reads through
CG_ACC_MODEL: one line per decision row of each predicted day, with the item, ability and move
probabilities."""
import sys, json, collections, zlib, time
import numpy as np, torch
torch.set_num_threads(2)
DIM=1<<17
lines=[l.rstrip('\n').split('\t') for l in open(sys.argv[1],encoding='utf-8')]
teams=[r for r in lines if r[0]=='team']; battles={int(r[1]):r for r in lines if r[0]=='battle'}
truth={(int(r[1]),int(r[3])):r for r in lines if r[0]=='truth'}
decs=[r for r in lines if r[0]=='dec']
# Index of a feature in the hashed space of DIM slots: the CRC-32 of the feature's tuple.
def h(*a): return zlib.crc32(repr(a).encode())%DIM
# The hashed feature indices of one member at one decision; stage 3 marks a pool row (at preview).
def feats(sp, others, lead, rev_item, rev_ab, rev_moves, stage):
    f=[h('b'),h('sp',sp),h('st',stage),h('sp-st',sp,stage)]
    for o in others: f+= [h('o',o),h('sp-o',sp,o)]
    if lead is not None: f+= [h('lead',lead),h('sp-lead',sp,lead), h('islead', lead==sp)]
    if rev_item: f+= [h('ri',rev_item),h('sp-ri',sp,rev_item)]
    if rev_ab: f+= [h('ra',rev_ab),h('sp-ra',sp,rev_ab)]
    for m in rev_moves: f+= [h('rm',m),h('sp-rm',sp,m)]
    return f
# Stage of the battle from the turn number: 0 for turns up to 3, 1 for turns 4 to 8, 2 after that.
def stage(turn): return 0 if turn<=3 else 1 if turn<=8 else 2
ITEMS=sorted({int(x.split(':')[1]) for t in teams for x in t[4].split(' ')}|{int(r[5]) for r in truth.values() if r[5]!='0'})
ABS=sorted({int(x.split(':')[2]) for t in teams for x in t[4].split(' ')}|{int(r[6]) for r in truth.values() if r[6]!='0'})
MOVES=sorted({int(m) for t in teams for x in t[4].split(' ') for m in x.split(':')[3].split(',') if m}|{int(m) for r in truth.values() for m in r[7].split(',') if m})
ii={x:i for i,x in enumerate(ITEMS)}; ai={x:i for i,x in enumerate(ABS)}; mi={x:i for i,x in enumerate(MOVES)}
# Pool rows: (day, features, item label or -1, ability label or -1, move indices, whether the moves
# are the full set).
pool_rows=[]
for t in teams:
    first=int(t[2]); mons=[x.split(':') for x in t[4].split(' ')]
    sps=[int(m[0]) for m in mons]
    for k,m in enumerate(mons):
        sp=int(m[0]); others=[s for j,s in enumerate(sps) if j!=k]
        mv=[mi[int(x)] for x in m[3].split(',') if x and int(x) in mi]
        pool_rows.append((first if t[3]!='plain' else -10**9, feats(sp,others,None,0,0,[], 3), ii.get(int(m[1]),-1), ai.get(int(m[2]),-1), mv, True))
dec_rows=[]
for r in decs:
    bi,di,day,turn,slot,sp=map(int,r[1:7]); rev_item,rev_ab=int(r[8]),int(r[9]); rev_moves=[int(x) for x in r[10].split(',') if x]
    b=battles[bi]; six=[int(x) for x in b[3].split(',')]; lead=int(b[4]); others=[s for j,s in enumerate(six) if j!=slot]
    tr=truth.get((bi,slot))
    if tr is None: continue
    it=int(tr[5]); ab=int(tr[6]); mv=[mi[int(x)] for x in tr[7].split(',') if x and int(x) in mi]
    dec_rows.append((day,bi,di,slot,sp,rev_item,rev_ab,rev_moves, feats(sp,others,six[lead] if lead>=0 else None,rev_item,rev_ab,rev_moves,stage(turn)), ii.get(it,-1) if it else -1, ai.get(ab,-1) if ab else -1, mv))
class LR(torch.nn.Module):
    """One linear layer over the hashed features; `forward` returns the item, ability and move logits."""
    def __init__(s):
        super().__init__()
        s.e=torch.nn.EmbeddingBag(DIM,len(ITEMS)+len(ABS)+len(MOVES),mode='sum',sparse=True); torch.nn.init.zeros_(s.e.weight)
    def forward(s,idx,off): 
        z=s.e(idx,off); a=len(ITEMS); b=a+len(ABS); return z[:,:a],z[:,a:b],z[:,b:]
# The feature lists `F` as the flat indices and offsets that EmbeddingBag takes.
def batchify(F):
    idx=torch.tensor([x for f in F for x in f]); off=torch.tensor(np.cumsum([0]+[len(f) for f in F[:-1]]))
    return idx,off
# Trains a model on `rows` of (features, item label, ability label, move indices, moves complete)
# with Adagrad, in batches of 512, shuffled by a fixed seed per epoch.
def train(rows, epochs=3, lr=0.1):
    m=LR(); opt=torch.optim.Adagrad(m.parameters(),lr=lr)
    n=len(rows); order=np.arange(n)
    for ep in range(epochs):
        np.random.default_rng(ep).shuffle(order)
        for s in range(0,n,512):
            B=[rows[i] for i in order[s:s+512]]
            idx,off=batchify([b[0] for b in B]); zi,za,zm=m(idx,off)
            yi=torch.tensor([b[1] for b in B]); ya=torch.tensor([b[2] for b in B])
            loss=torch.nn.functional.cross_entropy(zi,yi.clamp_min(0),reduction='none')[yi>=0].sum()+torch.nn.functional.cross_entropy(za,ya.clamp_min(0),reduction='none')[ya>=0].sum()
            ym=torch.zeros(len(B),len(MOVES))
            rr=[k for k,b in enumerate(B) for _ in b[3]]; cc=[j for b in B for j in b[3]]
            if rr: ym[rr,cc]=1.0
            # In a row whose moves are only those the battle showed, a move not shown is a weaker
            # negative (weight 0.3).
            wm=torch.tensor([[1.0] if b[4] else [0.3] for b in B]).expand(-1,len(MOVES)).clone(); wm[ym>0]=1.0
            loss=loss+(torch.nn.functional.binary_cross_entropy_with_logits(zm,ym,reduction='none')*wm).sum()
            loss=loss/len(B)
            opt.zero_grad(); loss.backward(); opt.step()
    return m
days=sorted({r[0] for r in dec_rows})
out=open(sys.argv[2],'w',encoding='utf-8'); t0=time.time()
for D in days:
    tr=[(f,i,a,mv,True) for (d,f,i,a,mv,full) in pool_rows if d<D]+[(r[8],r[9],r[10],r[11],False) for r in dec_rows if r[0]<D]
    test=[r for r in dec_rows if r[0]==D]
    if len(tr)<1000 or not test: continue
    m=train(tr)
    with torch.no_grad():
        for s in range(0,len(test),1024):
            B=test[s:s+1024]; idx,off=batchify([b[8] for b in B]); zi,za,zm=m(idx,off)
            pi=torch.softmax(zi,1).numpy(); pa=torch.softmax(za,1).numpy(); pm=torch.sigmoid(zm).numpy()
            for k,b in enumerate(B):
                top=np.argsort(-pi[k])[:40]; item={str(ITEMS[j]):round(float(pi[k,j]),5) for j in top if pi[k,j]>1e-4}
                ab={str(ABS[j]):round(float(pa[k,j]),5) for j in np.argsort(-pa[k])[:12] if pa[k,j]>1e-4}
                top=np.argsort(-pm[k])[:80]; mv={str(MOVES[j]):round(float(pm[k,j]),5) for j in top}
                out.write(json.dumps({"b":b[1],"d":b[2],"s":b[3],"item":item,"ab":ab,"mv":mv})+'\n')
    print(D,len(tr),len(test),f"{time.time()-t0:.0f}s",flush=True)
