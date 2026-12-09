"""clean.py on made-up replays: privacy, left-out reasons, determinism."""

import gzip
import json
import shutil
import subprocess

import pytest

import made_up as mu
import clean
import sheets as sh

RULESET = mu.doubles_ruleset()
TEAMS = mu.pool_teams()


def ok_game(i, j, number, **kw):
    return mu.replay(mu.game_lines(TEAMS[i], TEAMS[j], **kw), number)


def run_clean(raw_dirs, out, usage=()):
    args = ["--raw", *map(str, raw_dirs), "--ruleset", RULESET, "--out", str(out)]
    if usage:
        args += ["--usage", *map(str, usage)]
    return clean.main(args)


def read_set(out):
    games = [json.loads(x) for x in gzip.decompress((out / "games.jsonl.gz").read_bytes()).decode().splitlines()]
    return games, json.loads((out / "teams.json").read_text(encoding="utf-8")), \
        json.loads((out / "manifest.json").read_text(encoding="utf-8"))


def set_bytes(out):
    return {p.name: p.read_bytes() for p in sorted(out.iterdir())}


def all_text(out):
    return "\n".join([gzip.decompress((out / "games.jsonl.gz").read_bytes()).decode("utf-8"),
                      (out / "teams.json").read_text(encoding="utf-8"),
                      (out / "manifest.json").read_text(encoding="utf-8")])


def test_kept_game_lines_hold_no_markers(tmp_path):
    raw = tmp_path / "raw" / "a"
    mu.write_replays(raw, [ok_game(0, 1, 1), ok_game(2, 3, 2, winner=mu.P2)])
    out = tmp_path / "set"
    assert run_clean([raw], out) == 0
    text = all_text(out)
    for m in mu.MARKERS:
        assert m.lower() not in text.lower(), m
    games, teams, manifest = read_set(out)
    assert len(games) == 2 and len(teams) == 4
    lines = [x for g in games for x in g["lines"]]
    sp = TEAMS[0][0]["species"]
    assert "|switch|p1a: %s|%s|100/100" % (sp, mu.details(TEAMS[0][0])) in lines
    assert "|-sidestart|p2: p2|move: Tailwind" in lines
    assert any(x.startswith("|-damage|p1a: ") and "[of] p2b: " in x for x in lines)
    assert {"|win|p1", "|win|p2"} <= set(lines)
    assert "|-message|p2 forfeited." in lines and "|-message|p1 forfeited." in lines
    kinds = {x.split("|")[1] for x in lines}
    assert not kinds & {"j", "c", "t:", "inactive", "player", "showteam", "raw", "l", "-hint", "uhtml"}
    assert "|" in lines
    for g in games:
        assert set(g) == {"lines", "teams", "format", "series", "series_game", "rating", "winner", "end",
                          "held_out"}
        assert g["rating"] == [1234, -1] and g["end"] == 1 and g["format"] == 0 and g["series"] == -1
    # the private map lies beside the raw files, never in the set
    assert (raw / "clean-private" / "set.json").exists()
    assert not any("clean-private" in p.name for p in out.iterdir())


def test_each_reason_triggers(tmp_path, capsys):
    raw = tmp_path / "raw"
    t0, t1 = TEAMS[0], TEAMS[1]
    zoro = [dict(t0[0], species="Zoroark-Hisui", ability="Illusion", item="Focus Sash",
                 moves=["Shadow Ball", "Protect"])] + t0[1:]
    fake_move = [dict(t0[0], moves=["Zzfakemove"])] + t0[1:]
    twin = [t0[0], dict(t0[0], item="Leftovers")] + t0[2:]
    games = [
        ok_game(0, 1, 1),
        ok_game(0, 1, 2, gametype="singles"),
        ok_game(0, 1, 3, sheets=(True, False)),
        ok_game(0, 1, 4, start=False),
        mu.replay(mu.game_lines(fake_move, t1), 5),
        ok_game(0, 1, 6, extra_turn=["|move|p1b: %s|Zzbadmove|p2a: %s" % (t0[1]["species"], t1[0]["species"])]),
        mu.replay(mu.game_lines(zoro, t1), 7),
        ok_game(0, 1, 8, extra_turn=["|move|p1b: %s|Ally Switch|p1b: %s" % (t0[1]["species"], t0[1]["species"]),
                                     "|swap|p1b: %s|0|[from] move: Ally Switch" % t0[1]["species"]]),
        ok_game(0, 1, 9, extra_turn=["|-zpower|p1b: %s" % t0[1]["species"]]),
        mu.replay(mu.game_lines(twin, t1), 10),
        ok_game(0, 1, 11, extra_turn=["|-damage|p1b: ZZUNSEEN|40/100"]),
        ok_game(0, 1, 12, winner="ZZSOMEONEELSE", forfeit=False),
        ok_game(0, 1, 13, extra_turn=["|-heal|p1b: %s|90/100|[zzwhatever] x" % t0[1]["species"]]),
        # a nickname, long or short, in a field that is not an ident
        ok_game(0, 1, 14, extra_turn=["|-activate|p1b: %s|move: Protect|%s" % (t0[1]["species"], mu.NICK)]),
        ok_game(0, 1, 15, extra_turn=["|-activate|p1b: %s|move: Protect|Zq" % t0[1]["species"]]),
        ok_game(0, 1, 16, extra_turn=["|-zzmechanic|p1b: %s" % t0[1]["species"]]),
    ]
    mu.write_replays(raw, games)
    (raw / "broken.json").write_text("{not json", encoding="utf-8")
    # a file that cannot be read (here a folder): its error names the file, so it is counted, never shown
    (raw / (mu.FORMAT + "-7777777017.json")).mkdir()
    out = tmp_path / "set"
    assert run_clean([raw], out) == 0
    printed = capsys.readouterr()
    assert "7777777" not in printed.out + printed.err
    _, _, manifest = read_set(out)
    c = manifest["counts"]
    assert c["kept"] == 1
    assert c["left_out"] == {
        clean.R_UNREADABLE: 1, clean.R_NOT_REPLAY: 1, clean.R_NOT_DOUBLES: 1, clean.R_NO_SHEETS: 1,
        clean.R_NOT_STARTED: 1, clean.R_NAME: 2, clean.R_ILLUSION: 1, clean.R_ALLY_SWITCH: 1,
        clean.R_INEXPRESSIBLE: 1, clean.R_RULESET: 1, clean.R_NOT_CLEANABLE: 6}
    assert c["not_cleanable_by_cause"] == {"ident not tied to a roster member": 1, "unknown tag": 1,
                                           "win names neither player": 1, "free text in a kept line": 2,
                                           "a battle kind the cleaner does not know": 1}
    for m in mu.MARKERS:
        assert m.lower() not in all_text(out).lower()


def test_same_input_same_bytes_in_any_order(tmp_path):
    a, b = tmp_path / "raw" / "a", tmp_path / "raw" / "b"
    mu.write_replays(a, [ok_game(0, 1, 1), ok_game(2, 3, 2, bestof=1), ok_game(2, 3, 3, bestof=2)])
    mu.write_replays(b, [ok_game(4, 5, 4), ok_game(1, 4, 5, winner=mu.P2, forfeit=False)])
    out1, out2, out3 = tmp_path / "s1", tmp_path / "s2", tmp_path / "s3"
    assert run_clean([a, b], out1) == 0
    assert run_clean([a, b], out2) == 0
    # other folder order and other file names
    c = tmp_path / "raw2"
    shutil.copytree(b, c / "first")
    for i, p in enumerate(sorted(a.glob("*.json"), reverse=True)):
        (c / "second").mkdir(parents=True, exist_ok=True)
        shutil.copy(p, c / "second" / ("renamed-%d.json" % i))
    assert run_clean([c / "second", c / "first"], out3) == 0
    s1, s2, s3 = set_bytes(out1), set_bytes(out2), set_bytes(out3)
    assert s1 == s2
    assert s1.keys() == s3.keys() and all(s1[k] == s3[k] for k in s1)


def test_duplicates_series_and_held_out(tmp_path):
    raw = tmp_path / "raw"
    reps = [ok_game(2, 3, 1, bestof=1), ok_game(2, 3, 2, bestof=2, winner=mu.P2)]
    reps += [ok_game(i, i + 1, 10 + i) for i in range(4, 24, 2)]
    dup = dict(reps[-1], id=mu.FORMAT + "-7777777099")
    reps.append(dup)
    mu.write_replays(raw, reps)
    out = tmp_path / "set"
    assert run_clean([raw], out) == 0
    games, teams, manifest = read_set(out)
    c = manifest["counts"]
    assert c["duplicates"] == 1 and c["kept"] == len(games) == 12
    bo3 = [g for g in games if g["format"] == 1]
    assert len(bo3) == 2 and bo3[0]["series"] == bo3[1]["series"] == 0
    assert sorted(g["series_game"] for g in bo3) == [1, 2]
    assert all(g["series"] == -1 and g["series_game"] == 0 for g in games if g["format"] == 0)
    assert c["series_by_games_present"] == {"2": 1}
    held = [g for g in games if g["held_out"]]
    assert 0 < len(held) and 10 * len(held) <= len(games)
    assert c["held_out_games"] == len(held)
    # teams that met are on the same side of the split
    side = {}
    for g in games:
        for t in g["teams"]:
            assert side.setdefault(t, g["held_out"]) == g["held_out"]


def builds_sig(team):
    return sorted((s["species"], s["item"], s["ability"], s["nature"], tuple(sorted(s["moves"]))) for s in team)


def two_teams_apart(tmp_path, change):
    """Sides (held_out) of a team and its copy with set 1 changed, in ten games: the two never meet nor share a
    series; the other eight games form one group too large to hold out, so at most one game is held out."""
    x = TEAMS[0]
    y = [x[0], dict(x[1], moves=change(x[1]["moves"]))] + x[2:]
    others, seen = [], [builds_sig(x), builds_sig(y)]
    for t in TEAMS[1:]:
        if builds_sig(t) not in seen and len(others) < 11:
            seen.append(builds_sig(t))
            others.append(t)
    reps = [mu.replay(mu.game_lines(x, others[0]), 1), mu.replay(mu.game_lines(y, others[1]), 2)]
    reps += [mu.replay(mu.game_lines(others[i], others[i + 1]), 10 + i) for i in range(2, 10)]
    mu.write_replays(tmp_path / "raw", reps)
    out = tmp_path / "set"
    assert run_clean([tmp_path / "raw"], out) == 0
    games, teams, _ = read_set(out)
    assert len(games) == 10 and len(teams) == 13
    nx, ny = (next(i for i, t in enumerate(teams) if t[1]["moves"] == m and
                   [s["species"] for s in t] == [s["species"] for s in x]) for m in (x[1]["moves"], y[1]["moves"]))
    side = {t: g["held_out"] for g in games for t in g["teams"]}
    return side[nx], side[ny]


def test_same_builds_with_moves_in_another_order_one_side(tmp_path):
    a, b = two_teams_apart(tmp_path, lambda ms: ms[::-1])
    assert a == b == 0


def test_one_move_apart_may_split(tmp_path):
    x = TEAMS[0][1]
    other = next(m for t in TEAMS for s in t if s["species"] == x["species"] for m in s["moves"]
                 if m not in x["moves"])
    a, b = two_teams_apart(tmp_path, lambda ms: ms[:3] + [other])
    assert {a, b} == {0, 1}


def test_out_inside_a_git_work_tree_must_be_ignored(tmp_path):
    repo = tmp_path / "repo"
    repo.mkdir()
    subprocess.run(["git", "init", "-q", str(repo)], check=True)
    (repo / ".gitignore").write_text("private/\n", encoding="utf-8")
    raw = tmp_path / "raw"
    mu.write_replays(raw, [ok_game(0, 1, 1)])
    with pytest.raises(SystemExit):
        run_clean([raw], repo / "public" / "set")
    assert not (repo / "public").exists()
    assert run_clean([raw], repo / "private" / "set") == 0


def test_privacy_checks_catch_leaks():
    team = [dict(s) for s in TEAMS[0]]
    sheets_ = sh.Sheets([], RULESET)
    rosters = {s: clean.Roster(sheets_.names.species, team) for s in ("p1", "p2")}
    good = ["|move|p1a: %s|Protect|p1a: %s" % (team[0]["species"], team[0]["species"]), "|win|p1",
            "|-sidestart|p1: p1|move: Reflect"]
    assert clean.check_structure(good, rosters) == 0
    assert clean.check_structure(["|move|p1a: ZZNICKONE|Protect|"], rosters) == 1
    assert clean.check_structure(["|win|ZZPLAYERONE"], rosters) == 1
    assert clean.check_structure(["|-sidestart|p1: ZZPLAYERONE|move: Reflect"], rosters) == 1
    sp = team[0]["species"]
    assert clean.check_structure(["|-heal|p1a: %s|90/100|[wisher] %s" % (sp, sp)], rosters) == 0
    assert clean.check_structure(["|-heal|p1a: %s|90/100|[wisher] ZZNICKONE" % sp], rosters) == 1
    allowed = clean.allowed_words(sheets_)
    assert clean.unknown_parts("|-damage|p1a: %s|20/100y brn|[from] item: Life Orb" % sp, allowed) == []
    assert clean.unknown_parts("|-start|p1a: %s|typechange|???/Fighting|[from] move: Soak" % sp, allowed) == []
    assert clean.unknown_parts("|-start|p1a: %s|perish3|[silent]" % sp, allowed) == []
    assert clean.unknown_parts("|move|p1a: %s|Protect||[spread] p2a,p2b" % sp, allowed) == []
    assert clean.unknown_parts("|-activate|p1a: %s|move: Protect|Zq" % sp, allowed) == ["Zq"]
    assert clean.Scanner.hits("|-message|zzplayerone forfeited.", ["ZZPLAYERONE"], []) == 1
    assert clean.Scanner.hits("a ZZ-PLAYER-ONE b", ["ZZPLAYERONE"], []) == 1
    assert clean.Scanner.hits("x 7777777001 y", [], ["fmt-7777777001"]) == 1
    # an id's number counts only as a whole number
    assert clean.Scanner.hits("17777777001 77777770012 7777777001,7777777001", [], ["fmt-7777777001"]) == 2
    assert clean.Scanner.hits("fmt-7777777001", [], ["fmt-7777777001", "fmt-7777777002"]) == 2
    built, _ = sheets_.team(mu.packed(TEAMS[0]), {})
    assert clean.check_team_values(built, sheets_) == 0
    assert clean.check_team_values([dict(built[0], species="ZZNICKONE")] + built[1:], sheets_) == 1
    assert clean.check_team_values([dict(built[0], name="ZZNICKONE")] + built[1:], sheets_) == 1
    scanner = clean.Scanner(sheets_.vocabulary_ids())
    assert scanner.names(["ZZPLAYERONE", "abc", "Protect", team[0]["species"]]) == ["ZZPLAYERONE"]


KEYWORD_NICK = "Recoil"  # a battle keyword, not a species, move, item or ability name


def test_masked_text_keeps_everything_but_fixed_words():
    sheets_ = sh.Sheets([], RULESET)
    allowed = clean.allowed_words(sheets_)
    sp = TEAMS[0][0]["species"]
    assert clean.masked_line("|-damage|p1a: %s|40/100|[from] Recoil" % sp, allowed) == "|_|p1a: _|40/100|[_] _"
    assert clean.masked_line("|-damage|p1a: %s|40/100y brn|[from] item: Life Orb|[of] p2b: %s" % (sp, sp),
                             allowed) == "|_|p1a: _|40/100y brn|[_] _|[_] p2b: _"
    assert clean.masked_line("|win|p2", allowed) == "|_|p2"
    assert clean.masked_line("|-message|p1 forfeited the series.", allowed) == "|_|p1 _"
    # anything that is not wholly a fixed word stays as written
    assert "ZZNICKONE" in clean.masked_line("|-activate|p1a: %s|move: Protect|ZZNICKONE" % sp, allowed)
    assert "ZZNICKONE" in clean.masked_line("|move|p1a: ZZNICKONE|Protect|", allowed)
    assert "ZZNICKONE" in clean.masked_line("|-start|p1a: %s|typechange|Fire/ZZNICKONE" % sp, allowed)
    assert "ZZNICKONE" in clean.masked_line("|win|ZZNICKONE", allowed)
    assert clean.masked_line("|rule|Recoil Clause: ZZ", allowed) == "|rule|Recoil Clause: ZZ"
    # server text stays as written, so a name there is a hit
    tier = clean.masked_line("|tier|[Gen 9] ZZNICKONE Doubles", allowed)
    assert tier == "|tier|[Gen 9] ZZNICKONE Doubles" and clean.Scanner.hits(tier, ["ZZNICKONE"], []) == 1
    # a name between known words stays: the part holding it is not wholly a known word
    for field in ("Fire, ZZNICKONE, Water", "Fire/ZZNICKONE/Water", "[from] Recoil, ZZNICKONE, Recoil"):
        masked = clean.masked_line("|-start|p1a: %s|typechange|%s" % (sp, field), allowed)
        assert clean.Scanner.hits(masked, ["ZZNICKONE"], []) == 1, field
    assert clean.masked_line("|-start|p1a: %s|typechange|Fire, ZZNICKONE, Water" % sp, allowed) == \
        "|_|p1a: _|_|_, ZZNICKONE, _"
    built, _ = sheets_.team(mu.packed(TEAMS[0]), {})
    table = clean.table_values(sheets_)
    text = clean.masked_team(built, table)
    assert not any(s["species"] in text or s["ability"] in text for s in built)
    assert clean.masked_team([dict(built[0], item="ZZNICKONE")] + built[1:], table).count("ZZNICKONE") == 1
    assert "ZZNICKONE" in clean.masked_team([dict(built[0], name="ZZNICKONE")] + built[1:], table)


def test_nickname_that_is_a_battle_keyword(tmp_path):
    sheets_ = sh.Sheets([], RULESET)
    assert clean.to_id(KEYWORD_NICK) in clean.KEYWORDS
    assert clean.to_id(KEYWORD_NICK) not in sheets_.vocabulary_ids()
    raw = tmp_path / "raw"
    sp = TEAMS[0][0]["species"]
    recoil = ["|-damage|p1a: %s|30/100|[from] Recoil" % KEYWORD_NICK]
    mu.write_replays(raw, [ok_game(0, 1, 1, nick=KEYWORD_NICK, extra_turn=recoil)])
    out = tmp_path / "set"
    assert run_clean([raw], out) == 0
    games, _, _ = read_set(out)
    assert "|-damage|p1a: %s|30/100|[from] Recoil" % sp in games[0]["lines"]
    assert not any(("p1a: %s" % KEYWORD_NICK) in x for x in games[0]["lines"])
    # the same name in text that is not a fixed word of the game is still a hit: nothing is written
    raw2, out2 = tmp_path / "raw2", tmp_path / "set2"
    mu.write_replays(raw2, [ok_game(0, 1, 1, nick=KEYWORD_NICK, extra_turn=recoil + ["|rule|Recoil Clause: x"])])
    assert run_clean([raw2], out2) == 1
    assert not out2.exists()


def keyword_player_game(extra_turn, tier=None):
    """A game whose first player is named KEYWORD_NICK."""
    lines = [x.replace(mu.P1, KEYWORD_NICK) for x in mu.game_lines(TEAMS[0], TEAMS[1], extra_turn=extra_turn)]
    if tier is not None:
        lines = [("|tier|" + tier) if x.startswith("|tier|") else x for x in lines]
    return dict(mu.replay(lines, 1), players=[KEYWORD_NICK, mu.P2])


def test_player_name_that_is_a_battle_keyword(tmp_path):
    raw = tmp_path / "raw"
    sp = TEAMS[0][1]["species"]
    recoil = ["|-damage|p1b: %s|30/100|[from] Recoil" % sp]
    mu.write_replays(raw, [keyword_player_game(recoil)])
    out = tmp_path / "set"
    assert run_clean([raw], out) == 0
    games, _, _ = read_set(out)
    lines = games[0]["lines"]
    assert "|-damage|p1b: %s|30/100|[from] Recoil" % sp in lines and "|win|p1" in lines
    assert games[0]["winner"] == 0
    assert not any(KEYWORD_NICK in x and "[from] Recoil" not in x for x in lines)
    # the same name in server text is still a hit: nothing is written
    raw2, out2 = tmp_path / "raw2", tmp_path / "set2"
    mu.write_replays(raw2, [keyword_player_game(recoil, tier="[Gen 9] %s Doubles" % KEYWORD_NICK)])
    assert run_clean([raw2], out2) == 1
    assert not out2.exists()


def test_nickname_that_is_one_word_of_a_move_or_ability_name(tmp_path):
    sheets_ = sh.Sheets([], RULESET)
    vocab = sheets_.vocabulary_ids() | {clean.to_id(x) for x in sheets_.names.species}
    words = [(i, w) for i in (0, 1) for s in TEAMS[i] for name in s["moves"] + [s["ability"]] if " " in name
             for w in name.split(" ") if len(clean.to_id(w)) >= 4 and clean.to_id(w) not in vocab]
    assert words
    i, word = words[0]
    raw = tmp_path / "raw"
    # the nickname is on one side; the word is in a move or ability name of a team of the game
    mu.write_replays(raw, [ok_game(0, 1, 1, nick=word)])
    out = tmp_path / "set"
    assert run_clean([raw], out) == 0
    games, teams, _ = read_set(out)
    assert any(word in json.dumps(teams[t]) for t in games[0]["teams"])
    assert not any(("p1a: %s|" % word) in x for x in games[0]["lines"])


def test_nickname_tied_by_species_not_name(tmp_path):
    raw = tmp_path / "raw"
    # a nickname that is another member's species stays tied to the member it came in as
    other = TEAMS[0][2]["species"]
    mu.write_replays(raw, [ok_game(0, 1, 1, nick=other)])
    out = tmp_path / "set"
    assert run_clean([raw], out) == 0
    games, _, _ = read_set(out)
    lead = TEAMS[0][0]["species"]
    assert "|switch|p1a: %s|%s|100/100" % (lead, mu.details(TEAMS[0][0])) in games[0]["lines"]
    assert not any(("p1a: %s|" % other) in x for x in games[0]["lines"])


def test_amended_kinds_fieldactivate_and_wisher(tmp_path):
    raw = tmp_path / "raw"
    t0 = TEAMS[0]
    extra = ["|-fieldactivate|move: Perish Song",
             "|-heal|p1b: %s|90/100|[from] move: Wish|[wisher] %s" % (t0[1]["species"], mu.NICK)]
    mu.write_replays(raw, [ok_game(0, 1, 1, extra_turn=extra)])
    out = tmp_path / "set"
    assert run_clean([raw], out) == 0
    games, _, _ = read_set(out)
    lines = games[0]["lines"]
    assert "|-fieldactivate|move: Perish Song" in lines
    assert "|-heal|p1b: %s|90/100|[from] move: Wish|[wisher] %s" % (t0[1]["species"], t0[0]["species"]) in lines
    assert mu.NICK.lower() not in all_text(out).lower()


def test_player_renamed_mid_game(tmp_path):
    raw = tmp_path / "raw"
    end = ["|player|p1|ZZRENAMEDONE|102|", "|player|p2|ZZRENAMEDTWO|2|", "|",
           "|-message|ZZRENAMEDTWO forfeited.", "|", "|win|ZZRENAMEDONE"]
    mu.write_replays(raw, [ok_game(0, 1, 1, end_lines=end)])
    out = tmp_path / "set"
    assert run_clean([raw], out) == 0
    games, _, _ = read_set(out)
    g = games[0]
    assert g["lines"][-3:] == ["|-message|p2 forfeited.", "|", "|win|p1"]
    assert g["winner"] == 0 and g["end"] == 1 and g["rating"] == [1234, -1]
    text = all_text(out).lower()
    for m in mu.MARKERS + ("ZZRENAMEDONE", "ZZRENAMEDTWO"):
        assert m.lower() not in text


def test_tie(tmp_path):
    raw = tmp_path / "raw"
    mu.write_replays(raw, [ok_game(0, 1, 1, end_lines=["|", "|tie"])])
    out = tmp_path / "set"
    assert run_clean([raw], out) == 0
    games, _, manifest = read_set(out)
    g = games[0]
    assert g["lines"][-1] == "|tie" and not any(x.startswith("|win|") for x in g["lines"])
    assert g["winner"] == -1 and g["end"] == 0
    assert manifest["counts"]["no_winner"] == 1


def test_an_error_names_no_replay_file(tmp_path, capsys, monkeypatch):
    def broken(*a, **kw):
        raise PermissionError(13, "Permission denied", str(tmp_path / (mu.FORMAT + "-7777777001.json")))

    monkeypatch.setattr(clean, "build", broken)
    assert run_clean([tmp_path], tmp_path / "set") == 2
    printed = capsys.readouterr()
    assert "7777777" not in printed.out + printed.err and "Permission denied" in printed.err
    assert not (tmp_path / "set").exists()
