"""Raw Showdown doubles replays to a clean set: battle lines with no names in them, teams from the sheets.

usage: python tools/showdown/clean.py --raw DIR [DIR ...] --usage chaos.json [...] --ruleset NAME --out SET_DIR

Reads every replay JSON under the raw folders. A game is left out for the first reason that applies (LEFT_OUT,
in order). A kept game keeps only the KEPT kinds of line; every Pokemon ident and the name after `[wisher]` is
rewritten with its roster member's species as on the team, side idents become `p1: p1`, `win` and the three
known `-message` forms name `p1` or `p2`; nothing else changes. A game is not cleanable when it holds a `-kind`
the cleaner does not know, or a kept field part that is not an ident, a number, an hp, an engine name or a known
battle word (free text).

Writes into SET_DIR (outside every git work tree, or ignored there):
  games.jsonl.gz  one record per game, in the order of the SHA-256 of (lines, teams); a game's index is its episode
  teams.json      the team list (pool layout), numbered by team hash
  manifest.json   versions, options, the usage files' hashes, the ruleset and counts; no replay, player or time
and beside each raw folder only, <raw>/clean-private/<set name>.json: episode -> raw file, for debugging.

Privacy checks run before anything is written: every ident-shaped or `[wisher]` field of a kept line holds a
roster species or p1/p2 and every value of the team list comes from the engine's tables; no kept line and none
of the game's two teams holds a player's name or nickname of that game of 4 letters or more (that is not a
species, move, item or ability name) as a whole word outside the parts that are wholly a fixed word of the game
(a line's kind, a known tag, a roster species, an engine name or battle word, a team's keys and table values),
nor anywhere the replay's id or its number; the manifest holds none
of the names of any kept game and the manifest and team list none of their ids or numbers. Any hit stops the
run. An unreadable raw file is counted, never named; any other error is shown without its message.
Standard library only.
"""

import argparse
import gzip
import io
import json
import re
import sys
from collections import Counter, defaultdict
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from common import require_private_dir, run_guarded, sha256_bytes, sha256_file, to_id  # noqa: E402
import sheets as sh  # noqa: E402

TOOL_VERSION = 1
HELD_OUT_RULE = {"name": "team groups by smallest game hash, held while the share stays at or under the cap",
                 "version": 2, "max_share": "1/10"}

# Reasons a game is left out, in the order they are tried.
R_NOT_DOUBLES = "not doubles"
R_NO_SHEETS = "no team sheets"
R_NOT_STARTED = "never started"
R_NAME = sh.R_NAME
R_ILLUSION = "an Illusion user"
R_ALLY_SWITCH = "Ally Switch used"
R_INEXPRESSIBLE = "a move the actions cannot express"
R_RULESET = sh.R_RULESET
R_NOT_CLEANABLE = "not cleanable"
R_NOT_REPLAY = "not a replay file"
R_UNREADABLE = "an unreadable file"
LEFT_OUT = (R_UNREADABLE, R_NOT_REPLAY, R_NOT_DOUBLES, R_NO_SHEETS, R_NOT_STARTED, R_NAME, R_ILLUSION,
            R_ALLY_SWITCH, R_INEXPRESSIBLE, R_RULESET, R_NOT_CLEANABLE)

# Battle kinds of the C3 spec section 9.1 plus -fieldactivate (showteam is read for the teams and not kept).
BATTLE_KINDS = {
    "switch", "drag", "replace", "detailschange", "-formechange", "-mega", "swap", "move", "cant", "faint",
    "-damage", "-heal", "-sethp", "-status", "-curestatus", "-cureteam", "-boost", "-unboost", "-setboost",
    "-swapboost", "-invertboost", "-clearboost", "-clearallboost", "-clearnegativeboost", "-copyboost", "-start",
    "-end", "-activate", "-singleturn", "-singlemove", "-prepare", "-mustrecharge", "-hitcount", "-item",
    "-enditem", "-ability", "-endability", "-transform", "-weather", "-fieldstart", "-fieldend", "-sidestart",
    "-sideend", "-swapsideconditions", "-crit", "-supereffective", "-resisted", "-immune", "-miss", "-fail",
    "-block", "-notarget", "-ohko", "-zpower", "-zbroken", "-fieldactivate", "turn", "upkeep", "start", "poke",
    "clearpoke",
}
HEADER_KINDS = {"gametype", "gen", "tier", "rule", "clearpoke", "poke", "teampreview", "teamsize", "start", "turn",
                "upkeep", "", "win", "tie", "-message"}
KEPT = BATTLE_KINDS | HEADER_KINDS
DROPPED = {"t:", "inactive", "inactiveoff", "j", "l", "n", "c", "raw", "html", "uhtml", "rated", "badge", "player",
           "showteam", "-hint", "-anim"}
# kinds whose first argument names a Pokemon
SUBJECT_KINDS = {
    "switch", "drag", "replace", "detailschange", "-formechange", "-mega", "swap", "move", "cant", "faint",
    "-damage", "-heal", "-sethp", "-status", "-curestatus", "-cureteam", "-boost", "-unboost", "-setboost",
    "-swapboost", "-invertboost", "-clearboost", "-clearnegativeboost", "-copyboost", "-start", "-end",
    "-singleturn", "-singlemove", "-prepare", "-mustrecharge", "-hitcount", "-item", "-enditem", "-ability",
    "-endability", "-transform", "-crit", "-supereffective", "-resisted", "-immune", "-miss", "-fail", "-block",
    "-notarget", "-zpower", "-zbroken",
}
SIDE_KINDS = {"-sidestart", "-sideend", "-swapsideconditions"}
INTRO_KINDS = {"switch", "drag", "replace"}
ACTION_KINDS = {"move", "switch", "drag", "cant"}
# tags whose text names no one
KNOWN_TAGS = {"from", "of", "spread", "still", "miss", "notarget", "zeffect", "anim", "silent", "upkeep", "eat",
              "weaken", "damage", "fatigue", "msg", "partiallytrapped", "premajor", "consumed", "identify", "block",
              "heavy", "weak", "prepare", "number", "interrupt", "zmove"}
INEXPRESSIBLE_KINDS = {"-zpower"}
# a tag whose text is a Pokemon's name on the side of the line's subject
NAME_TAGS = {"wisher"}
# header kinds whose text the server writes (format and rule texts), not checked word by word
SERVER_TEXT_KINDS = {"tier", "rule"}

# words a kept field may hold besides the engine's names: types, statuses, stats and battle keywords
TYPES = {"normal", "fire", "water", "electric", "grass", "ice", "fighting", "poison", "ground", "flying", "psychic",
         "bug", "rock", "ghost", "dragon", "dark", "steel", "fairy", "stellar"}
STATUSES = {"brn", "par", "slp", "frz", "psn", "tox", "fnt"}
STATS = {"hp", "atk", "def", "spa", "spd", "spe", "accuracy", "evasion", "attack", "defense", "specialattack",
         "specialdefense", "speed", "spatk", "spdef"}
KEYWORDS = {"doubles", "m", "f", "shiny", "silent", "still", "partiallytrapped", "recoil", "drain", "confusion",
            "typechange", "typeadd", "trapped", "lockedmove", "flinch", "recharge", "nopp", "mustrecharge", "boost",
            "unboost", "heal", "none", "snow", "hail", "substitute", "dynamax", "focuspunch", "illusion",
            "pokemonmimikyubusted", "healblock", "ficklebeamallout"}
KEYWORD_RE = re.compile(r"^((perish|stockpile|fallen)\d|(protosynthesis|quarkdrive)(atk|def|spa|spd|spe))$")
FIELD_PREFIXES = {"move", "ability", "item", "pokemon"}
# numbers, and hp as Showdown writes it: "50/100", "50/100y" (hp bar colour), "0 fnt", "20/100 brn"
NUMBER_RE = re.compile(r"^-?\d+(/\d+[gyr]?)?( [a-z]+)?$")
SPREAD_RE = re.compile(r"^p[12][a-d]?(,p[12][a-d]?)*$")
LEVEL_RE = re.compile(r"^L\d+$")

IDENT_RE = re.compile(r"^(p[12])([a-d]?): (.*)$")
SIDE_IDENT_RE = re.compile(r"^(p[12]): (.*)$")
IDENT_INSIDE_RE = re.compile(r"\bp[12][a-d]?: ")
TAG_RE = re.compile(r"^\[([a-z]+)\]")
MESSAGE_RE = re.compile(r"p[12] (forfeited\.|forfeited the series\.|lost due to inactivity\.)")
MESSAGES = ((re.compile(r"^(.+) forfeited the series\.$"), "forfeited the series.", 1),
            (re.compile(r"^(.+) forfeited\.$"), "forfeited.", 1),
            (re.compile(r"^(.+) lost due to inactivity\.$"), "lost due to inactivity.", 2))
GAME_RE = re.compile(r"<strong>Game (\d+)</strong>")
SERIES_RE = re.compile(r'href="([^"]*bestof[^"]*)"')


class NotCleanable(Exception):
    """args[0] is the cause."""


def split(line: str):
    f = line.split("|")
    return f[1], f[2:]


def side_of_name(name: str, players: dict):
    """p1 or p2 whose latest player name has the same Showdown id as name, else None."""
    n = to_id(name)
    hits = [s for s, v in players.items() if v and to_id(v) == n]
    return hits[0] if len(hits) == 1 else None


class Roster:
    """Ties a side's nicknames to its roster members by the species of the line that brings each in."""

    def __init__(self, species_table: dict, team):
        self.table = species_table
        self.names = [s["species"] for s in team]
        self.ids = [to_id(x) for x in self.names]
        self.nick = {}

    def base(self, sid):
        return self.table.get(sid, {}).get("baseSpecies")

    def member(self, details: str) -> int:
        sid = to_id(details.split(",")[0])
        if sid in self.ids:
            return self.ids.index(sid)
        b = self.base(sid)
        hits = [i for i, x in enumerate(self.ids) if b and self.base(x) == b]
        if len(hits) != 1:
            raise NotCleanable("switch-in species not on the roster")
        return hits[0]

    def bind(self, nick: str, details: str):
        i = self.member(details)
        if self.nick.get(nick, i) != i:
            raise NotCleanable("one name for two roster members")
        self.nick[nick] = i

    def species(self, nick: str) -> str:
        if nick not in self.nick:
            raise NotCleanable("ident not tied to a roster member")
        return self.names[self.nick[nick]]


def clean_field(field: str, rosters: dict, side=None) -> str:
    """A field with its Pokemon ident (plain or after `[of] `) or the name after a name tag (on the subject's
    side) rewritten; other fields unchanged."""
    t = TAG_RE.match(field)
    if t and t.group(1) in NAME_TAGS:
        if side is None or not field.startswith("[%s] " % t.group(1)):
            raise NotCleanable("[%s] without a subject" % t.group(1))
        return "[%s] %s" % (t.group(1), rosters[side].species(field[t.end() + 1:]))
    prefix, body = ("[of] ", field[5:]) if field.startswith("[of] ") else ("", field)
    m = IDENT_RE.match(body)
    if m:
        return prefix + "%s%s: %s" % (m.group(1), m.group(2), rosters[m.group(1)].species(m.group(3)))
    if prefix:
        raise NotCleanable("[of] without an ident")
    if IDENT_INSIDE_RE.search(field):
        raise NotCleanable("ident inside a field")
    t = TAG_RE.match(field)
    if t and t.group(1) not in KNOWN_TAGS:
        raise NotCleanable("unknown tag")
    return field


def clean_lines(lines, rosters: dict, players: dict, dropped: Counter):
    """The kept lines of a game, rewritten; raises NotCleanable."""
    out = []
    for line in lines:
        if not line.startswith("|"):
            dropped["(not a | line)"] += 1
            continue
        kind, args = split(line)
        if kind == "":
            if line == "|":
                out.append(line)
            else:
                dropped["(| with text)"] += 1
            continue
        if kind not in KEPT:
            if re.fullmatch(r"-[a-z]+", kind) and kind not in DROPPED:
                raise NotCleanable("a battle kind the cleaner does not know")
            dropped[kind if kind in DROPPED else "(other)"] += 1
            continue
        if kind == "-message":
            text = "|".join(args)
            for rx, tail, _ in MESSAGES:
                m = rx.match(text)
                if m:
                    side = side_of_name(m.group(1), players)
                    if side is None:
                        raise NotCleanable("-message names neither player")
                    out.append("|-message|%s %s" % (side, tail))
                    break
            else:
                dropped["-message (other)"] += 1
            continue
        if kind == "win":
            side = side_of_name("|".join(args), players)
            if side is None:
                raise NotCleanable("win names neither player")
            out.append("|win|" + side)
            continue
        if kind in SUBJECT_KINDS and not (args and IDENT_RE.match(args[0])):
            raise NotCleanable("%s without a Pokemon ident" % kind)
        if kind in INTRO_KINDS:
            if len(args) < 2:
                raise NotCleanable("%s without details" % kind)
            m = IDENT_RE.match(args[0])
            rosters[m.group(1)].bind(m.group(3), args[1])
        new = list(args)
        start = 0
        if kind in SIDE_KINDS and args and args[0]:
            m = SIDE_IDENT_RE.match(args[0])
            if not m:
                raise NotCleanable("%s without a side ident" % kind)
            new[0] = "%s: %s" % (m.group(1), m.group(1))
            start = 1
        subject = IDENT_RE.match(args[0]).group(1) if kind in SUBJECT_KINDS else None
        for i in range(start, len(new)):
            new[i] = clean_field(new[i], rosters, subject)
        out.append("|".join(["", kind] + new))
    return out


def check_structure(lines, rosters: dict) -> int:
    """Kept lines whose ident-shaped or name-tag fields hold something other than a roster species or p1/p2."""
    bad = 0
    for line in lines:
        kind, args = split(line)
        if kind == "win":
            bad += args not in (["p1"], ["p2"])
            continue
        if kind == "-message":
            bad += not MESSAGE_RE.fullmatch("|".join(args))
            continue
        subject = IDENT_RE.match(args[0]) if kind in SUBJECT_KINDS and args else None
        for i, field in enumerate(args):
            t = TAG_RE.match(field)
            if t and t.group(1) in NAME_TAGS:
                bad += not (subject and field[t.end():].strip() in rosters[subject.group(1)].names)
                continue
            body = field[5:] if field.startswith("[of] ") else field
            m = IDENT_RE.match(body)
            if not m:
                bad += bool(IDENT_INSIDE_RE.search(field))
                continue
            side, name = m.group(1), m.group(3)
            if kind in SIDE_KINDS and i == 0:
                bad += name != side
            else:
                bad += name not in rosters[side].names
    return bad


def allowed_words(sheets: sh.Sheets) -> set:
    """Ids a kept field may hold: the engine's names, natures, types, statuses, stats and keywords."""
    return (sheets.vocabulary_ids() | {to_id(x) for x in sheets.names.natures} | TYPES | STATUSES | STATS
            | KEYWORDS)


def known_word(part: str, allowed: set) -> bool:
    """A table name, type, status, stat, keyword or level, also several joined by `/`."""
    m = re.match(r"^([a-z]+): (.*)$", part)
    if m and m.group(1) in FIELD_PREFIXES:
        part = m.group(2)
    return all(x == "???" or to_id(x) in allowed or KEYWORD_RE.match(to_id(x)) or LEVEL_RE.match(x)
               for x in part.split("/")) and part != ""


def unknown_parts(line: str, allowed: set) -> list:
    """Parts of a cleaned line that are not an ident, a number, an hp, a table name or a known word."""
    kind, args = split(line)
    if kind in SERVER_TEXT_KINDS or kind in ("win", "-message"):
        return []
    out = []
    for field in args:
        t = TAG_RE.match(field)
        body = field[t.end():].strip() if t else field
        if not body or IDENT_RE.match(body) or NUMBER_RE.match(body) or SPREAD_RE.match(body):
            continue
        out += [p for p in body.split(", ") if not known_word(p, allowed)]
    return out


def check_team_values(team, sheets: sh.Sheets) -> int:
    """Values of a team that do not come from the engine's tables (or the fixed set layout)."""
    n = sheets.names
    species = {x["name"] for x in n.species.values()}
    moves = {x["name"] for x in n.moves.values()}
    natures = {x["name"] for x in n.natures.values()}
    bad = 0
    for s in team:
        bad += list(s) != ["species", "item", "ability", "moves", "nature", "evs", "level", "gender"]
        bad += s.get("species") not in species
        bad += s.get("item") not in set(n.items.values()) | {""}
        bad += s.get("ability") not in set(n.abilities.values())
        bad += any(m not in moves for m in s.get("moves") or [])
        bad += s.get("nature") not in natures
        bad += s.get("gender") not in ("M", "F", "N", "")
        bad += s.get("level") != 50
        evs = s.get("evs") or {}
        bad += list(evs) != ["hp", "atk", "def", "spa", "spd", "spe"] or not all(
            isinstance(v, int) for v in evs.values())
    return bad


MASK = "_"
SET_KEYS = ("species", "item", "ability", "moves", "nature", "evs", "level", "gender")


def masked_field(field: str, allowed: set) -> str:
    """A kept field as the name scan reads it: a known tag, a roster species in an ident and every part that is
    wholly a known word become MASK; numbers, hp and any other text stay as written."""
    t = TAG_RE.match(field)
    head, body = "", field
    if t:
        head = ("[%s] " % MASK) if t.group(1) in KNOWN_TAGS | NAME_TAGS else t.group(0) + " "
        body = field[t.end():].strip()
    m = IDENT_RE.match(body)
    if m:
        name = MASK if known_word(m.group(3), allowed) else m.group(3)
        return head + "%s%s: %s" % (m.group(1), m.group(2), name)
    return head + ", ".join(MASK if known_word(p, allowed) else p for p in body.split(", "))


def masked_line(line: str, allowed: set) -> str:
    """A kept line as the name scan reads it: its kind, the fixed win and message forms and every field part that is
    wholly a fixed word of the game become MASK. Server text (format, rules) stays as written."""
    kind, args = split(line)
    if kind in SERVER_TEXT_KINDS:
        return line
    if kind == "win" and args in (["p1"], ["p2"]):
        return "|%s|%s" % (MASK, args[0])
    if kind == "-message" and MESSAGE_RE.fullmatch("|".join(args)):
        return "|%s|%s %s" % (MASK, args[0][:2], MASK)
    return "|".join(["", MASK if kind in KEPT else kind] + [masked_field(f, allowed) for f in args])


def table_values(sheets: sh.Sheets) -> set:
    """Every text a team value may hold: the engine's species, item, ability, move and nature names, genders."""
    n = sheets.names
    return ({x["name"] for x in n.species.values()} | set(n.items.values()) | set(n.abilities.values())
            | {x["name"] for x in n.moves.values()} | {x["name"] for x in n.natures.values()} | {"", "M", "F", "N"})


def masked_team(team, table: set) -> str:
    """A team's text as the name scan reads it: the fixed keys and every value from the engine's tables become
    MASK; any other key or value stays as written."""
    def value(v):
        if isinstance(v, str):
            return MASK if v in table else v
        if isinstance(v, list):
            return [value(x) for x in v]
        return v
    return sh.team_text([{("%s%d" % (MASK, SET_KEYS.index(k)) if k in SET_KEYS else k): value(v)
                          for k, v in s.items()} for s in team])


class Scanner:
    """Counts whole-word appearances of names, replay ids and their numbers in text."""

    def __init__(self, vocabulary: set):
        self.vocabulary = vocabulary

    def names(self, raw_names) -> list:
        return sorted({n for n in raw_names if n and len(to_id(n)) >= 4 and to_id(n) not in self.vocabulary})

    @staticmethod
    def hits(text: str, names, ids) -> int:
        """Appearances in text: each name as a whole word (also as one written without spaces or signs), each
        id, each id's number as a whole number."""
        n = 0
        low = text.lower()
        words = Counter(to_id(w) for w in re.split(r"[\s|:,\[\]]+", text) if w)
        numbers = None
        for name in names:
            found = len(re.findall(r"(?<![a-z0-9])" + re.escape(name.lower()) + r"(?![a-z0-9])", low))
            n += found or words[to_id(name)]
        for rid in ids:
            if not rid:
                continue
            n += low.count(rid.lower())
            num = rid.rsplit("-", 1)[-1]
            if re.fullmatch(r"\d+", num):
                # a whole number is a whole run of digits: one pass over the text for every id
                if numbers is None:
                    numbers = Counter(re.findall(r"\d+", text))
                n += numbers[num]
            elif num.isdigit():
                n += len(re.findall(r"(?<!\d)" + re.escape(num) + r"(?!\d)", text))
        return n


def read_game(path: Path, sheets: sh.Sheets, dropped: Counter, allowed: set):
    """(format id, result): result is ("left", reason, cause) or ("kept", game dict)."""
    try:
        data = path.read_bytes()
    except OSError:
        # the error names the file, whose name holds the replay id: counted, never shown
        return "unknown", ("left", R_UNREADABLE, "")
    try:
        r = json.loads(data.decode("utf-8"))
    except (UnicodeDecodeError, ValueError):
        return "unknown", ("left", R_NOT_REPLAY, "")
    if not isinstance(r, dict) or not isinstance(r.get("log"), str):
        return "unknown", ("left", R_NOT_REPLAY, "")
    fmt = r.get("formatid") if isinstance(r.get("formatid"), str) and re.fullmatch(r"[a-z0-9]+", r["formatid"]) \
        else "unknown"
    lines = r["log"].split("\n")
    rid = r.get("id") if isinstance(r.get("id"), str) else path.stem

    gametype, started, bestof, zpower, ally = "", False, None, False, False
    players, all_names, ratings = {}, set(), {}
    bad_name = False
    for line in lines:
        if not line.startswith("|"):
            continue
        kind, args = split(line)
        if kind == "gametype" and args:
            gametype = args[0]
        elif kind == "start":
            started = True
        elif kind == "player" and args:
            if len(args) > 1 and args[1]:
                players[args[0]] = args[1]
                all_names.add(args[1])
                if args[0] not in ratings and len(args) > 3:
                    ratings[args[0]] = int(args[3]) if args[3].isdigit() else -1
        elif kind == "uhtml" and args and args[0] == "bestof" and bestof is None:
            bestof = "|".join(args[1:])
        elif kind in INEXPRESSIBLE_KINDS:
            zpower = True
        elif kind == "swap":
            ally = True
        elif kind == "move" and len(args) > 1:
            if to_id(args[1]) == "allyswitch":
                ally = True
            if to_id(args[1]) not in sheets.names.moves:
                bad_name = True
        elif kind in ("-item", "-enditem") and len(args) > 1:
            if to_id(args[1]) not in sheets.names.items:
                bad_name = True
    for x in r.get("players") or []:
        if isinstance(x, str):
            all_names.add(x)

    if gametype != "doubles":
        return fmt, ("left", R_NOT_DOUBLES, "")
    raw_sheets, poke = sh.read_sides(r["log"])
    if not ("p1" in raw_sheets and "p2" in raw_sheets):
        return fmt, ("left", R_NO_SHEETS, "")
    if not started:
        return fmt, ("left", R_NOT_STARTED, "")
    teams, sources, shape = {}, {}, ""
    for side in ("p1", "p2"):
        try:
            teams[side], sources[side] = sheets.team(raw_sheets[side], poke.get(side, {}))
        except sh.Refused as e:
            if e.args[0] == sh.R_NAME:
                return fmt, ("left", R_NAME, "")
            shape = e.args[0]
    if bad_name:
        return fmt, ("left", R_NAME, "")
    if any(to_id(m["ability"]) == "illusion" for side in ("p1", "p2") for m in sheets.mons(raw_sheets[side])):
        return fmt, ("left", R_ILLUSION, "")
    if ally:
        return fmt, ("left", R_ALLY_SWITCH, "")
    if zpower:
        return fmt, ("left", R_INEXPRESSIBLE, "")
    if shape:
        return fmt, ("left", R_NOT_CLEANABLE, shape)
    if any(sheets.refusals(teams[s]) for s in ("p1", "p2")):
        return fmt, ("left", R_RULESET, "")

    rosters = {s: Roster(sheets.names.species, teams[s]) for s in ("p1", "p2")}
    mine = Counter()
    try:
        clean = clean_lines(lines, rosters, players, mine)
    except NotCleanable as e:
        return fmt, ("left", R_NOT_CLEANABLE, e.args[0])
    if any(unknown_parts(x, allowed) for x in clean):
        return fmt, ("left", R_NOT_CLEANABLE, "free text in a kept line")
    dropped.update(mine)
    nicks = {n for ro in rosters.values() for n in ro.nick}

    winner, end, tie = -1, 3, False
    for line in clean:
        kind, args = split(line)
        if kind == "win":
            winner = 0 if args == ["p1"] else 1
        elif kind == "tie":
            tie = True
        elif kind == "-message":
            end = next(code for _, tail, code in MESSAGES if line.endswith(tail))
    if end == 3 and (winner >= 0 or tie):
        end = 0
    last_turn = max((i for i, x in enumerate(clean) if x.startswith("|turn|")), default=-1)
    if last_turn < 0:
        last_turn = max((i for i, x in enumerate(clean) if x == "|start"), default=0)
    last_empty = not any(split(x)[0] in ACTION_KINDS for x in clean[last_turn + 1:])

    series_key, series_game = None, 0
    if bestof is not None:
        g = GAME_RE.search(bestof)
        series_game = int(g.group(1)) if g and 1 <= int(g.group(1)) <= 3 else 0
        s = SERIES_RE.search(bestof)
        series_key = s.group(1) if s else None
    return fmt, ("kept", {
        "lines": clean, "team_sets": (teams["p1"], teams["p2"]), "sources": (sources["p1"], sources["p2"]),
        "format": 1 if bestof is not None else 0, "series_key": series_key, "series_game": series_game,
        "rating": [ratings.get("p1", -1), ratings.get("p2", -1)], "winner": winner, "end": end,
        "last_turn_empty": last_empty, "rosters": rosters, "names": all_names | nicks, "rid": rid,
        "path": path,
    })


def record_text(rec: dict) -> str:
    return json.dumps(rec, ensure_ascii=False, separators=(",", ":"))


def game_hash(lines, teams) -> str:
    return sha256_bytes(json.dumps([lines, teams], ensure_ascii=False, separators=(",", ":")).encode("utf-8"))


class Union:
    def __init__(self):
        self.parent = {}

    def find(self, x):
        self.parent.setdefault(x, x)
        while self.parent[x] != x:
            self.parent[x] = self.parent[self.parent[x]]
            x = self.parent[x]
        return x

    def join(self, a, b):
        ra, rb = self.find(a), self.find(b)
        if ra != rb:
            self.parent[max(ra, rb)] = min(ra, rb)


def held_out(games: list, team_list: list) -> set:
    """Episodes held out: teams joined when they met, carry the same six builds (same_sets_key) or share a series;
    groups walked by their smallest game hash, each held while the held-out games stay at or under 1/10."""
    u = Union()
    for t in range(len(team_list)):
        u.find(t)
    by_sets = {}
    for t, team in enumerate(team_list):
        k = sh.same_sets_key(team)
        if k in by_sets:
            u.join(t, by_sets[k])
        by_sets.setdefault(k, t)
    series_team = {}
    for g in games:
        a, b = g["teams"]
        u.join(a, b)
        if g["series"] >= 0:
            if g["series"] in series_team:
                u.join(a, series_team[g["series"]])
            series_team.setdefault(g["series"], a)
    groups = defaultdict(list)
    for g in games:
        groups[u.find(g["teams"][0])].append(g)
    order = sorted(groups.values(), key=lambda gs: min(x["episode"] for x in gs))
    total, held, out = len(games), 0, set()
    for gs in order:
        if 10 * (held + len(gs)) <= total:
            held += len(gs)
            out |= {x["episode"] for x in gs}
    return out


def gzip_bytes(text: str) -> bytes:
    buf = io.BytesIO()
    with gzip.GzipFile(filename="", mode="wb", fileobj=buf, mtime=0) as z:
        z.write(text.encode("utf-8"))
    return buf.getvalue()


def build(raw_dirs, usage, ruleset, set_name: str):
    """Everything the set holds, the private maps, and the privacy counts. Writes nothing."""
    sheets = sh.Sheets(usage, ruleset)
    scanner = Scanner(sheets.vocabulary_ids() | {to_id(x) for x in sheets.names.species})
    allowed = allowed_words(sheets)
    table = table_values(sheets)
    files = sh.replay_files(raw_dirs)
    read_by_format, left, causes, dropped = Counter(), Counter(), Counter(), Counter()
    kept = []
    for p in files:
        fmt, res = read_game(p, sheets, dropped, allowed)
        read_by_format[fmt] += 1
        if res[0] == "left":
            left[res[1]] += 1
            if res[1] == R_NOT_CLEANABLE:
                causes[res[2]] += 1
        else:
            kept.append(res[1])

    team_list = sh.TeamList()
    for g in kept:
        g["team_hashes"] = [team_list.add(t, s) for t, s in zip(g["team_sets"], g["sources"])]
    numbers = team_list.numbers()
    by_key, duplicates = {}, 0
    for g in kept:
        g["teams"] = [numbers[h] for h in g["team_hashes"]]
        g["hash"] = game_hash(g["lines"], g["teams"])
        # identical records: the same lines and teams, and the same series, game number, ratings and result
        key = sha256_bytes(json.dumps([g["lines"], g["teams"], g["format"], g["series_key"], g["series_game"],
                                       g["rating"], g["winner"], g["end"]], ensure_ascii=False).encode("utf-8"))
        if key in by_key:
            duplicates += 1
            by_key[key]["paths"].append(g["path"])
            by_key[key]["names"] |= g["names"]
            by_key[key]["rids"].add(g["rid"])
            continue
        g["paths"], g["rids"], g["key"] = [g["path"]], {g["rid"]}, key
        by_key[key] = g
    games = sorted(by_key.values(), key=lambda g: (g["hash"], g["key"]))
    for i, g in enumerate(games):
        g["episode"] = i

    series_games = defaultdict(list)
    for g in games:
        if g["series_key"] is not None:
            series_games[g["series_key"]].append(g)
    series_order = sorted(series_games, key=lambda k: min(x["episode"] for x in series_games[k]))
    series_no = {k: i for i, k in enumerate(series_order)}
    for g in games:
        g["series"] = series_no.get(g["series_key"], -1)
    held = held_out(games, team_list.as_list())

    records, struct_bad, scan_hits = [], 0, 0
    all_names, all_ids = set(), set()
    tlist = team_list.as_list()
    for g in games:
        rec = {"lines": g["lines"], "teams": g["teams"], "format": g["format"], "series": g["series"],
               "series_game": g["series_game"], "rating": g["rating"], "winner": g["winner"], "end": g["end"],
               "held_out": int(g["episode"] in held)}
        records.append(rec)
        struct_bad += check_structure(g["lines"], g["rosters"])
        names = scanner.names(g["names"])
        all_names |= set(names)
        all_ids |= g["rids"]
        # names: in the text left once the game's fixed words are masked; ids: in the text as written
        masked = [masked_line(x, allowed) for x in g["lines"]] + [masked_team(tlist[t], table) for t in g["teams"]]
        scan_hits += Scanner.hits("\n".join(masked), names, [])
        own_teams = "\n".join(sh.team_text(tlist[t]) for t in g["teams"])
        scan_hits += Scanner.hits("\n".join(g["lines"]) + "\n" + own_teams, [], g["rids"])

    teams_text = sh.pool_text(tlist)
    struct_bad += sum(check_team_values(t, sheets) for t in tlist)
    fmt_name = {0: "ladder", 1: "best_of_three"}
    ends = defaultdict(lambda: defaultdict(Counter))
    for g in games:
        if g["end"] in (1, 2):
            ends[fmt_name[g["format"]]]["forfeit" if g["end"] == 1 else "inactivity"][
                "last_turn_empty" if g["last_turn_empty"] else "last_turn_played"] += 1
    per_series = Counter(len(v) for v in series_games.values())
    manifest = {
        "tool": "tools/showdown/clean.py", "tool_version": TOOL_VERSION,
        "fill_rule": sh.FILL_RULE, "stat_point_options": sh.USAGE_OPTIONS,
        "usage_files": sorted(({"name": Path(u).name, "sha256": sha256_file(u)} for u in usage),
                              key=lambda x: (x["name"], x["sha256"])),
        "ruleset": sheets.rs.r["name"], "held_out_rule": HELD_OUT_RULE,
        "counts": {
            "replays_read_by_format": dict(sorted(read_by_format.items())),
            "kept": len(games),
            "left_out": {k: left[k] for k in LEFT_OUT if left[k]},
            "not_cleanable_by_cause": dict(sorted(causes.items())),
            "duplicates": duplicates,
            "teams": len(team_list.teams),
            "series": len(series_games),
            "series_by_games_present": {str(k): per_series[k] for k in sorted(per_series)},
            "games_by_format": {fmt_name[k]: sum(1 for g in games if g["format"] == k) for k in (0, 1)},
            "forfeit_and_inactivity_by_format": {f: {k: dict(sorted(c.items())) for k, c in sorted(v.items())}
                                                 for f, v in sorted(ends.items())},
            "end": {str(k): sum(1 for g in games if g["end"] == k) for k in (0, 1, 2, 3)},
            "no_winner": sum(1 for g in games if g["winner"] < 0),
            "held_out_games": len(held),
            "held_out_share": round(len(held) / len(games), 6) if games else 0.0,
            "stat_points": team_list.source_counts(),
            "dropped_lines_by_kind": dict(sorted(dropped.items())),
        },
    }
    manifest_text = json.dumps(manifest, indent=1, sort_keys=True, ensure_ascii=False) + "\n"
    names_list = sorted(all_names)
    scan_hits += Scanner.hits(manifest_text, names_list, all_ids)
    scan_hits += Scanner.hits(teams_text, [], all_ids)
    games_text = "".join(record_text(r) + "\n" for r in records)

    private = defaultdict(dict)
    roots = sorted((Path(d).resolve() for d in raw_dirs), key=lambda p: (-len(p.parts), str(p)))
    for g in games:
        for p in g["paths"]:
            root = next(r for r in roots if r in p.parents)
            private[root].setdefault(str(g["episode"]), []).append(p.relative_to(root).as_posix())
    return {"games": gzip_bytes(games_text), "teams": teams_text, "manifest": manifest_text,
            "manifest_obj": manifest, "private": private, "structure_bad": struct_bad, "scan_hits": scan_hits}


def main(argv=None) -> int:
    return run_guarded(_main, argv)


def _main(argv) -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--raw", nargs="+", required=True, help="folders of replay JSON files")
    ap.add_argument("--usage", nargs="*", default=[], help="Smogon chaos usage files, summed")
    ap.add_argument("--ruleset", required=True, help="name under data/rulesets/ or a path")
    ap.add_argument("--out", required=True, help="the set folder (outside git, or ignored)")
    a = ap.parse_args(argv)
    out = Path(a.out).resolve()
    require_private_dir(out, "--out")
    for d in a.raw:
        require_private_dir(Path(d).resolve() / "clean-private", "the private map beside --raw")
    b = build(a.raw, a.usage, a.ruleset, out.name)
    print(json.dumps({"structure_problems": b["structure_bad"], "privacy_scan_hits": b["scan_hits"]}))
    if b["structure_bad"] or b["scan_hits"]:
        print("privacy checks failed: nothing written")
        return 1
    out.mkdir(parents=True, exist_ok=True)
    (out / "games.jsonl.gz").write_bytes(b["games"])
    (out / "teams.json").write_text(b["teams"], encoding="utf-8", newline="\n")
    (out / "manifest.json").write_text(b["manifest"], encoding="utf-8", newline="\n")
    for root, m in b["private"].items():
        d = root / "clean-private"
        d.mkdir(exist_ok=True)
        (d / (out.name + ".json")).write_text(json.dumps({"set": out.name, "episodes": m}, indent=1,
                                                         sort_keys=True) + "\n", encoding="utf-8", newline="\n")
    print(json.dumps(b["manifest_obj"]["counts"], sort_keys=True))
    return 0


if __name__ == "__main__":
    sys.exit(main())
