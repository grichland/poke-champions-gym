"""The production doubles live session on the guessed versions: the requests of recorded engine games (the set of
`test_doubles_versions`) fed as a controller sends them get a legal pair at every turn request."""

import importlib.util
import os
import sys
from collections import Counter

import champions_gym as cg
from champions_gym import doubles_live as dl

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import test_doubles_versions as tv  # noqa: E402


def replay_tool():
    p = os.path.join(tv.ROOT, "bench", "python", "doubles_live_replay.py")
    spec = importlib.util.spec_from_file_location("doubles_live_replay", p)
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


class Masks:
    """A seeded random player that keeps the mask it was handed and the pair it gave, by seq."""

    def __init__(self):
        self.inner = dl.RandomDoublesPlayer(seed=3)
        self.asked = {}

    def choose(self, request):
        out = self.inner.choose(request)
        self.asked[int(request.seq)] = (request.pair_mask.reshape(-1).copy(), int(out["pair"]))
        return out


def test_the_session_on_the_guessed_versions_answers_every_turn_with_a_legal_pair():
    recs, teams, ruleset = tv.the_set()
    tool = replay_tool()
    ctx = {"teams": teams, "strip": False, "seed": 1}
    tables = cg.doubles_tables()
    c = Counter()
    for gi, g in enumerate(recs[:3]):
        for u in tool.units_of(ctx, gi, g, Counter()):
            seat = u["seat"]
            tag = "g%d-s%d" % (gi, seat)
            player = Masks()
            s = dl.DoublesSession(ruleset=ruleset, player=player, seed=1, tables=tables)
            assert s.handle(tool.msg(tag, "battle_start", seat=seat, own_team=u["own_team"], opp_preview=u["opp"], picks=u["picks"][seat])) is None
            assert s.handle(tool.msg(tag, "preview_request"))["picks"] == u["picks"][seat]
            fed = u["first_switch"]
            for p in u["pts"]:
                upto = min(p["upto"], u["last"])
                if upto > fed:
                    s.handle(tool.msg(tag, "lines", lines=u["texts"][fed:upto]))
                    fed = upto
                seq = p["msg"]["seq"]
                r = s.handle(p["msg"])
                assert r is not None and r["seq"] == seq
                if p["msg"]["kind"] != "turn":
                    continue
                c["turn requests"] += 1
                assert dl.check_reply(r) == "orders", r
                assert "orders" in r and not r["notes"].get("last_resort"), r
                pair = r["notes"]["pair"]
                if seq in player.asked:
                    mask, given = player.asked[seq]
                    assert int(mask.sum()) >= 2
                    assert mask[pair] == 1 and pair == given
                    c["asked"] += 1
                else:
                    assert r["notes"].get("single"), r
                    c["single"] += 1
            assert not [a for a in s.anomalies if a["source"] in ("versions", "internal", "python")], s.anomalies
    assert c["turn requests"] >= 10 and c["asked"] >= 5, c
