"""Event conformance check: the events the simulator emits against a controller's recorded stream.

Usage: python bench/python/conformance.py RECORDED.jsonl.gz CG_EVENTS.jsonl [CG_EVENTS.jsonl ...]
       [--out FILE.json]

RECORDED is a stream recorded from a live controller (contracts/LIVE.md): one battle per line, whose
`messages` list holds the `events` messages sent by the controller. Each CG_EVENTS file is written by
`players_run --events-out` and holds each seat's messages under `record0` and `record1`. For every event
kind the check collects the sets of fields seen on each side, the values of the enumerated fields and
the most common following event. The report lists what the simulator emits that the recording never
shows and the other way round; it is printed as JSON and written to `--out` when given.
"""

import collections
import gzip
import json
import sys

# Fields whose values form a closed set and are compared value by value.
ENUMS = {"effect", "reason", "what", "how", "dir", "status", "by", "forced", "pivot", "called_by", "weather", "type", "lose", "add", "item"}


def label(e):
    """The label of an event for the order comparison: its kind, refined by `what`, `effect` or `dir`."""
    k = e["k"]
    if k == "item":
        return "item:" + str(e.get("what"))
    if k in ("cause", "volatile", "volatile_end", "volatile_hit", "once", "blocked"):
        return k + ":" + str(e.get("effect"))
    if k == "hp":
        return "hp:" + str(e.get("dir"))
    return k


class Tally:
    """Counts of event shapes, enumerated values and following events over one side's streams."""

    def __init__(self):
        self.shapes = collections.Counter()
        self.values = collections.defaultdict(collections.Counter)
        self.next = collections.defaultdict(collections.Counter)
        self.events = 0

    def add_list(self, evs):
        """Counts one battle's events in order; a following event is counted within the battle only."""
        for i, e in enumerate(evs):
            self.events += 1
            k = e["k"]
            self.shapes[(k, tuple(sorted(x for x in e if x != "k")))] += 1
            for f, v in e.items():
                if f in ENUMS:
                    self.values[(k, f)][v if isinstance(v, str) else json.dumps(v)] += 1
            if i + 1 < len(evs):
                self.next[label(e)][label(evs[i + 1])] += 1


def recorded(path):
    """The tally of a gzip-compressed recorded stream."""
    t = Tally()
    with gzip.open(path, "rt", encoding="utf-8") as f:
        for line in f:
            d = json.loads(line)
            evs = []
            for m in d["messages"]:
                if m["from"] == "controller" and m["msg"].get("type") == "events":
                    evs.extend(m["msg"]["events"])
            t.add_list(evs)
    return t


def cg(paths):
    """The tally of the simulator's event files, each seat's record counted as one battle."""
    t = Tally()
    for p in paths:
        with open(p, encoding="utf-8") as f:
            for line in f:
                d = json.loads(line)
                for key in ("record0", "record1"):
                    evs = []
                    for m in d.get(key, []):
                        if m.get("type") == "events":
                            evs.extend(m["events"])
                    t.add_list(evs)
    return t


def main():
    """Reads both sides, builds the report of their differences, prints it and writes `--out`."""
    args = sys.argv[1:]
    out = None
    if "--out" in args:
        i = args.index("--out")
        out = args[i + 1]
        del args[i : i + 2]
    rec = recorded(args[0])
    ours = cg(args[1:])
    kinds_r = {k for k, _ in rec.shapes}
    kinds_c = {k for k, _ in ours.shapes}
    shapes_r = set(rec.shapes)
    shapes_c = set(ours.shapes)
    report = {"recorded_events": rec.events, "cg_events": ours.events, "kinds_cg_only": sorted(kinds_c - kinds_r), "kinds_recorded_only": sorted(kinds_r - kinds_c)}
    report["shapes_cg_only"] = sorted([[k, list(f), ours.shapes[(k, f)]] for k, f in shapes_c - shapes_r if k in kinds_r])
    report["shapes_recorded_only"] = sorted([[k, list(f), rec.shapes[(k, f)]] for k, f in shapes_r - shapes_c if k in kinds_c])
    vals = []
    for key in sorted(set(rec.values) | set(ours.values)):
        a, b = rec.values.get(key, {}), ours.values.get(key, {})
        only_c = sorted(set(b) - set(a))
        only_r = sorted(set(a) - set(b))
        if only_c or only_r:
            vals.append({"kind": key[0], "field": key[1], "cg_only": {v: b[v] for v in only_c}, "recorded_only": {v: a[v] for v in only_r}})
    report["values"] = vals
    # Event order: the most common next event after each label, listed where the two sides differ.
    order = []
    for lab in sorted(set(rec.next) & set(ours.next)):
        r1 = rec.next[lab].most_common(1)[0][0]
        c1 = ours.next[lab].most_common(1)[0][0]
        if r1 != c1:
            order.append({"label": lab, "recorded_next": rec.next[lab].most_common(3), "cg_next": ours.next[lab].most_common(3)})
    report["order_differences"] = order
    s = json.dumps(report, indent=1)
    print(s)
    if out:
        with open(out, "w", encoding="utf-8") as f:
            f.write(s)


if __name__ == "__main__":
    main()
