"""Soak test of `lookahead` with a scorer the way live play runs it: one process, one `Session`, one scorer player,
many battles in a row (pcsa's live Sessions run every battle of a run in one process). The battles are recorded
live ones: every message CG was sent in each `cg-messages.jsonl` under `--runs` is sent again to the Session, which
answers each request with the scorer player (its answers do not change the recorded events that follow). Each pass
over the battles renames them (`<battle>-p<pass>`), so every battle is a new one. After each battle it prints the
process's memory (committed bytes now and at peak, the working set) and the player's counts; at the end the trend of
the committed memory over the battles after the first few (least squares, MB per battle) and the peak. It fails
(exit 1) when the memory grows by more than `--max-growth` MB per battle, the peak passes `--max-peak-mb`, or a
request found no answer.

    PY=/c/Users/grich/Code/pcsa/.venv/Scripts/python.exe   (read-only: for torch and pcsa's network)
    PYTHONPATH="python;C:/Users/grich/Code/pcsa/src" $PY bench/python/soak_scorer.py \\
        --runs C:/Users/grich/Code/pcsa/output/runs/20261205-170015-run --passes 2 --scorer pcsa
    PYTHONPATH=python cg-venv/Scripts/python.exe bench/python/soak_scorer.py --runs DIR --scorer material

`--player` is the lookahead option string (default: pcsa's live player with a 2000 ms budget and short previews, so a
soak plays many battles; pass the live string to soak it as it is). Memory: Windows' GetProcessMemoryInfo, else
/proc/self/status.
"""

from __future__ import annotations

import argparse
import glob
import json
import os
import sys
import time

LIVE = ("lookahead@depth=3,worlds=24,blend=0.5,rules=1,onemega=1,unseen=1,budget_ms=2000,previewdraws=3,previewplayouts=1,"
        "previewms=3000,maxsame=4,maxswitches=2,threads=2")
CHECKPOINT = "C:/Users/grich/Code/pcsa/assets/models/league-trained-00400.pt"


def memory() -> dict:
    """This process's memory in MB: committed (private) now and at peak, the working set now and at peak."""
    mb = 1 << 20
    if sys.platform == "win32":
        import ctypes
        from ctypes import wintypes

        class PMC(ctypes.Structure):
            _fields_ = [("cb", wintypes.DWORD), ("PageFaultCount", wintypes.DWORD), ("PeakWorkingSetSize", ctypes.c_size_t),
                        ("WorkingSetSize", ctypes.c_size_t), ("QuotaPeakPagedPoolUsage", ctypes.c_size_t),
                        ("QuotaPagedPoolUsage", ctypes.c_size_t), ("QuotaPeakNonPagedPoolUsage", ctypes.c_size_t),
                        ("QuotaNonPagedPoolUsage", ctypes.c_size_t), ("PagefileUsage", ctypes.c_size_t),
                        ("PeakPagefileUsage", ctypes.c_size_t), ("PrivateUsage", ctypes.c_size_t)]  # fmt: skip

        c = PMC()
        c.cb = ctypes.sizeof(PMC)
        k = ctypes.WinDLL("kernel32")
        k.GetCurrentProcess.restype = wintypes.HANDLE
        k.K32GetProcessMemoryInfo.argtypes = [wintypes.HANDLE, ctypes.c_void_p, wintypes.DWORD]
        k.K32GetProcessMemoryInfo(k.GetCurrentProcess(), ctypes.byref(c), c.cb)
        return {"commit": c.PrivateUsage / mb, "peak_commit": c.PeakPagefileUsage / mb, "ws": c.WorkingSetSize / mb,
                "peak_ws": c.PeakWorkingSetSize / mb}  # fmt: skip
    got = {}
    for line in open("/proc/self/status"):
        k, _, v = line.partition(":")
        if k in ("VmRSS", "VmHWM", "VmData"):
            got[k] = int(v.split()[0]) / 1024
    return {"commit": got.get("VmData", 0.0), "peak_commit": got.get("VmData", 0.0), "ws": got.get("VmRSS", 0.0),
            "peak_ws": got.get("VmHWM", 0.0)}  # fmt: skip


def slope(ys: list) -> float:
    """Least-squares slope of `ys` over 0, 1, 2, ... (0 for fewer than two)."""
    n = len(ys)
    if n < 2:
        return 0.0
    mx, my = (n - 1) / 2, sum(ys) / n
    return sum((x - mx) * (y - my) for x, y in enumerate(ys)) / sum((x - mx) ** 2 for x in range(n))


def battles(runs: list) -> list:
    """The `cg-messages.jsonl` files under the run folders, in order."""
    out = []
    for r in runs:
        out += sorted(glob.glob(os.path.join(r, "battle-*", "cg-messages.jsonl")), key=lambda p: int(p.split("battle-")[-1].split(os.sep)[0].split("/")[0]))
    return out


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--runs", nargs="+", required=True, help="pcsa run folders (battle-N/cg-messages.jsonl)")
    ap.add_argument("--passes", type=int, default=1)
    ap.add_argument("--max-battles", type=int, default=0)
    ap.add_argument("--player", default=LIVE)
    ap.add_argument("--scorer", default="material", help="material, or pcsa (its network, torch)")
    ap.add_argument("--checkpoint", default=CHECKPOINT)
    ap.add_argument("--torch-threads", type=int, default=1)
    ap.add_argument("--warmup", type=int, default=3, help="battles left out of the trend")
    ap.add_argument("--max-growth", type=float, default=5.0, help="MB per battle")
    ap.add_argument("--max-peak-mb", type=float, default=8192.0)
    a = ap.parse_args(argv)

    from champions_gym.live import Session
    from champions_gym.scorer import Material, ScorerPlayer

    if a.scorer == "pcsa":
        import torch
        from pcsa.network.scorer import Scorer

        torch.set_num_threads(a.torch_threads)
        scorer = Scorer(checkpoint=a.checkpoint, device="cpu", threads=a.torch_threads, history=15)
    else:
        scorer = Material(history=15)
    player = ScorerPlayer(a.player, scorer=scorer, seed=0)
    s = Session(player=player, seed=0)
    files = battles(a.runs)
    if not files:
        print("no battles under", a.runs)
        return 1
    m0 = memory()
    print("player %s, scorer %s, %d battles x %d passes; start: commit %.0f MB, working set %.0f MB" % (a.player, a.scorer, len(files), a.passes, m0["commit"], m0["ws"]), flush=True)
    rows, unanswered, errors = [], 0, 0
    t0 = time.time()
    for p in range(a.passes):
        for f in files:
            if a.max_battles and len(rows) >= a.max_battles:
                break
            msgs = [json.loads(line) for line in open(f, encoding="utf-8")]
            asked = answered = 0
            tb = time.time()
            for x in msgs:
                if x.get("dir") != "sent" or not isinstance(x.get("message"), dict):
                    continue
                m = dict(x["message"])
                if "battle" in m:
                    m["battle"] = "%s-p%d" % (m["battle"], p)
                r = s.handle(m)
                if m.get("type") in ("decision_request", "preview_request"):
                    asked += 1
                    if isinstance(r, dict) and ("order" in r or "picks" in r):
                        answered += 1
                    elif isinstance(r, dict) and "error" in r:
                        errors += 1
            unanswered += asked - answered
            mem = memory()
            c = player.counts()
            rows.append(mem["commit"])
            print("battle %3d %-60s %2d requests (%d answered) %5.1fs | commit %6.0f MB (peak %6.0f) ws %6.0f MB (peak %6.0f) | decisions %d fallback %d scorer_memory %d" % (
                len(rows), f[-60:], asked, answered, time.time() - tb, mem["commit"], mem["peak_commit"], mem["ws"], mem["peak_ws"],
                c.get("decisions", 0), c.get("fallback", 0), c.get("scorer_memory", 0)), flush=True)  # fmt: skip
    mem = memory()
    trend = slope(rows[a.warmup:])
    print("%d battles in %.0f s; commit after the warm-up: %.0f -> %.0f MB, trend %+.2f MB per battle; peak commit %.0f MB, peak working set %.0f MB; unanswered %d, errors %d, anomalies %d" % (
        len(rows), time.time() - t0, rows[min(a.warmup, len(rows) - 1)], rows[-1], trend, mem["peak_commit"], mem["peak_ws"], unanswered, errors,
        len(getattr(s, "anomalies", []) or [])), flush=True)  # fmt: skip
    # the commit after a battle swings with the last batch (the allocators keep what they freed): over three
    # passes or more the trend is that of the passes' medians from the second on, battle for battle
    per = len(files) if not a.max_battles else min(len(files), a.max_battles)
    passes = [sorted(rows[i:i + per]) for i in range(0, len(rows), per)]
    medians = [x[len(x) // 2] for x in passes if len(x) == per]
    print("median commit per pass (MB): %s" % ", ".join("%.0f" % m for m in medians))
    if len(medians) >= 3:
        trend = (medians[-1] - medians[1]) / (per * (len(medians) - 2))
        print("trend of the medians from the second pass: %+.2f MB per battle" % trend)
    for x in (getattr(s, "anomalies", []) or [])[:5]:
        print("anomaly:", x)
    ok = trend <= a.max_growth and mem["peak_commit"] <= a.max_peak_mb and unanswered == 0 and errors == 0
    print("OK" if ok else "FAILED")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
