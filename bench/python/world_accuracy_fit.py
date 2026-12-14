"""Approach 3: the table's source weights (ladder team own count, live sighting, op.gg team, CG's plain team)
fitted by the held-out log-likelihood of what the battles showed, rolling by day: the weights used on day D are
fitted on the battles of the days before D only (each observation scored with the table of its own day's time
split). Optional per-species shrinkage kappa toward the shares of all species. Writes CG_ACC_FIT lines.
usage: cg-venv/Scripts/python.exe bench/python/world_accuracy_fit.py export.tsv fit.tsv [--kappa]
(export.tsv: env/tests/world_accuracy.rs with CG_ACC_EXPORT; fit.tsv: its CG_ACC_FIT; world-accuracy branch, 14 Dec 2026)"""
import sys, collections, math
import numpy as np, torch
rows=[l.rstrip('\n').split('\t') for l in open(sys.argv[1],encoding='utf-8') if l.startswith('obs\t')]
kappa_on='--kappa' in sys.argv
day=np.array([int(r[2]) for r in rows]); field=np.array([r[4] for r in rows])
H=np.array([[float(r[7+2*k]) for k in range(4)] for r in rows]); N=np.array([[float(r[8+2*k]) for k in range(4)] for r in rows])
G=np.array([float(r[-1]) for r in rows])
# one observation per battle, member, field and value (the export writes each once)
LIVE=np.array([1.0,5.0,3.0,1.0])
def loglik(theta, kappa, idx):
    t=torch.as_tensor
    h=t(H[idx]); n=t(N[idx]); g=t(G[idx])
    num=(h*theta).sum(1)+kappa*g; den=(n*theta).sum(1)+kappa
    p=torch.where(den>0, num/den.clamp_min(1e-12), torch.zeros_like(num))
    return torch.log(p.clamp_min(1e-3))
def fit(idx):
    phi=torch.zeros(3,dtype=torch.float64,requires_grad=True)  # log of seen, opgg, plain; ladder fixed at 1
    lk=torch.tensor(math.log(5.0),dtype=torch.float64,requires_grad=True)
    with torch.no_grad(): phi[:]=torch.log(torch.tensor([5.0,3.0,1.0],dtype=torch.float64))
    params=[phi]+([lk] if kappa_on else [])
    opt=torch.optim.LBFGS(params,lr=0.5,max_iter=200,line_search_fn='strong_wolfe')
    def closure():
        opt.zero_grad()
        theta=torch.cat([torch.ones(1,dtype=torch.float64),torch.exp(phi.clamp(-12,8))])
        k=torch.exp(lk.clamp(-12,10)) if kappa_on else torch.tensor(0.0,dtype=torch.float64)
        loss=-loglik(theta,k,idx).mean()
        loss.backward(); return loss
    opt.step(closure)
    theta=np.concatenate([[1.0],np.exp(phi.detach().clamp(-12,8).numpy())])
    k=float(np.exp(lk.detach().clamp(-12,10).numpy())) if kappa_on else 0.0
    return theta,k
days=sorted(set(day.tolist()))
out=open(sys.argv[2],'w',encoding='utf-8')
out.write('# day\tladder\tseen\topgg\tplain\tkappa\tfitted on\n')
MIN=300
for D in days:
    idx=np.where(day<D)[0]
    if len(idx)<MIN:
        out.write(f"{D}\t1\t5\t3\t1\t0\t{len(idx)} (too few: live weights)\n"); continue
    theta,k=fit(idx)
    out.write(f"{D}\t{theta[0]:.4f}\t{theta[1]:.4f}\t{theta[2]:.4f}\t{theta[3]:.4f}\t{k:.4f}\t{len(idx)}\n")
    print(D,len(idx),np.round(theta,3),round(k,3),flush=True)
# held-out log-likelihood of each day's observations under its own fitted weights vs live (marginal, before any reveal)
