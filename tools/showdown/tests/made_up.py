"""Made-up Showdown replays for the tests: invented players, nicknames, chat and ids (marker strings)."""

import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
TOOLS = HERE.parent
sys.path.insert(0, str(TOOLS))
from common import ROOT, to_id  # noqa: E402

P1, P2 = "ZZPLAYERONE", "ZZPLAYERTWO"
NICK = "ZZNICKONE"
CHAT = "ZZCHATMARKER"
SERIES_NO = "5555555555"
FORMAT = "gen9testdoubles"
MARKERS = (P1, P2, NICK, CHAT, SERIES_NO, "ZZSPECTATOR", "7777777")


def doubles_ruleset() -> str:
    """The first doubles ruleset shipped under data/rulesets (tests name no regulation)."""
    for p in sorted((ROOT / "data" / "rulesets").glob("*.json")):
        if json.loads(p.read_text(encoding="utf-8")).get("game_type") == "doubles":
            return p.stem
    raise RuntimeError("no doubles ruleset")


def pool_teams():
    """Teams of the shipped doubles pool, as plain sets."""
    text = (ROOT / "python" / "champions_gym" / "data" / "teams_doubles.json").read_text(encoding="utf-8")
    out = []
    for t in json.loads(text):
        team = t["team"] if isinstance(t, dict) else t
        if all(to_id(s["ability"]) != "illusion" for s in team):
            out.append(team)
    return out


def packed(team) -> str:
    """A packed team as an open team sheet shows it (no nickname, no stat points)."""
    mons = []
    for s in team:
        mons.append("|".join([s["species"], "", s["item"].replace(" ", ""), s["ability"].replace(" ", ""),
                              ",".join(m.replace(" ", "") for m in s["moves"]), s["nature"], "",
                              s.get("gender", ""), "", "", "50", ""]))
    return "]".join(mons)


def details(s) -> str:
    g = s.get("gender", "")
    return s["species"] + ", L50" + (", " + g if g in ("M", "F") else "")


def game_lines(t1, t2, *, nick=NICK, winner=P1, extra_turn=(), forfeit=True, bestof=None, start=True,
               gametype="doubles", sheets=(True, True), end_lines=None):
    """A short started game: p1 leads t1[0] (nicknamed) and t1[1], p2 leads t2[0] and t2[1]."""
    a1, b1, a2, b2 = t1[0], t1[1], t2[0], t2[1]
    n1 = nick or a1["species"]
    lines = ["|j|☆" + P1, "|j|ZZSPECTATOR", "|t:|1700000000", "|gametype|" + gametype,
             "|player|p1|%s|102|1234" % P1, "|player|p2|%s|2|" % P2, "|gen|9", "|tier|[Gen 9] Test Doubles",
             "|rule|Species Clause: Limit one of each Pokémon"]
    if bestof:
        lines.append('|uhtml|bestof|<h2><strong>Game %d</strong> of <a href="/game-bestof3-%s-%s">a best-of-3</a></h2>'
                     % (bestof, FORMAT, SERIES_NO))
    lines.append("|clearpoke")
    for side, t in (("p1", t1), ("p2", t2)):
        lines += ["|poke|%s|%s|" % (side, details(s)) for s in t]
    lines.append("|teampreview|4")
    for side, t, show in (("p1", t1, sheets[0]), ("p2", t2, sheets[1])):
        if show:
            lines.append("|showteam|%s|%s" % (side, packed(t)))
    lines += ["|inactive|%s has 60 seconds left." % P2, "||%s is ready" % P1, "|", "|t:|1700000010",
              "|teamsize|p1|4", "|teamsize|p2|4"]
    if start:
        lines += ["|start",
                  "|switch|p1a: %s|%s|100/100" % (n1, details(a1)),
                  "|switch|p1b: %s|%s|100/100" % (b1["species"], details(b1)),
                  "|switch|p2a: %s|%s|100/100" % (a2["species"], details(a2)),
                  "|switch|p2b: %s|%s|100/100" % (b2["species"], details(b2)),
                  "|turn|1", "|c|%s|%s hello" % (P1, CHAT), "|", "|t:|1700000020",
                  "|move|p1a: %s|%s|p2a: %s" % (n1, a1["moves"][0], a2["species"]),
                  "|-damage|p2a: %s|61/100" % a2["species"],
                  "|move|p2b: %s|%s|p1a: %s" % (b2["species"], b2["moves"][0], n1),
                  "|-damage|p1a: %s|50/100y|[from] Leech Seed|[of] p2b: %s" % (n1, b2["species"]),
                  "|-sidestart|p2: %s|move: Tailwind" % P2,
                  "|-hint|%s is fast" % n1]
        lines += list(extra_turn)
        lines += ["|", "|upkeep", "|turn|2"]
    if end_lines is not None:
        lines += end_lines
    else:
        if forfeit:
            lines += ["|", "|-message|%s forfeited." % (P2 if winner == P1 else P1)]
        lines += ["|", "|win|" + winner,
                  "|raw|%s's rating: 1234 &rarr; <strong>1250</strong><br />(+16 for winning)" % winner,
                  "|l|" + P2, "|player|p2|"]
    return lines


def replay(lines, number: int, formatid=FORMAT) -> dict:
    rid = "%s-77777770%02d" % (formatid, number)
    return {"id": rid, "format": "[Gen 9] Test Doubles", "formatid": formatid, "log": "\n".join(lines),
            "players": [P1, P2], "private": 0, "password": None, "rating": 1234, "uploadtime": 1700000000 + number,
            "views": "1"}


def write_replays(folder: Path, replays):
    folder.mkdir(parents=True, exist_ok=True)
    for r in replays:
        (folder / (r["id"] + ".json")).write_text(json.dumps(r), encoding="utf-8")
