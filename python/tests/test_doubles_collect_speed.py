"""The collection speed tool of the per-seat doubles mode (bench/python/doubles_collect_speed.py) for a few steps
on four games, through its `main()`. Needs numpy (skipped without it). Plain-script mode:
PYTHONPATH=python python python/tests/test_doubles_collect_speed.py"""

import contextlib
import io
import os
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(os.path.dirname(os.path.dirname(HERE)), "bench", "python"))

try:
    import numpy as np
except ImportError:  # pragma: no cover
    np = None


class Skipped(Exception):
    """A skip in plain-script mode when pytest is not installed."""


def need_tool():
    """The tool module, or the test is skipped when numpy is not installed."""
    if np is None:
        try:
            import pytest
        except ImportError:
            raise Skipped("numpy is not installed") from None
        pytest.importorskip("numpy")
    import doubles_collect_speed as dcs

    return dcs


def run(dcs, args):
    """main()'s exit code and the key=value fields of its line."""
    buf = io.StringIO()
    with contextlib.redirect_stdout(buf):
        code = dcs.main(args)
    line = next(x for x in buf.getvalue().splitlines() if x.startswith("tool=doubles_collect_speed_py"))
    line, _, error = line.partition(" error=")  # the last field, its value may hold spaces
    kv = dict(p.split("=", 1) for p in line.split(" "))
    if error:
        kv["error"] = error
    return code, kv


def test_few_steps_each_variant():
    dcs = need_tool()
    for variant in dcs.VARIANTS:
        code, kv = run(dcs, ["--games-in-flight", "4", "--threads", "1", "--steps", "6", "--warmup-steps", "2", "--variant", variant])
        assert "error" not in kv, kv
        assert kv["variant"] == variant and kv["n"] == "4" and kv["steps"] == "6", kv
        assert int(kv["asked"]) == int(kv["seen"]) <= 6 * 4, kv
        assert kv["games"] == kv["games_counter"] and int(kv["games_all"]) == int(kv["games"]) + int(kv["unasked"]), kv
        assert kv["illegal"] == "0" and kv["refusals"] == "0", kv
        assert int(kv["bytes_per_step"]) == 4 * 31059, kv
        assert code == (0 if kv["problems"] == "0" else 1), kv


def test_same_seed_same_counts_and_out_file():
    dcs = need_tool()
    with tempfile.TemporaryDirectory() as d:
        out = os.path.join(d, "rows.txt")
        args = ["--games-in-flight", "4", "--threads", "1", "--seed", "3", "--steps", "8", "--out", out]
        a, b = run(dcs, args)[1], run(dcs, args)[1]
        for k in ("steps", "games", "asked", "turns_mean", "truncated", "unasked", "problems"):
            assert a[k] == b[k], (k, a, b)
        with open(out, encoding="utf-8") as fh:
            assert len([x for x in fh if x.startswith("tool=doubles_collect_speed_py")]) == 2


def test_build_error_is_a_row():
    dcs = need_tool()
    with tempfile.TemporaryDirectory() as d:
        code, kv = run(dcs, ["--games-in-flight", "4", "--threads", "1", "--steps", "2", "--teams", os.path.join(d, "missing.json")])
    assert code == 1 and "error" in kv and kv["steps"] == "0" and kv["games"] == "0", kv


def test_draw_is_uniform_and_legal():
    dcs = need_tool()
    n = 3
    mask = np.zeros((n, 45, 45), dtype=np.uint8)
    mask[0, 0, 5] = mask[0, 3, 3] = mask[0, 44, 44] = 1
    mask[2, 7, 1] = 1
    draw = dcs.Draw(n, 1)
    seen = set()
    for step in range(200):
        acts, empty = draw(mask, step)
        assert empty == 1
        assert acts[1] == 0 and acts[2] == 7 * 45 + 1
        assert mask[0].reshape(-1)[acts[0]] == 1
        seen.add(int(acts[0]))
    assert seen == {5, 3 * 45 + 3, 44 * 45 + 44}


if __name__ == "__main__":
    tests = [(n, f) for n, f in sorted(globals().items()) if n.startswith("test_") and callable(f)]
    failed = skipped = 0
    for name, f in tests:
        try:
            f()
            print("PASS", name)
        except KeyboardInterrupt:
            raise
        except BaseException as e:  # report every test; a skip (pytest's or ours) is not a failure
            if type(e).__name__ == "Skipped":
                skipped += 1
                print("SKIP", name, e)
                continue
            failed += 1
            print("FAIL", name, type(e).__name__, e)
    print("%d passed, %d failed, %d skipped" % (len(tests) - failed - skipped, failed, skipped))
    sys.exit(1 if failed else 0)
