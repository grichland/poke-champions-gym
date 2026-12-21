"""Helpers shared by the Showdown replay tools: Showdown ids, file hashes, the private-folder check and the error
guard of the command lines."""

import hashlib
import re
import subprocess
import sys
import traceback
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def to_id(s) -> str:
    """Showdown's id of a name: lower case, letters and digits only."""
    return re.sub(r"[^a-z0-9]+", "", str(s or "").lower())


def sha256_bytes(b: bytes) -> str:
    return hashlib.sha256(b).hexdigest()


def sha256_file(path) -> str:
    return sha256_bytes(Path(path).read_bytes())


def work_tree_of(path: Path):
    """The git work tree holding path (the nearest folder with a .git entry), or None."""
    for d in [path, *path.parents]:
        if (d / ".git").exists():
            return d
    return None


def private_dir_problem(path) -> str:
    """Why path may not hold private or derived replay files, or "" when it may: it must lie outside every
    git work tree, or be reported ignored by `git check-ignore`."""
    p = Path(path).resolve()
    top = work_tree_of(p)
    if top is None:
        return ""
    rel = p.relative_to(top).as_posix() or "."
    try:
        r = subprocess.run(["git", "-C", str(top), "check-ignore", "-q", "--", rel + "/"],
                           capture_output=True, text=True)
    except OSError:
        return "%s lies inside a git work tree and git could not be run to check that it is ignored" % p
    if r.returncode == 0:
        return ""
    if r.returncode == 1:
        return "%s lies inside a git work tree and is not ignored there" % p
    return "%s lies inside a git work tree and `git check-ignore` failed" % p


def require_private_dir(path, what: str):
    """Exits with a message unless path may hold private or derived replay files."""
    why = private_dir_problem(path)
    if why:
        raise SystemExit("refused %s: %s" % (what, why))


def run_guarded(main, argv=None) -> int:
    """main(argv), with an unexpected error shown only by its type, the OS's reason and the code lines it
    passed: its message may name a replay file, whose name holds the replay id."""
    try:
        return main(argv)
    except Exception as e:  # noqa: BLE001 - every error is reported the same safe way
        where = " <- ".join("%s:%d %s" % (Path(f.filename).name, f.lineno, f.name)
                            for f in reversed(traceback.extract_tb(e.__traceback__)))
        reason = e.strerror if isinstance(e, OSError) and e.strerror else ""
        print("stopped by %s%s (message withheld, it may name a replay file)\n  at %s"
              % (type(e).__name__, ": " + reason if reason else "", where), file=sys.stderr)
        return 2
