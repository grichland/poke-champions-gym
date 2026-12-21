"""Decompresses the doubles tape sets into target/ for the Rust harness (rig_doubles)."""
import gzip
import pathlib
import sys

root = pathlib.Path(__file__).resolve().parents[2]
src = root / "tools" / "rig" / "data" / "doubles"
sets = sys.argv[1:] or ["tapes", "tapes-doubles-pool", "tapes-scenarios", "heldout-a-ladder", "heldout-a-pool",
                         "tapes-regmd-pool"]
for name in sets:
    out = root / "target" / ("doubles-" + name)
    out.mkdir(parents=True, exist_ok=True)
    n = 0
    for f in sorted((src / name).glob("*.jsonl.gz")):
        (out / f.name[:-3]).write_bytes(gzip.decompress(f.read_bytes()))
        n += 1
    print(name, n, "->", out.relative_to(root))
