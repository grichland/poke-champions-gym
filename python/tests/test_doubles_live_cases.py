"""Cases of the doubles live session from Python: no reference board in the live session, a refused
battle_start, the request's mask, mirror and four, a refused pair handed back, a failing hook, an error inside
handle, and pairs out of range. Battles and teams are made up."""

import numpy as np

import champions_gym as cg
from champions_gym import doubles_live as dl

from test_doubles_live import LEADS, PREVIEW, RULESET, TEAM, Recorder, msg, offer, on_test_board, pos, request, to_turn_one

INC = ["fakeout", "flareblitz", "throatchop", "partingshot"]
RIL = ["grassyglide", "fakeout", "woodhammer", "highhorsepower"]


def sources(s):
    return [a["source"] for a in s.anomalies]


def test_the_live_session_gives_a_turn_no_orders_without_a_board():
    p = Recorder()
    s = cg.DoublesSession(ruleset=RULESET, player=p)
    to_turn_one(s)
    r = s.handle(request("b-1", 1, offer=offer()))
    assert dl.check_reply(r) == "last_resort" and "orders" not in r
    assert sources(s) == ["versions"] and not p.requests
    # the stand-in boards are not arguments of the live class
    t = cg.DoublesSession(ruleset=RULESET, board="truth", truth={})
    assert t.ignored_options == ["board", "truth"]


def test_a_refused_battle_start_leaves_the_battle_held():
    p = Recorder()
    s = on_test_board(player=p)
    to_turn_one(s)
    bad = msg("b-1", "battle_start", seat=0, own_team=TEAM[::-1], opp_preview=PREVIEW, picks=[0, 1, 2, 5], client="x")
    assert dl.check_reply(s.handle(bad)) == "error"
    s.handle(request("b-1", 1, offer=offer()))
    assert p.requests[-1].own_team == TEAM

    seen = []

    class Picks:
        def picks(self, ctx):
            seen.append(ctx["own_team"])
            return [0, 1, 2, 5]

    s = cg.DoublesSession(ruleset=RULESET, picker=Picks())
    s.handle(msg("p-1", "battle_start", seat=0, own_team=TEAM, opp_preview=PREVIEW))
    assert dl.check_reply(s.handle(msg("p-1", "battle_start", seat=0, own_team=TEAM[::-1], opp_preview=PREVIEW, client="x"))) == "error"
    s.handle(msg("p-1", "preview_request"))
    assert seen == [TEAM]


def test_the_mask_is_left_by_right_as_the_core_gives_it():
    got = {}

    class Peek:
        def choose(self, request):
            got["mask"] = request.pair_mask.copy()
            got["core"] = np.frombuffer(s._core.open_request()[1], dtype=np.uint8).reshape(45, 45).copy()
            return {"pair": int(np.flatnonzero(request.pair_mask.reshape(-1))[0])}

    s = on_test_board(player=Peek())
    to_turn_one(s)
    # Rillaboom shows no choice: one right single, many left ones
    o = {"positions": [pos("incineroar", INC, ["sinistcha", "gengar"]), pos("rillaboom", locked=True)]}
    r = s.handle(request("b-1", 1, offer=o))
    assert dl.check_reply(r) == "orders"
    m = got["mask"]
    assert np.array_equal(m, got["core"])
    left, right = np.nonzero(m)
    assert len(set(right.tolist())) == 1 and len(set(left.tolist())) > 1
    assert not np.array_equal(m, m.T)
    assert r["notes"]["pair"] // 45 in set(left.tolist()) and r["notes"]["pair"] % 45 == int(right[0])


def test_a_mirrored_four_reaches_the_player_as_played():
    p = Recorder()
    s = on_test_board(player=p)
    tag = "m-1"
    assert s.handle(msg(tag, "battle_start", seat=0, own_team=TEAM, opp_preview=PREVIEW, picks=[1, 0, 5, 2])) is None
    assert s.handle(msg(tag, "preview_request"))["picks"] == [1, 0, 5, 2]
    leads = [LEADS[1].replace("p1b", "p1a"), LEADS[0].replace("p1a", "p1b")] + LEADS[2:]
    assert s.handle(msg(tag, "lines", lines=leads)) is None
    o = {"positions": [pos("rillaboom", RIL, ["sinistcha", "gengar"]), pos("incineroar", INC, ["sinistcha", "gengar"])]}
    r = s.handle(request(tag, 1, offer=o))
    assert dl.check_reply(r) == "orders" and not s.anomalies
    q = p.requests[-1]
    assert q.own_mirror is True and q.own_four == [1, 0, 5, 2]


def test_a_refused_pair_is_handed_back_to_the_player():
    class Once:
        def __init__(self):
            self.requests = []

        def choose(self, request):
            self.requests.append(request)
            return {"pair": int(np.flatnonzero(request.pair_mask.reshape(-1))[0])}

    p = Once()
    s = on_test_board(player=p)
    to_turn_one(s)
    r = s.handle(request("b-1", 1, offer=offer()))
    first = r["notes"]["pair"]
    assert p.requests[0].refused == []
    r2 = s.handle(request("b-1", 2, offer=offer(), refused={"orders": r["orders"]}))
    assert dl.check_reply(r2) == "orders" and r2["notes"]["pair"] != first
    q = p.requests[1]
    assert q.refused == [first] and q.pair_mask.reshape(-1)[first] == 0


def test_a_failing_hook_is_noted_not_raised():
    class Hooks(Recorder):
        def new_battle(self, tag, resend):
            raise ValueError("no")

        def status(self):
            raise KeyError("no")

    s = on_test_board(player=Hooks())
    to_turn_one(s)
    assert s.handle(request("b-1", 1, offer=offer()))["orders"]
    what = [a["what"] for a in s.anomalies if a["source"] == "python"]
    assert any("new_battle" in w for w in what) and any("status" in w for w in what)


class _Down(BaseException):
    """An error that is not an Exception (as a panic of the Rust core is)."""


class _Breaks:
    def __init__(self, core):
        self._core = core

    def handle(self, text):
        raise _Down()

    def __getattr__(self, name):
        return getattr(self._core, name)


def test_an_error_inside_handle_is_a_reply():
    s = on_test_board(player=Recorder())
    to_turn_one(s)
    s._core = _Breaks(s._core)
    assert s.handle(request("b-1", 1, offer=offer())) is None
    assert "internal" in sources(s)


def test_pairs_out_of_range_are_the_players_anomaly():
    class Big:
        def __init__(self, pair, ranking=None):
            self.out = {"pair": pair}
            if ranking is not None:
                self.out["ranking"] = ranking

        def choose(self, request):
            return self.out

    for pair in (2**70, -5, 1_000_000):
        s = on_test_board(player=Big(pair))
        to_turn_one(s)
        r = s.handle(request("b-1", 1, offer=offer()))
        assert dl.check_reply(r) == "orders" and r["notes"]["last_resort"] is True
        assert sources(s) == ["python"], s.anomalies
    # Fake Out and Grassy Glide at their a: 3 * 45 + 3
    s = on_test_board(player=Big(2**70, [2**70, -1, 138]))
    to_turn_one(s)
    r = s.handle(request("b-1", 1, offer=offer()))
    assert r["notes"]["pair"] == 138 and r["notes"].get("replaced") is True
    assert set(sources(s)) == {"python"} and "internal" not in sources(s)
