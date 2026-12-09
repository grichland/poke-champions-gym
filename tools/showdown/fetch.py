"""Downloads public Showdown replays by format, newest first, into a private folder.

For each --format it reads the replay site's search (newest first), pages backwards with `before` set to the
upload time of the last row of a page, and saves each replay's JSON as <out>/<format>/<id>.json and the search
rows as <out>/<format>_index.json. A replay file that exists is not fetched again and the index is merged, so an
interrupted run can be repeated; paging goes on past pages of known replays until the window, the site or
--max-new (new replays of all formats together) ends it. --dry-run reads the search and merges the index but
fetches no replay.

Politeness: one request at a time, --delay seconds between requests (at least 0.5), at most 5 tries per request
with doubling waits, and the whole run stops after 20 failures in a row (failed requests, and replay answers
that are not the replay asked for).

Privacy: the files hold usernames and replay ids, so --out must lie outside every git work tree or be ignored
there. The console and <out>/fetch-log.jsonl get counts and times only, never an id or a name.

usage: python tools/showdown/fetch.py --format FORMAT [--format ...] --out DIR --max-new N
       [--before T] [--until T] [--delay S] [--dry-run]
T is unix seconds or an ISO date and time (UTC when no zone is given). Standard library only.
"""

import argparse
import json
import os
import re
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from datetime import datetime, timezone
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from common import require_private_dir, run_guarded  # noqa: E402

SITE = "https://replay.pokemonshowdown.com"
USER_AGENT = "champions-gym-replays"
TRIES = 5
FIRST_WAIT = 2.0
MAX_FAILURES_IN_A_ROW = 20
MIN_DELAY = 0.5
ID_RE = re.compile(r"^[a-z0-9]+-[a-z0-9-]+$")
FORMAT_RE = re.compile(r"^[a-z0-9]+$")


class StopRun(Exception):
    """Too many failed requests in a row."""


class NotFound(Exception):
    """The site answered 404."""


def default_opener(url: str, timeout: float) -> bytes:
    req = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
    try:
        with urllib.request.urlopen(req, timeout=timeout) as r:
            return r.read()
    except urllib.error.HTTPError as e:
        if e.code == 404:
            raise NotFound() from None
        raise


class Client:
    """One request at a time, a fixed delay between requests, retries with doubling waits."""

    def __init__(self, opener=default_opener, delay=1.0, sleep=time.sleep, clock=time.monotonic, timeout=30.0):
        if delay < MIN_DELAY:
            raise ValueError("delay below %.1f s" % MIN_DELAY)
        self.opener, self.delay, self.sleep, self.clock, self.timeout = opener, delay, sleep, clock, timeout
        self.last = None
        self.failures_in_a_row = 0
        self.requests = 0

    def _wait_turn(self):
        if self.last is not None:
            wait = self.delay - (self.clock() - self.last)
            if wait > 0:
                self.sleep(wait)
        self.last = self.clock()

    def get(self, url: str, usable=None):
        """The body, or None when the request failed: a 404 or an answer that `usable` rejects at once, other
        errors after TRIES tries. Stops the run after too many failures in a row."""
        wait = FIRST_WAIT
        for attempt in range(TRIES):
            self._wait_turn()
            self.requests += 1
            try:
                body = self.opener(url, self.timeout)
            except NotFound:
                break
            except Exception:  # noqa: BLE001 - any network or server error is retried
                if attempt + 1 < TRIES:
                    self.sleep(wait)
                    wait *= 2
                continue
            if usable is not None and not usable(body):
                break
            self.failures_in_a_row = 0
            return body
        self.failures_in_a_row += 1
        if self.failures_in_a_row >= MAX_FAILURES_IN_A_ROW:
            raise StopRun()
        return None


def search_url(fmt: str, before) -> str:
    q = {"format": fmt}
    if before is not None:
        q["before"] = str(before)
    return SITE + "/search.json?" + urllib.parse.urlencode(q)


def replay_url(rid: str) -> str:
    return SITE + "/" + urllib.parse.quote(rid) + ".json"


def parse_time(s: str) -> int:
    """Unix seconds from an integer or an ISO date and time (UTC when no zone is given)."""
    s = s.strip()
    if re.fullmatch(r"\d+", s):
        return int(s)
    t = datetime.fromisoformat(s)
    if t.tzinfo is None:
        t = t.replace(tzinfo=timezone.utc)
    return int(t.timestamp())


def write_atomic(path: Path, data: bytes):
    tmp = path.with_name(path.name + ".part")
    tmp.write_bytes(data)
    os.replace(tmp, path)


def load_index(path: Path) -> dict:
    if not path.exists():
        return {}
    rows = json.loads(path.read_text(encoding="utf-8"))
    return {r["id"]: r for r in rows if isinstance(r, dict) and isinstance(r.get("id"), str)}


def save_index(path: Path, rows: dict):
    ordered = sorted(rows.values(), key=lambda r: (-int(r.get("uploadtime") or 0), r["id"]))
    write_atomic(path, (json.dumps(ordered, ensure_ascii=False) + "\n").encode("utf-8"))


def valid_row(row) -> bool:
    return (isinstance(row, dict) and isinstance(row.get("id"), str) and ID_RE.match(row["id"]) is not None
            and isinstance(row.get("uploadtime"), int))


def valid_replay(body: bytes, rid: str) -> bool:
    try:
        r = json.loads(body.decode("utf-8"))
    except (UnicodeDecodeError, ValueError):
        return False
    return isinstance(r, dict) and r.get("id") == rid and isinstance(r.get("log"), str)


def fetch_format(client: Client, out: Path, fmt: str, max_new: int, before=None, until=None, dry_run=False):
    """Pages one format's search and fetches up to max_new new replays (in a dry run: counts them and fetches
    nothing). Returns the counts."""
    c = {"format": fmt, "pages": 0, "rows_seen": 0, "new": 0, "known": 0, "failed": 0, "bad_rows": 0,
         "search_failed": 0, "stopped_by": ""}
    folder = out / fmt
    index_path = out / (fmt + "_index.json")
    index = load_index(index_path)
    if not dry_run:
        folder.mkdir(parents=True, exist_ok=True)
    while not c["stopped_by"]:
        body = client.get(search_url(fmt, before))
        if body is None:
            c["search_failed"] += 1
            c["stopped_by"] = "search failed"
            break
        try:
            page = json.loads(body.decode("utf-8"))
        except (UnicodeDecodeError, ValueError):
            c["search_failed"] += 1
            c["stopped_by"] = "search page not JSON"
            break
        if not isinstance(page, list) or not page:
            c["stopped_by"] = "site end"
            break
        c["pages"] += 1
        changed = False
        for row in page:
            if not valid_row(row):
                c["bad_rows"] += 1
                continue
            if until is not None and row["uploadtime"] < until:
                c["stopped_by"] = "window end"
                break
            c["rows_seen"] += 1
            if row["id"] not in index:
                index[row["id"]] = row
                changed = True
            if (folder / (row["id"] + ".json")).exists():
                c["known"] += 1
                continue
            if c["new"] >= max_new:
                c["stopped_by"] = "max new"
                break
            if dry_run:
                c["new"] += 1
                continue
            # an answer that is not the replay asked for counts as a failed request
            data = client.get(replay_url(row["id"]), lambda b, rid=row["id"]: valid_replay(b, rid))
            if data is None:
                c["failed"] += 1
                continue
            write_atomic(folder / (row["id"] + ".json"), data)
            c["new"] += 1
        if changed:
            save_index(index_path, index)
        rows = [r for r in page if valid_row(r)]
        if not rows:
            c["stopped_by"] = c["stopped_by"] or "page without valid rows"
            break
        last = rows[-1]["uploadtime"]
        if before is not None and last >= before:
            c["stopped_by"] = c["stopped_by"] or "no progress"
            break
        before = last
    return c


def log_line(out: Path, rec: dict):
    print(json.dumps(rec, sort_keys=True))
    with open(out / "fetch-log.jsonl", "a", encoding="utf-8", newline="\n") as f:
        f.write(json.dumps(rec, sort_keys=True) + "\n")


def run(formats, out: Path, max_new: int, before=None, until=None, delay=1.0, dry_run=False,
        opener=default_opener, sleep=time.sleep, clock=time.monotonic, wall=time.time) -> int:
    for fmt in formats:
        if not FORMAT_RE.match(fmt):
            raise SystemExit("a format is a Showdown format id: lower case letters and digits")
    if max_new < 0:
        raise SystemExit("--max-new must be 0 or more")
    require_private_dir(out, "--out")
    out.mkdir(parents=True, exist_ok=True)
    client = Client(opener, delay, sleep, clock)
    started = wall()
    log_line(out, {"event": "start", "time": int(started), "formats": len(formats), "dry_run": dry_run})
    status, new = 0, 0
    for fmt in formats:
        if new >= max_new:
            log_line(out, {"event": "skipped", "format": fmt, "reason": "max new reached"})
            continue
        t0 = wall()
        try:
            c = fetch_format(client, out, fmt, max_new - new, before, until, dry_run)
        except StopRun:
            log_line(out, {"event": "stopped", "format": fmt, "reason": "%d failed requests in a row"
                           % MAX_FAILURES_IN_A_ROW, "time": int(wall())})
            status = 1
            break
        new += c["new"]
        c.update(event="format", seconds=round(wall() - t0, 1), dry_run=dry_run)
        log_line(out, c)
    log_line(out, {"event": "end", "time": int(wall()), "seconds": round(wall() - started, 1),
                   "requests": client.requests, "new": new, "dry_run": dry_run})
    return status


def main(argv=None) -> int:
    return run_guarded(_main, argv)


def _main(argv) -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--format", action="append", required=True, help="Showdown format id (repeatable)")
    ap.add_argument("--out", required=True, help="private folder for the replays (outside git, or ignored)")
    ap.add_argument("--max-new", type=int, required=True,
                    help="stop the run after this many new replays, all formats together")
    ap.add_argument("--before", help="start paging before this time")
    ap.add_argument("--until", help="stop at rows uploaded before this time")
    ap.add_argument("--delay", type=float, default=1.0, help="seconds between requests (at least 0.5)")
    ap.add_argument("--dry-run", action="store_true",
                    help="index only: read the search, merge the index, log the counts; fetch no replay")
    a = ap.parse_args(argv)
    if a.delay < MIN_DELAY:
        ap.error("--delay must be at least %.1f" % MIN_DELAY)
    before = parse_time(a.before) if a.before else None
    until = parse_time(a.until) if a.until else None
    return run(a.format, Path(a.out), a.max_new, before, until, a.delay, a.dry_run)


if __name__ == "__main__":
    sys.exit(main())
