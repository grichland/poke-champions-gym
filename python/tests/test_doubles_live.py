"""The doubles live session from Python: the built-in player and its options, the request the player gets, what
it returns, hooks, cuts, the snapshot, process mode. Battles and teams are made up."""

import json
import os
import subprocess
import sys

import numpy as np
import pytest

import champions_gym as cg
from champions_gym import doubles_live as dl

RULESET = cg.DEFAULT_DOUBLES_RULESET


def _set(species, item, ability, moves, nature, points, stats, gender=None):
    keys = ("hp", "atk", "def", "spa", "spd", "spe")
    s = {"species": species, "item": item, "ability": ability, "moves": moves, "nature": nature, "points": dict(zip(keys, points)), "stats": dict(zip(keys, stats))}
    if gender:
        s["gender"] = gender
    return s


TEAM = [
    _set("incineroar", "sitrusberry", "intimidate", ["fakeout", "flareblitz", "throatchop", "partingshot"], "impish", [32, 0, 32, 0, 2, 0], [202, 135, 156, 90, 112, 80], "M"),
    _set("rillaboom", "miracleseed", "grassysurge", ["grassyglide", "fakeout", "woodhammer", "highhorsepower"], "adamant", [32, 32, 0, 0, 2, 0], [207, 194, 110, 72, 92, 105], "M"),
    _set("sinistcha", "kasibberry", "hospitality", ["matchagotcha", "lifedew", "ragepowder", "shadowball"], "bold", [29, 0, 14, 0, 23, 0], [175, 72, 154, 141, 123, 90]),
    _set("whimsicott", "focussash", "prankster", ["moonblast", "tailwind", "encore", "protect"], "timid", [2, 0, 0, 32, 0, 32], [137, 78, 105, 129, 95, 184], "M"),
    _set("kingambit", "lifeorb", "defiant", ["kowtowcleave", "suckerpunch", "swordsdance", "protect"], "adamant", [32, 32, 0, 0, 2, 0], [207, 205, 140, 72, 107, 70], "F"),
    _set("gengar", "gengarite", "cursedbody", ["protect", "perishsong", "shadowball", "sludgebomb"], "modest", [2, 0, 0, 32, 0, 32], [137, 76, 80, 200, 95, 162], "F"),
]
PREVIEW = ["garchomp", "ninetalesalola", "excadrill", "corviknight", "arcaninehisui", "glimmora"]
LEADS = [
    "|switch|p1a: Incineroar|Incineroar, L50, M|202/202",
    "|switch|p1b: Rillaboom|Rillaboom, L50, M|207/207",
    "|switch|p2a: Garchomp|Garchomp, L50, M|100/100",
    "|switch|p2b: Ninetales-Alola|Ninetales-Alola, L50, F|100/100",
    "|",
    "|turn|1",
]
INC = ["fakeout", "flareblitz", "throatchop", "partingshot"]
RIL = ["grassyglide", "fakeout", "woodhammer", "highhorsepower"]


def pos(mon, moves=(), switches=(), mega=False, locked=False, passes=False):
    return {"mon": mon, "moves": list(moves), "switches": list(switches), "mega": mega, "locked": locked, "pass": passes}


def offer():
    return {"positions": [pos("incineroar", INC, ["sinistcha", "gengar"]), pos("rillaboom", RIL, ["sinistcha", "gengar"])]}


def msg(tag, typ, **kw):
    m = {"v": "0.1", "battle": tag, "type": typ}
    m.update(kw)
    return m


def to_turn_one(s, tag="b-1", picks=(0, 1, 2, 5)):
    assert s.handle(msg(tag, "battle_start", seat=0, own_team=TEAM, opp_preview=PREVIEW, picks=list(picks))) is None
    r = s.handle(msg(tag, "preview_request", deadline_ms=45000))
    assert dl.check_reply(r) == "picks" and r["picks"] == list(picks)
    assert s.handle(msg(tag, "lines", lines=LEADS)) is None


def request(tag, seq, **kw):
    return msg(tag, "decision_request", seq=seq, kind=kw.pop("kind", "turn"), when=kw.pop("when", "turn_start"), **kw)


def on_test_board(**kw):
    """A session on the offer-only test board (the live session has no reference board yet)."""
    return dl._BoardSession(board="test_offer", ruleset=RULESET, **kw)


class Recorder:
    """A player that keeps what it was given and answers a fixed choice."""

    def __init__(self, choice=None, notes=None):
        self.choice = choice
        self.notes = notes
        self.requests = []
        self.hooks = []

    def choose(self, request):
        self.requests.append(request)
        legal = [int(p) for p in np.flatnonzero(request.pair_mask.reshape(-1))]
        out = {"pair": legal[-1] if self.choice is None else self.choice, "ranking": legal[::-1]}
        if self.notes is not None:
            out["notes"] = self.notes
        return out

    def new_battle(self, tag, resend):
        self.hooks.append(("new_battle", tag, resend))

    def battle_end(self, result):
        self.hooks.append(("battle_end", result))

    def observe(self, request, pair, how):
        self.hooks.append(("observe", how))

    def status(self):
        return {"calls": len(self.requests)}


def test_the_contract_and_the_built_in_names():
    spec = cg.doubles_live_spec()
    assert spec["contract"] == "0.1"
    assert len(spec["hash"]) == 16
    assert cg.builtin_doubles_players() == ["random"]
    with pytest.raises(TypeError):
        cg.DoublesSession()
    for bad in ("tower", "random@order=last", "random@probe=2", "random@x"):
        with pytest.raises(ValueError):
            cg.DoublesSession(ruleset=RULESET, player=bad)
    with pytest.raises(ValueError):
        cg.DoublesSession(ruleset=RULESET, picker="nobody")
    s = cg.DoublesSession(ruleset=RULESET, colour="blue")
    assert s.ignored_options == ["colour"]


def test_the_player_gets_the_request_and_its_answer_is_written():
    p = Recorder(notes={"value": 0.5})
    s = on_test_board(player=p, seed=3)
    to_turn_one(s)
    r = s.handle(request("b-1", 1, offer=offer(), deadline_ms=12000))
    assert dl.check_reply(r) == "orders"
    q = p.requests[-1]
    assert (q.seq, q.kind, q.when, q.turn, q.seat, q.battle) == (1, 1, "turn_start", 1, 0, "b-1")
    assert q.pair_mask.shape == (45, 45) and q.pair_mask.dtype == np.uint8
    assert int(q.pair_mask.sum()) == 98
    assert q.mask_source == "offer" and q.own_four == [0, 1, 2, 5] and not q.own_mirror
    assert q.own_team == TEAM and q.deadline_ms == 12000 and q.decision == 1 and q.seed == 3
    assert q.elapsed_ms() >= 0
    legal = np.flatnonzero(q.pair_mask.reshape(-1))
    assert r["notes"]["pair"] == int(legal[-1])
    assert r["notes"]["model"] == {"value": 0.5}
    assert r["notes"]["player"] == "Recorder"
    # the same seq again: the same reply, the player not asked
    n = len(p.requests)
    again = s.handle(request("b-1", 1, offer=offer()))
    assert again["orders"] == r["orders"] and again["notes"]["repeated"] is True
    assert len(p.requests) == n
    # a refusal: the next of the player's ranking, the player not asked
    refused = {"orders": r["orders"], "position": 1}
    r2 = s.handle(request("b-1", 2, refused=refused))
    p2 = r2["notes"]["pair"]
    assert p2 in set(int(x) for x in legal) and p2 % 45 != int(legal[-1]) % 45
    assert r2["notes"]["refusals"] == 1
    assert len(p.requests) == n
    st = s.handle({"v": "0.1", "type": "status"})
    assert dl.check_reply(st) == "status"
    assert st["status"]["player_status"] is None or isinstance(st["status"]["player_status"], dict)
    s.handle(msg("b-1", "battle_end", result="loss"))
    assert s.ended
    assert ("battle_end", "loss") in p.hooks and p.hooks[0] == ("new_battle", "b-1", False)
    assert ("observe", "given") in p.hooks and ("observe", "repeated") in p.hooks
    assert s.status()["reader"]["result"] == "p2"


def test_the_built_in_random_and_its_options():
    def first(player):
        s = on_test_board(player=player, seed=5)
        to_turn_one(s)
        return s.handle(request("b-1", 1, offer=offer()))

    a = first("random")
    assert dl.check_reply(a) == "orders"
    assert a == first("random")
    f = first("random@order=first")
    rec = Recorder()
    first(rec)
    legal = [int(x) for x in np.flatnonzero(rec.requests[0].pair_mask.reshape(-1))]
    assert f["notes"]["pair"] == legal[0]
    assert a["notes"]["pair"] in legal
    # probe builds the request's versions, then answers as random
    p = first("random@probe=1")
    assert dl.check_reply(p) == "orders" and p["notes"]["pair"] == a["notes"]["pair"]
    assert not p["notes"].get("last_resort")


def test_a_player_that_fails_falls_to_a_last_resort():
    class Broken:
        def choose(self, request):
            raise RuntimeError("no")

    class Wrong:
        def choose(self, request):
            return [1, 2]

    for player in (Broken(), Wrong()):
        s = on_test_board(player=player)
        to_turn_one(s)
        r = s.handle(request("b-1", 1, offer=offer()))
        assert dl.check_reply(r) == "orders"
        assert r["notes"]["last_resort"] is True
        assert [a["source"] for a in s.anomalies] == ["python"]
    # a numpy integer is a pair
    class Numpy:
        def choose(self, request):
            return {"pair": np.int64(np.flatnonzero(request.pair_mask.reshape(-1))[0])}

    s = on_test_board(player=Numpy())
    to_turn_one(s)
    r = s.handle(request("b-1", 1, offer=offer()))
    assert "last_resort" not in r["notes"] and not s.anomalies


def test_the_snapshot_is_published_before_the_player_is_called():
    seen = {}

    class Peek:
        def __init__(self):
            self.s = None

        def choose(self, request):
            seen["open"] = self.s.open_request()
            seen["status"] = self.s.status()
            return {"pair": int(np.flatnonzero(request.pair_mask.reshape(-1))[0])}

    p = Peek()
    s = on_test_board(player=p)
    p.s = s
    to_turn_one(s)
    s.handle(request("b-1", 1, offer=offer()))
    assert seen["open"] is not None and seen["open"].seq == 1
    assert seen["status"]["battle"] == "b-1" and seen["status"]["held"] is True
    assert s.open_request() is None


def test_a_cut_battle_gets_no_orders():
    s = cg.DoublesSession(ruleset=RULESET)
    preview = list(PREVIEW)
    preview[1] = "zoroark"
    s.handle(msg("c-1", "battle_start", seat=0, own_team=TEAM, opp_preview=preview))
    r = s.handle(msg("c-1", "preview_request"))
    assert dl.check_reply(r) == "cut" and "picks" not in r
    r = s.handle(request("c-1", 1, offer=offer()))
    assert dl.check_reply(r) == "cut" and "orders" not in r
    assert s.status()["cut"]["why"] == "refused:illusion"


def test_errors_are_replies_and_lines_are_copies():
    s = cg.DoublesSession(ruleset=RULESET)
    assert dl.check_reply(s.handle("{not json")) == "error"
    assert dl.check_reply(s.handle(b'{"v":"0.1","type":"lines","battle":"x","lines":[]}')) == "error"
    assert dl.check_reply(s.handle(object())) == "error"
    to_turn_one(s)
    lines = s.lines()
    assert lines[0].startswith("|poke|p1|Incineroar") and lines[-1] == "|turn|1"
    lines.append("x")
    assert s.lines()[-1] == "|turn|1"


def test_the_picker_object_and_the_random_picker():
    class Picks:
        def picks(self, ctx):
            assert ctx["opp_preview"] == PREVIEW and len(ctx["own_team"]) == 6
            return [5, 3, 1, 0]

    s = cg.DoublesSession(ruleset=RULESET, picker=Picks())
    s.handle(msg("p-1", "battle_start", seat=0, own_team=TEAM, opp_preview=PREVIEW))
    r = s.handle(msg("p-1", "preview_request"))
    assert r["picks"] == [3, 5, 0, 1] and r["notes"]["given"] is False
    a = cg.DoublesSession(ruleset=RULESET, seed=9)
    a.handle(msg("p-1", "battle_start", seat=0, own_team=TEAM, opp_preview=PREVIEW))
    b = cg.DoublesSession(ruleset=RULESET, seed=9)
    b.handle(msg("p-1", "battle_start", seat=0, own_team=TEAM, opp_preview=PREVIEW))
    assert a.handle(msg("p-1", "preview_request")) == b.handle(msg("p-1", "preview_request"))


def test_request_points_of_a_made_up_game():
    lines = [
        "|poke|p1|Incineroar, L50, M|",
        "|poke|p1|Rillaboom, L50, M|",
        "|poke|p1|Sinistcha, L50|",
        "|poke|p1|Whimsicott, L50, M|",
        "|poke|p1|Kingambit, L50, F|",
        "|poke|p1|Gengar, L50, F|",
        "|poke|p2|Garchomp, L50, M|",
        "|poke|p2|Ninetales-Alola, L50, F|",
        "|poke|p2|Excadrill, L50, M|",
        "|poke|p2|Corviknight, L50, M|",
        "|poke|p2|Arcanine-Hisui, L50, M|",
        "|poke|p2|Glimmora, L50, F|",
        "|teampreview|4",
        "|start",
    ] + LEADS + [
        "|",
        "|move|p1a: Incineroar|Fake Out|p2a: Garchomp",
        "|-damage|p2a: Garchomp|88/100",
        "|cant|p2a: Garchomp|flinch",
        "|move|p1b: Rillaboom|Wood Hammer|p2b: Ninetales-Alola",
        "|-damage|p2b: Ninetales-Alola|0 fnt",
        "|faint|p2b: Ninetales-Alola",
        "|",
        "|upkeep",
        "|",
        "|switch|p2b: Excadrill|Excadrill, L50, M|100/100",
        "|turn|2",
        "|",
        "|win|p1",
    ]
    pts = dl.request_points(lines, 0)
    assert [p["kind"] for p in pts] == ["turn", "turn"]
    assert pts[0]["turn"] == 1 and pts[0]["when"] == "turn_start" and pts[0]["asked"] is True
    theirs = dl.request_points(lines, 1)
    assert [p["when"] for p in theirs] == ["turn_start", "end_of_turn", "turn_start"]
    four = dl.played_picks(lines)
    assert all(len(f) == 4 and len(set(f)) == 4 and all(0 <= x < 6 for x in f) for f in four)
    assert four[0][:2] == [0, 1] and four[1][:3] == [0, 1, 2]
    with pytest.raises(RuntimeError):
        dl.played_picks(["|switch|p1a"])


def test_the_record_and_the_process_mode(tmp_path):
    s = cg.DoublesSession(ruleset=RULESET, log_dir=str(tmp_path))
    to_turn_one(s, "rec-1")
    s.handle(request("rec-1", 1, offer=offer()))
    s.handle(msg("rec-1", "battle_end", result="win"))
    text = (tmp_path / "rec-1.jsonl").read_text(encoding="utf-8").splitlines()
    assert len(text) >= 5 and all(json.loads(t) is not None for t in text)

    msgs = [
        msg("pm-1", "battle_start", seat=0, own_team=TEAM, opp_preview=PREVIEW, picks=[0, 1, 2, 5]),
        msg("pm-1", "preview_request"),
        msg("pm-1", "lines", lines=LEADS),
        request("pm-1", 1, offer=offer()),
    ]
    env = dict(os.environ)
    env["PYTHONPATH"] = os.pathsep.join([os.path.dirname(os.path.dirname(cg.__file__))] + ([env["PYTHONPATH"]] if env.get("PYTHONPATH") else []))
    p = subprocess.run(
        [sys.executable, "-m", "champions_gym.doubles_live", "--ruleset", RULESET, "--seed", "2"],
        input="\n".join(json.dumps(m) for m in msgs) + "\n\n",
        capture_output=True,
        text=True,
        encoding="utf-8",
        env=env,
        timeout=120,
    )
    assert p.returncode == 0, p.stderr
    out = [json.loads(x) for x in p.stdout.splitlines()]
    assert len(out) == len(msgs) + 1
    assert out[0] is None and out[2] is None
    # no reference board in this build: the turn gets no orders
    assert dl.check_reply(out[1]) == "picks" and dl.check_reply(out[3]) == "last_resort" and "orders" not in out[3]
    assert dl.check_reply(out[4]) == "error"
    assert "RuntimeWarning" not in p.stderr


def test_a_replayed_request_answered_with_no_orders_carries_the_counts():
    s = cg.DoublesSession(ruleset=RULESET, seed=5)
    tag = "b-rp"
    assert s.handle(msg(tag, "battle_start", seat=0, own_team=TEAM, opp_preview=PREVIEW, picks=[0, 1, 2, 5])) is None
    s.handle(msg(tag, "preview_request"))
    assert s.handle(msg(tag, "lines", lines=["|gametype|doubles"] + LEADS)) is None
    r = s.handle(request(tag, 1, replay=True, offer=offer()))
    assert dl.check_reply(r) == "replayed"
    assert "orders" not in r and r["replayed"] is True
    assert r["notes"]["replayed"] is True and r["notes"]["header_lines"] == 1
