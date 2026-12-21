"""Benchmark of the ways to get a `BatchEnv` observation into torch tensors on a device.

Each step observes every game, makes the model's input tensors on `device` (synchronized, so the
time includes the copy a model would wait for), then acts with random legal actions from the mask
(`cg.N_ACTIONS` columns). The modes run in alternating rounds on one environment. The time reported
per call, in microseconds, covers the observation and the tensors and excludes the action.

Usage: PYTHONPATH=python python bench/python/torch_pipeline.py [--teams TEAMS_JSON] [--device cuda]
       [--games 1,64,256,4096] [--threads 1,8] [--secs 20] [--rounds 5] [--out FILE]

Modes:
  observe_only  env.observe_tensors(out=buf): the floor, with no tensors made
  adapter       the method of docs/examples/pcsa_former_policy.py: fresh numpy arrays each call
                (out=None), then torch.from_numpy(np.ascontiguousarray(x)).to(device) per block
  reuse         the same, with out= reusing the numpy arrays
  views         torch tensors allocated once (pinned when the device is cuda), with numpy views of
                them passed as out=, so Rust writes into torch memory; then per block
                .to(device, non_blocking=True)
  packed        all twelve fields carved from one pinned byte tensor; one copy to the device with
                non_blocking=True, the fields being views of the device copy
"""

import argparse
import json
import platform
import time

import numpy as np
import torch

import champions_gym as cg
from champions_gym.obs import DTYPES, SHAPES, Tensors

BLOCKS = ("rows", "row_ids", "field", "last", "last_ids", "mask", "opp_prior", "opp_preview", "opp_preview_seen", "kind")
TORCH_DT = {"float32": torch.float32, "int32": torch.int32, "uint8": torch.uint8, "int64": torch.int64}


class Views:
    """One torch tensor per field for N games; `out` holds numpy views of them for
    `observe_tensors`."""

    def __init__(self, n, pin):
        self.t = {k: torch.zeros((n,) + SHAPES[k], dtype=TORCH_DT[DTYPES[k]], pin_memory=pin) for k in Tensors._fields}
        self.out = Tensors(*(self.t[k].numpy() for k in Tensors._fields))

    def to(self, device):
        """Returns the model's blocks copied to `device`, one copy per block."""
        return {k: self.t[k].to(device, non_blocking=True) for k in BLOCKS}


class Packed:
    """One byte tensor that holds every field at a 64-byte aligned offset, so that a single copy
    moves them all to the device."""

    def __init__(self, n, pin, device):
        self.spans, off = {}, 0
        for k in Tensors._fields:
            shape = (n,) + SHAPES[k]
            nbytes = int(np.prod(shape)) * np.dtype(DTYPES[k]).itemsize
            self.spans[k] = (off, nbytes, shape)
            off = (off + nbytes + 63) // 64 * 64
        self.host = torch.zeros(off, dtype=torch.uint8, pin_memory=pin)
        h = self.host.numpy()
        self.out = Tensors(*(h[o : o + b].view(DTYPES[k]).reshape(s) for k, (o, b, s) in self.spans.items()))
        self.dev = torch.empty(off, dtype=torch.uint8, device=device)

    def to(self, device):
        """Copies the whole buffer to the device and returns the model's blocks as views of the
        copy. The device is the one given at construction; `device` is unused."""
        self.dev.copy_(self.host, non_blocking=True)
        return {k: self.dev[o : o + b].view(TORCH_DT[DTYPES[k]]).reshape(s) for k, (o, b, s) in self.spans.items() if k in BLOCKS}


def main():
    """Runs every mode for each batch size and thread count; one JSON line per mode."""
    ap = argparse.ArgumentParser()
    ap.add_argument("--teams")
    ap.add_argument("--device", default="cuda" if torch.cuda.is_available() else "cpu")
    ap.add_argument("--games", default="1,64,256,4096")
    ap.add_argument("--threads", default="1,8")
    ap.add_argument("--secs", type=float, default=20.0)
    ap.add_argument("--rounds", type=int, default=5)
    ap.add_argument("--modes", default="observe_only,adapter,reuse,views,packed")
    ap.add_argument("--model", type=int, default=0, help="hidden 1024x1024 layers of a stand-in MLP run on rows each step (0: none)")
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--out")
    a = ap.parse_args()
    dev = torch.device(a.device)
    cuda = dev.type == "cuda"
    sync = torch.cuda.synchronize if cuda else (lambda: None)
    modes = a.modes.split(",")
    base = {"bench": "torch_pipeline", "python": platform.python_version(), "numpy": np.__version__, "torch": torch.__version__,
            "device": torch.cuda.get_device_name(dev) if cuda else platform.processor(), "cg": cg.__version__}
    lines = []
    for n in [int(x) for x in a.games.split(",")]:
        for th in [int(x) for x in a.threads.split(",")]:
            env = cg.BatchEnv(a.teams, n, seed=a.seed, threads=th)
            rng = np.random.default_rng(a.seed)
            buf = cg.new_tensors(n)
            views = Views(n, cuda)
            packed = Packed(n, cuda, dev)

            def step(m):
                """Makes one observation in mode `m`. Returns (the mask as numpy, the device
                tensors by block name, or None for `observe_only`)."""
                if m == "observe_only":
                    t = env.observe_tensors(out=buf)
                    return t.mask, None
                if m in ("adapter", "reuse"):
                    t = env.observe_tensors(out=None if m == "adapter" else buf)
                    x = {k: torch.from_numpy(np.ascontiguousarray(getattr(t, k))).to(dev) for k in BLOCKS}
                    return t.mask, x
                holder = views if m == "views" else packed
                env.observe_tensors(out=holder.out)
                return holder.out.mask, holder.to(dev)

            net = None
            if a.model:  # a stand-in model, so the device is busy every step as it is in training
                net = torch.nn.Sequential(torch.nn.Flatten(), torch.nn.Linear(SHAPES["rows"][0] * SHAPES["rows"][1], 1024), torch.nn.ReLU(),
                                          *[m for _ in range(a.model) for m in (torch.nn.Linear(1024, 1024), torch.nn.ReLU())],
                                          torch.nn.Linear(1024, cg.N_ACTIONS)).to(dev)
            inner = step
            dev_rows = torch.zeros((n,) + SHAPES["rows"], device=dev)  # the model's input in observe_only, which makes no copy

            def step(m):
                """Makes the observation as above, then runs the stand-in model when there is one."""
                mask, x = inner(m)
                if net is not None:
                    rows = x["rows"] if x is not None else dev_rows
                    with torch.no_grad():
                        net(rows.float())
                return mask, x

            for m in modes:  # warm-up: the allocator, the CUDA context, page faults
                for _ in range(3):
                    step(m)
                    sync()
            tot = {m: [0, 0, 0.0, 0.0] for m in modes}  # calls, decisions, wall seconds, seconds in observe and tensors
            per = a.secs / a.rounds / len(modes)
            for _ in range(a.rounds):
                for m in modes:
                    t0 = time.perf_counter()
                    d0 = env.decisions
                    calls, t_in = 0, 0.0
                    while time.perf_counter() - t0 < per:
                        x0 = time.perf_counter()
                        mask, _x = step(m)
                        sync()
                        t_in += time.perf_counter() - x0
                        calls += 1
                        acts = ((1.0 - rng.random(mask.shape, dtype=np.float32)) * mask).argmax(axis=1).astype(np.int32)
                        env.act(acts)
                    tot[m][0] += calls
                    tot[m][1] += env.decisions - d0
                    tot[m][2] += time.perf_counter() - t0
                    tot[m][3] += t_in
            floor = tot["observe_only"][3] / tot["observe_only"][0] if "observe_only" in tot else None
            for m in modes:
                c, d, w, t_in = tot[m]
                us = t_in * 1e6 / c
                line = {**base, "mode": m, "n": n, "threads": th, "model_layers": a.model, "calls": c, "us_per_call": round(us, 2),
                        "us_per_game": round(us / n, 3), "decisions_per_s": round(d / w, 1)}
                if floor is not None and m != "observe_only":
                    line["us_over_observe"] = round(us - floor * 1e6, 2)
                lines.append(line)
                print(json.dumps(line), flush=True)
    if a.out:
        with open(a.out, "a") as f:
            for l in lines:
                f.write(json.dumps(l) + "\n")


if __name__ == "__main__":
    main()
