# CG live contract for doubles

Version 0.1, draft, 8 Dec 2026. Owned by CG. What a controller sends CG during a live doubles battle and what CG
sends back. It follows the shape of `LIVE.md` (the singles contract) and keeps its names where a thing is the same.
It is a different contract: where the two differ, section 9 lists every difference. The file stands alone; read
`LIVE.md` only to see what the singles side does.

Version 0.1 is the first version. Changes bump the version; both sides record the version they speak.

Examples. A fenced block whose first word is `example` is a test: it is read by a program. The mark follows:

- `example ok`: a message from the controller that CG accepts.
- `example error <code> [<what>]`: a message from the controller that CG rejects with that error code (section 7)
  and, when `<what>` is given, with that field named in the error's `message`.
- `example reply`: a reply from CG (section 6), checked for shape.

Blocks with no mark are shapes for reading. Every example uses made-up battles and no text from a real game.

## 1. Rules

1. Only what the game shows. A line exists only if the game's battle showed it. Unknown is absent, never a guess.
2. Lines are Showdown protocol lines in the form of section 4. The controller (or the reader behind it) turns the
   game's log into lines and never merges, fills or links them: linking is CG's.
3. Sides in lines are `p1` and `p2`. `battle_start.seat` says which of them is ours (0 for `p1`, 1 for `p2`).
   Everywhere else in messages CG says `own` and `opp`.
4. Pokémon are named by species in lines (a nickname is rewritten to its species by the reader). A team cannot hold
   two of a species.
5. Species, moves, items and abilities are lowercase Showdown ids as strings in messages (`garchomp`,
   `makeitrain`). In lines they are written as Showdown writes them. Our single choices are never sent as numbers:
   CG answers in names (section 6).
6. HP is sent as the game shows it (whole numbers for own Pokémon, percent for the opponent's). In lines our side
   is `hp/max`, with `max` the max HP of the set in `battle_start` (`stats.hp`), and their side is percent `N/100`,
   as Showdown's public log writes it (section 4).
7. Lines are sent in the order the game showed them. Each battle's lines form one growing list. CG can rebuild the
   battle from the whole message list (restart, section 5).
8. CG decides what is legal, from the board and from the game's offer (section 5.3). The controller never filters
   choices. When the game refuses a choice, the controller reports it and CG asks its player again.
9. A line CG cannot place ends the reading of that battle (section 8). CG says so and from then on answers that
   battle's requests with no orders; the controller plays the rest of it alone. It never guesses the board.
10. Order of a `replace` request. The controller sends it after the lines it answers (the `faint` line and `upkeep`
    for an end-of-turn replace, the move line for a mid-turn one) and before the `switch` lines that follow. The
    blank line `|` before those `switch` lines may be sent before or after the request. A `replace` request that
    comes earlier is answered from the offer alone (section 8.1). A singles controller may send it earlier; this is
    a difference (section 9).
11. Positions are the game's: `p1a`, `p1b`, `p2a`, `p2b` in lines, and in `offer`, `orders` and targets the position
    letter of the line (section 6.1). CG relabels internally and never lets the relabelling out.

## 2. Messages from the controller to CG

All are JSON objects with `v` (the contract version, `"0.1"`), `battle` (a tag that is stable across a restart) and
`type`. The six types are `battle_start`, `preview_request`, `lines`, `decision_request`, `battle_end` and `status`.
A controller sends `v` on every message; CG reads a message without `v` as version 0.1 and answers any other value
with `bad_version`.

How CG reads the JSON:

- The text is strict JSON. A number JSON does not allow (`+1`, `01`, `1.`, `.5`), a raw control character inside a
  string (a line break must be written `\n`), or arrays and objects nested deeper than 64 levels is `bad_json`.
- Every `seq`, count, index, deadline and stat is a whole number of at most 9007199254740991 (2^53 - 1) in size,
  so that it is held exactly. A larger one, or one with a fraction, is `bad_field`.
- A field this contract names whose value is `null` is read as absent. A required field that is `null` is answered as a missing one
  (`bad_field`, or `bad_type`/`no_battle` for `type`/`battle`); an optional one that is `null` means the same as
  leaving it out (so a `fallback` with `"orders":null` is the form with no orders).
  `null` has a meaning of its own in two places only: an unread `opp_preview` entry and the `mon` of an empty
  `offer` position.
- A field this contract does not name, at any level (the message, a set, its `points` or `stats`, the offer, an
  offer position, an order or its target, a fallback, `played`, `refused`), whatever its value (`null` too), is
  `bad_field`, and `message` names it as a path (`client`, `offer.positions[0].timer`, `refused.orders[0].tap`:
  section 7.2 has these three). CG's own replies hold only the fields of section 6.

### 2.1 `battle_start`

```
{"v":"0.1","battle":"b-0001","type":"battle_start","seat":0,
 "own_team":[SET x6],
 "opp_preview":["garchomp","ninetalesalola", ...],
 "picks":[0,1,2,5]}
```

| Field | Meaning |
|---|---|
| `seat` | 0 when we are `p1`, 1 when we are `p2` |
| `own_team` | six full sets, in team-select order |
| `opp_preview` | six species ids, as the preview shows them and in its order, which is their roster order |
| `picks` | optional: the four brought, as played, when already known |

`SET` is `{species, item, ability, moves:[1 to 4 ids], nature, points:{hp,atk,def,spa,spd,spe},
stats:{hp,atk,def,spa,spd,spe}}` with the optional `gender` (`"M"`, `"F"`; absent when the game shows none). `item`
is absent for a Pokémon that holds none. `stats` are the numbers the game shows; `stats.hp` is the max HP used in our
HP lines. Each entry of `points` and `stats` is a whole number from 0 to 9999.

- `own_team` must be six full sets: `nature` and `points` present. CG cannot build its view of the opponent from a
  partly known own side. Without them the battle starts cut (section 8, reason `own_team_incomplete`): every
  request of that battle gets a reply with no orders and no picks, and the controller plays it alone. This is
  the cost; it is open (section 12).
- `opp_preview` must hold six species. The phone shows no team sheet: their six are the species the preview
  shows, in the order shown, and that order is their roster order. A null (unread) entry cannot be used: the
  battle starts cut (reason `preview_incomplete`).
- `picks`: four distinct indices into `own_team`, in the order the game put them: the first is the Pokémon at the
  left lead position, the second at the right, then the other two in any order. The two leads may stand against
  roster order. Ours is then called *mirrored*: CG undoes it in `offer` and `orders`
  (sections 5.3 and 6.1). `picks` are sent when the four are already known (a resend after a restart, or a runner
  that chose them itself). CG then does not ask its picker and answers the next `preview_request` with these
  picks, `notes.given` true. Picks that are not four different indices of `own_team` are ignored and logged (an
  anomaly, source `session`); this is not an error.
- `battle_start` rebuilds the battle from nothing.

An example with no picks, our seat `p1`:

```example ok
{"v":"0.1","battle":"b-0001","type":"battle_start","seat":0,
 "own_team":[
  {"species":"incineroar","item":"sitrusberry","ability":"intimidate","moves":["fakeout","flareblitz","throatchop","partingshot"],"nature":"impish","points":{"hp":32,"atk":0,"def":32,"spa":0,"spd":2,"spe":0},"stats":{"hp":202,"atk":135,"def":156,"spa":90,"spd":112,"spe":80},"gender":"M"},
  {"species":"rillaboom","item":"miracleseed","ability":"grassysurge","moves":["grassyglide","fakeout","woodhammer","highhorsepower"],"nature":"adamant","points":{"hp":32,"atk":32,"def":0,"spa":0,"spd":2,"spe":0},"stats":{"hp":207,"atk":194,"def":110,"spa":72,"spd":92,"spe":105},"gender":"M"},
  {"species":"sinistcha","item":"kasibberry","ability":"hospitality","moves":["matchagotcha","lifedew","ragepowder","shadowball"],"nature":"bold","points":{"hp":29,"atk":0,"def":14,"spa":0,"spd":23,"spe":0},"stats":{"hp":175,"atk":72,"def":154,"spa":141,"spd":123,"spe":90}},
  {"species":"whimsicott","item":"focussash","ability":"prankster","moves":["moonblast","tailwind","encore","protect"],"nature":"timid","points":{"hp":2,"atk":0,"def":0,"spa":32,"spd":0,"spe":32},"stats":{"hp":137,"atk":78,"def":105,"spa":129,"spd":95,"spe":184},"gender":"M"},
  {"species":"kingambit","item":"lifeorb","ability":"defiant","moves":["kowtowcleave","suckerpunch","swordsdance","protect"],"nature":"adamant","points":{"hp":32,"atk":32,"def":0,"spa":0,"spd":2,"spe":0},"stats":{"hp":207,"atk":205,"def":140,"spa":72,"spd":107,"spe":70},"gender":"F"},
  {"species":"gengar","item":"gengarite","ability":"cursedbody","moves":["protect","perishsong","shadowball","sludgebomb"],"nature":"modest","points":{"hp":2,"atk":0,"def":0,"spa":32,"spd":0,"spe":32},"stats":{"hp":137,"atk":76,"def":80,"spa":200,"spd":95,"spe":162},"gender":"F"}],
 "opp_preview":["garchomp","ninetalesalola","excadrill","corviknight","arcaninehisui","glimmora"]}
```

An example with `picks` as played, our seat `p2`. The leads are roster indices 1 then 0, against roster order, so our
side is mirrored:

```example ok
{"v":"0.1","battle":"b-0002","type":"battle_start","seat":1,
 "own_team":[
  {"species":"incineroar","item":"sitrusberry","ability":"intimidate","moves":["fakeout","flareblitz","throatchop","partingshot"],"nature":"impish","points":{"hp":32,"atk":0,"def":32,"spa":0,"spd":2,"spe":0},"stats":{"hp":202,"atk":135,"def":156,"spa":90,"spd":112,"spe":80}},
  {"species":"rillaboom","item":"miracleseed","ability":"grassysurge","moves":["grassyglide","fakeout","woodhammer","highhorsepower"],"nature":"adamant","points":{"hp":32,"atk":32,"def":0,"spa":0,"spd":2,"spe":0},"stats":{"hp":207,"atk":194,"def":110,"spa":72,"spd":92,"spe":105}},
  {"species":"sinistcha","item":"kasibberry","ability":"hospitality","moves":["matchagotcha","lifedew","ragepowder","shadowball"],"nature":"bold","points":{"hp":29,"atk":0,"def":14,"spa":0,"spd":23,"spe":0},"stats":{"hp":175,"atk":72,"def":154,"spa":141,"spd":123,"spe":90}},
  {"species":"whimsicott","item":"focussash","ability":"prankster","moves":["moonblast","tailwind","encore","protect"],"nature":"timid","points":{"hp":2,"atk":0,"def":0,"spa":32,"spd":0,"spe":32},"stats":{"hp":137,"atk":78,"def":105,"spa":129,"spd":95,"spe":184}},
  {"species":"kingambit","item":"lifeorb","ability":"defiant","moves":["kowtowcleave","suckerpunch","swordsdance","protect"],"nature":"adamant","points":{"hp":32,"atk":32,"def":0,"spa":0,"spd":2,"spe":0},"stats":{"hp":207,"atk":205,"def":140,"spa":72,"spd":107,"spe":70}},
  {"species":"gengar","item":"gengarite","ability":"cursedbody","moves":["protect","perishsong","shadowball","sludgebomb"],"nature":"modest","points":{"hp":2,"atk":0,"def":0,"spa":32,"spd":0,"spe":32},"stats":{"hp":137,"atk":76,"def":80,"spa":200,"spd":95,"spe":162}}],
 "opp_preview":["garchomp","ninetalesalola","excadrill","corviknight","arcaninehisui","glimmora"],
 "picks":[1,0,5,2]}
```

The other examples in this file use the team above: index 0 `incineroar`, 1 `rillaboom`, 2 `sinistcha`, 3 `whimsicott`,
4 `kingambit`, 5 `gengar`.

### 2.2 `preview_request`

`{"v":"0.1","battle":"b-0001","type":"preview_request","deadline_ms":45000}`. CG answers with picks (section 6.2);
in a cut battle, with a reply with no picks (section 8).
A replayed one (section 5.2) carries `"replay":true` and may carry `"played":{"picks":[i,j,k,l]}`, read like
`battle_start.picks`.

```example ok
{"v":"0.1","battle":"b-0001","type":"preview_request","deadline_ms":45000}
```

```example ok
{"v":"0.1","battle":"b-0001","type":"preview_request","replay":true,"played":{"picks":[0,1,2,5]}}
```

### 2.3 `lines`

`{"v":"0.1","battle":TAG,"type":"lines","lines":[STR, ...],"fallback":FALLBACK | [FALLBACK, ...]}`. Each call
appends. `fallback` is optional. The lines are strings, each one protocol line with its leading `|`.

A **fallback** tells CG what the controller did when CG could not answer in time, or when the game chose for us. It
applies before the message's lines, as if each were sent alone on an empty `lines` message just before. A fallback
is sent once, on the first `lines` message after the request it answers. A list applies in its order. Three forms:

| Form | Shape | Use |
|---|---|---|
| orders | `{"seq":N,"orders":[ORDER,ORDER],"reason":"..."}` | the controller played these two orders for request `seq` |
| no orders | `{"seq":N,"reason":"..."}` | the game chose for us and the orders could not be read, or the controller is not sure a tap registered |
| picks | `{"picks":[i,j,k,l],"reason":"..."}` | the team brought differs from CG's picks, or CG was not asked; no `seq` |

`ORDER` is as in section 6.1. Where CG reads an order (`fallback`, `refused`, `played`), `mega` may be left out and
means false, `move` in `forced` is ignored, and `target` is left out when none was chosen. `picks` hold four
different indices of `own_team`, as in `battle_start`; anything else is the error `bad_picks`.

The header kinds listed in section 3 are ignored in this message (counted, not an error).

The first lines of a battle, after `battle_start` and the preview answer. Our seat is `p1` and our side shows
`hp/max`, theirs percent:

```example ok
{"v":"0.1","battle":"b-0001","type":"lines","lines":[
 "|switch|p1a: Incineroar|Incineroar, L50, M|202/202",
 "|switch|p1b: Rillaboom|Rillaboom, L50, M|207/207",
 "|switch|p2a: Garchomp|Garchomp, L50, M|100/100",
 "|switch|p2b: Ninetales-Alola|Ninetales-Alola, L50, F|100/100",
 "|",
 "|turn|1"]}
```

A turn of play ending with their Pokémon fainting. `0 fnt` is the form of a faint; a percent is `N/100`:

```example ok
{"v":"0.1","battle":"b-0001","type":"lines","lines":[
 "|",
 "|move|p1a: Incineroar|Fake Out|p2a: Garchomp",
 "|-damage|p2a: Garchomp|88/100",
 "|cant|p2a: Garchomp|flinch",
 "|move|p2b: Ninetales-Alola|Moonblast|p1b: Rillaboom",
 "|-damage|p1b: Rillaboom|130/207",
 "|move|p1b: Rillaboom|Wood Hammer|p2b: Ninetales-Alola",
 "|-supereffective|p2b: Ninetales-Alola",
 "|-damage|p2b: Ninetales-Alola|0 fnt",
 "|faint|p2b: Ninetales-Alola",
 "|",
 "|upkeep",
 "|turn|2"]}
```

The colour letter is optional (section 4). Showdown writes it at 20 and at 50 percent; a phone reader sends the
percent as the game shows it and no letter, as in singles. Both forms:

```example ok
{"v":"0.1","battle":"b-0001","type":"lines","lines":[
 "|",
 "|move|p2a: Garchomp|Rock Slide|p1a: Incineroar",
 "|-damage|p1a: Incineroar|20/202",
 "|-damage|p1b: Rillaboom|90/207",
 "|-damage|p2a: Garchomp|20/100y",
 "|-damage|p2a: Garchomp|50/100",
 "|",
 "|upkeep",
 "|turn|3"]}
```

A `lines` message with a fallback of the first form (the controller played the pair for request 1) and a header line
that CG ignores and counts:

```example ok
{"v":"0.1","battle":"b-0001","type":"lines","fallback":{"seq":1,"orders":[{"kind":"move","move":"fakeout","target":{"side":"opp","pos":0}},{"kind":"move","move":"woodhammer","target":{"side":"opp","pos":1},"mega":false}],"reason":"timeout"},"lines":["|gametype|doubles","|","|move|p1a: Incineroar|Fake Out|p2a: Garchomp"]}
```

A fallback of the second form, with no lines:

```example ok
{"v":"0.1","battle":"b-0001","type":"lines","lines":[],"fallback":{"seq":2,"reason":"tap not confirmed"}}
```

A fallback of the third form:

```example ok
{"v":"0.1","battle":"b-0003","type":"lines","fallback":{"picks":[0,1,2,5],"reason":"runner chose"},"lines":[]}
```

A list of fallbacks:

```example ok
{"v":"0.1","battle":"b-0003","type":"lines","fallback":[{"picks":[3,4,0,2],"reason":"runner chose"},{"seq":1,"orders":[{"kind":"move","move":"protect"},{"kind":"switch","mon":"sinistcha"}],"reason":"timeout"}],"lines":["|"]}
```

An end-of-turn replace: our Rillaboom fainted and the turn is over. The `replace` request (2.4) follows this message:

```example ok
{"v":"0.1","battle":"b-0001","type":"lines","lines":[
 "|",
 "|move|p2a: Garchomp|Rock Slide|p1a: Incineroar",
 "|-damage|p1b: Rillaboom|0 fnt",
 "|faint|p1b: Rillaboom",
 "|",
 "|upkeep"]}
```

A mid-turn replace: a pivot move. The `replace` request follows this message and the `switch` line comes after it:

```example ok
{"v":"0.1","battle":"b-0001","type":"lines","lines":[
 "|",
 "|move|p1a: Incineroar|Parting Shot|p2a: Garchomp",
 "|-unboost|p2a: Garchomp|atk|1",
 "|-unboost|p2a: Garchomp|spa|1"]}
```

### 2.4 `decision_request`

```
{"v":"0.1","battle":"b-0001","type":"decision_request","seq":7,"kind":"turn","when":"turn_start",
 "deadline_ms":12000,
 "offer":{"positions":[POS,POS]},
 "refused":{"orders":[ORDER,ORDER],"position":0},
 "retry":true}
```

| Field | Meaning |
|---|---|
| `seq` | rises with every request; an answer to an older `seq` is ignored |
| `kind` | `turn` or `replace` |
| `when` | for `turn` always `turn_start`; for `replace` required: `end_of_turn` (a Pokémon of ours fainted and the turn is over) or `mid_turn` (after a pivot move, an Eject Button, an Emergency Exit, Revival Blessing) |
| `deadline_ms` | optional: time CG has to answer |
| `offer` | optional: what the action screen showed (below) |
| `refused` | only when the game refused the choice |
| `retry` | `true` instead of `refused` when the controller repeats a tap that did not register |
| `replay`, `played` | a request already answered before a restart (section 5.2) |

- `when` is a cross-check. Where CG's reading of the lines disagrees, CG records an anomaly (source `session`) and
  answers the replace its reading finds, with the mask cut to the offer as always. An offer that names another
  Pokémon than the one CG reads at that position is an anomaly too.
- A request is sent at its place in the game (rule 10): a `turn` request after the lines of the previous turn and
  the `turn` line; a `replace` request after the lines it answers and before the `switch` lines that follow it.
- `offer`: `{"positions":[POS,POS]}`, per position, `a` first (the game's, not CG's): `POS = {"mon": species |
  null, "moves":[move ids offered], "switches":[species ids offered], "mega": bool, "locked": bool, "pass":
  bool}`. `locked` is true when the game showed no choice for that Pokémon (a locked move, recharging,
  commanding). `mon` is null for an empty position.
- `refused` is set only when the game refused the choice: `orders` (the two that were tried) and `position` (0 for
  `a`, 1 for `b`) when the game said which Pokémon's choice it refused, else absent. A refusal is a new request
  with a new `seq`.
- Requests of `kind` `turn` are sent only when the game shows an action screen. A turn on which no Pokémon of
  ours has a choice is not requested.

A turn request with an offer. Position `a` is Incineroar, `b` is Rillaboom; the bench is Sinistcha and Gengar:

```example ok
{"v":"0.1","battle":"b-0001","type":"decision_request","seq":1,"kind":"turn","when":"turn_start","deadline_ms":12000,
 "offer":{"positions":[
  {"mon":"incineroar","moves":["fakeout","flareblitz","throatchop","partingshot"],"switches":["sinistcha","gengar"],"mega":false,"locked":false,"pass":false},
  {"mon":"rillaboom","moves":["grassyglide","fakeout","woodhammer","highhorsepower"],"switches":["sinistcha","gengar"],"mega":false,"locked":false,"pass":false}]}}
```

A turn request with no offer (the controller could not read the screen); CG derives the mask from the board:

```example ok
{"v":"0.1","battle":"b-0001","type":"decision_request","seq":2,"kind":"turn","when":"turn_start"}
```

A turn request where Gengar can Mega Evolve and Rillaboom is locked into a move:

```example ok
{"v":"0.1","battle":"b-0004","type":"decision_request","seq":3,"kind":"turn","when":"turn_start","deadline_ms":12000,
 "offer":{"positions":[
  {"mon":"gengar","moves":["protect","perishsong","shadowball","sludgebomb"],"switches":["incineroar","sinistcha"],"mega":true,"locked":false,"pass":false},
  {"mon":"rillaboom","moves":[],"switches":[],"mega":false,"locked":true,"pass":false}]}}
```

A refusal that names the position: the game refused the switch of Rillaboom (position 1). The new request carries a
new `seq`:

```example ok
{"v":"0.1","battle":"b-0001","type":"decision_request","seq":4,"kind":"turn","when":"turn_start",
 "refused":{"orders":[{"kind":"move","move":"fakeout","target":{"side":"opp","pos":0},"mega":false},{"kind":"switch","mon":"sinistcha"}],"position":1}}
```

A refusal that names no position, with `forced` and `pass` forms among the orders (these cannot be refused; the
position is only reported):

```example ok
{"v":"0.1","battle":"b-0001","type":"decision_request","seq":5,"kind":"turn","when":"turn_start",
 "refused":{"orders":[{"kind":"forced","move":"flareblitz"},{"kind":"pass"}]}}
```

A retry (a tap that did not register). It carries a new `seq`:

```example ok
{"v":"0.1","battle":"b-0001","type":"decision_request","seq":6,"kind":"turn","when":"turn_start","retry":true}
```

An end-of-turn replace. Position `a` has no choice and position `b` (empty) takes a replacement:

```example ok
{"v":"0.1","battle":"b-0001","type":"decision_request","seq":7,"kind":"replace","when":"end_of_turn","deadline_ms":12000,
 "offer":{"positions":[
  {"mon":"incineroar","moves":[],"switches":[],"mega":false,"locked":false,"pass":true},
  {"mon":null,"moves":[],"switches":["sinistcha","gengar"],"mega":false,"locked":false,"pass":false}]}}
```

A mid-turn replace after a pivot move:

```example ok
{"v":"0.1","battle":"b-0001","type":"decision_request","seq":8,"kind":"replace","when":"mid_turn",
 "offer":{"positions":[
  {"mon":"incineroar","moves":[],"switches":["sinistcha","gengar"],"mega":false,"locked":false,"pass":false},
  {"mon":"rillaboom","moves":[],"switches":[],"mega":false,"locked":false,"pass":true}]}}
```

A replayed request (section 5.2) with the orders the game took:

```example ok
{"v":"0.1","battle":"b-0001","type":"decision_request","seq":1,"kind":"turn","when":"turn_start","replay":true,
 "played":{"orders":[{"kind":"move","move":"fakeout","target":{"side":"opp","pos":0},"mega":false},{"kind":"move","move":"woodhammer","target":{"side":"opp","pos":1},"mega":false}]}}
```

A replayed request that the game had refused before the restart:

```example ok
{"v":"0.1","battle":"b-0001","type":"decision_request","seq":4,"kind":"turn","when":"turn_start","replay":true,
 "refused":{"orders":[{"kind":"move","move":"fakeout","target":{"side":"opp","pos":0},"mega":false},{"kind":"switch","mon":"sinistcha"}],"position":1}}
```

### 2.5 `battle_end`

`{"v":"0.1","battle":TAG,"type":"battle_end","result":"win"|"loss"|"tie"|"forfeit"|"unknown"}`. The result is read
from the result or forfeit screen, not from the lines. `forfeit` means the opponent forfeited; the controller never
forfeits. Before it the controller sends the last `lines` it could read. CG writes the result line itself
(section 3).

```example ok
{"v":"0.1","battle":"b-0001","type":"battle_end","result":"win"}
```

```example ok
{"v":"0.1","battle":"b-0002","type":"battle_end","result":"loss"}
```

```example ok
{"v":"0.1","battle":"b-0003","type":"battle_end","result":"tie"}
```

```example ok
{"v":"0.1","battle":"b-0004","type":"battle_end","result":"forfeit"}
```

```example ok
{"v":"0.1","battle":"b-0005","type":"battle_end","result":"unknown"}
```

### 2.6 `status`

`{"type":"status"}`, optionally with `"battle"` (and `v`). Not part of a battle: it may be sent at any time, changes
nothing and is answered as section 6.3 says.

```example ok
{"type":"status"}
```

```example ok
{"v":"0.1","type":"status","battle":"b-0001"}
```

### 2.7 Not in version 0.1

Typed `events` and `screen_messages` are answered `{"error":{"code":"unsupported"}}`.

```example error unsupported
{"v":"0.1","battle":"b-0001","type":"events","events":[]}
```

```example error unsupported
{"v":"0.1","battle":"b-0001","type":"screen_messages","turn":3,"events":[]}
```

## 3. The header and the structure lines

CG writes the header from `battle_start` and puts it in front of the controller's lines, in the form of the lines it
reads: `|poke|p1|Species, L50[, G]|` six times for `p1`, six for `p2` (ours with the gender when `own_team` gives
one; theirs without a gender), then `|teampreview|4` and `|start|`. The controller sends nothing of this; it sends
lines from the first lead `switch` line on.

If it sends header lines anyway, the lines of these kinds are ignored and counted (`notes.header_lines`): `poke`,
`clearpoke`, `teampreview`, `teamsize`, `start`, `rule`, `gametype`, `gen`, `tier`, `player`, `rated`, `t:`, `j`,
`l`, `n`, `c`, `c:`, `raw`, `html`, `uhtml`, `badge`, `inactive`, `inactiveoff`, `-hint`, `-anim`. `showteam` is
refused: it carries whole sets, and the battle is cut with reason `showteam`.

The lines CG needs for structure are the ones Showdown writes: the blank `|` that opens each step, `|turn|N`, and
`|upkeep|` (before an end-of-turn replace and at the end of every turn). CG counts a missing one
(`notes.structure_missing`) and does not invent it.

On `battle_end` CG appends the result line by the result: `win` and `forfeit` write `|win|` and our side, `loss`
writes `|win|` and theirs, `tie` writes `|tie`, `unknown` writes nothing; then it closes the reader. The result
written is kept in `status.reader.result` (`"p1"`, `"p2"`, `"tie"`, `"none"`), so a driver can compare it with the
game's own result. `-message` is read as a line (a forfeit's text precedes `|win|`) and is not in the ignored list;
CG writes none for a `forfeit` result, and the message does not count as a line of its step. A game with no `win`
line is a result `unknown`.

## 4. What a line is

The form of Showdown's public protocol, as a doubles log writes it:

- Idents are `p1a: Species`, `p1b: Species`, `p2a: Species`, `p2b: Species` with the species name, never a nickname.
- Details are `Species, L50[, G]`.
- HP is sent as the game shows it (rule 6): of our side `hp/max`, the whole numbers with the set's max HP; of their
  side the percent, `N/100`. `0 fnt` is a faint. A status word may follow (`50/100 par`).
- The colour letter after the percent is optional (`20/100y`, `20/100r`, `50/100g`, `50/100y`). A phone reader
  sends none, as in singles; a percent with none is read as allowing the values of both colours at 20 and at 50.
- The percent is written as the game shows it. CG reads it by Showdown's rule (the floor of the true percent, at
  least 1 while alive) and does not check it against the game's own rounding.
- No line carries a username, a replay id or a rating.

The kinds CG reads are the kinds of Showdown's doubles log: `switch`, `drag`, `replace`, `detailschange`,
`-formechange`, `-mega`, `swap`, `move`, `cant`, `faint`, `-damage`, `-heal`, `-sethp`, `-status`, `-curestatus`,
`-cureteam`, the boost kinds (`-boost`, `-unboost`, `-setboost`, `-swapboost`, `-invertboost`, `-clearboost`,
`-clearallboost`, `-clearnegativeboost`, `-copyboost`), `-start`, `-end`, `-activate`, `-singleturn`, `-singlemove`,
`-prepare`, `-mustrecharge`, `-hitcount`, `-item`, `-enditem`, `-ability`, `-endability`, `-transform`, `-weather`,
the field and side kinds (`-fieldstart`, `-fieldend`, `-fieldactivate`, `-sidestart`, `-sideend`,
`-swapsideconditions`), `-crit`, `-supereffective`, `-resisted`, `-immune`, `-miss`, `-fail`, `-block`, `-notarget`, `-ohko`,
`turn`, `upkeep`, `-message` and `win`/`tie`.

## 5. Sequence numbers, retry, restart, the offer

### 5.1 Sequence and retry

| Case | CG does |
|---|---|
| a request with a new, higher `seq` | opens it (the player is asked) |
| the same `seq` again | the reply it gave before; the player is not asked; counted `notes.repeated` |
| `retry: true` (it carries a **new** `seq`) | the reply it gave before, written with the new `seq` and stored under it; the refused set of the decision is kept; the player is not asked |
| a request with `refused` | the refusal loop (section 7.1): the next choice, under the new `seq` |
| an older `seq` than the latest | ignored: no reply (`null`), counted `notes.stale` |
| `battle_start` | the battle is rebuilt from nothing; `seq` numbering is the controller's |
| a request while another is open and no lines came between | the old one is closed unanswered; the new one is asked |
| a `fallback` for the open `seq` | the request closes: the stored answer and its refused set are dropped, the player is told, `corrections` is not touched; a fallback without `orders` closes it the same way |

### 5.2 Restart

When CG restarts, the controller sends the battle again from `battle_start` with the same `battle` tag: the lines,
fallbacks and requests in their places as first sent, with `picks` in `battle_start` when known. Requests already
answered are marked `replay: true` and carry `played` (the orders the game took) when known.

- CG records `played` as our choice, does not ask the player, answers with that order (`notes.replayed`) and tells
  the player.
- A replayed request with `refused` applies the refusal to CG's memory (the refused pairs, the singles removed, the
  switch traps of section 7.1) and not to the player: the player is not asked and is told once.
- Without `played`: the answer CG gave before if the session did not restart, else the reply
  `{"seq":N,"replayed":true}` with no orders.
- In a cut battle (section 8) a replayed request gets the cut reply, with `notes.replayed` true: no orders, also
  when it carries `played`, and no top-level `replayed`.
- The controller ignores answers to replayed requests. The request after the replayed ones is a live request.
- Nothing is applied twice: `battle_start` rebuilds the battle from nothing, and a request with an older `seq` than
  the latest is not applied.

CG keeps nothing but its messages, so a rebuilt session gives the same answers for the same lines.

### 5.3 The offer and the pair mask

The player is handed `pair_mask`, a 45 x 45 table of 0 and 1 (1 = legal): the left position's choice by the right
position's, each choice one of 0..44 (move slot and target, with Mega 20 higher; 40..43 switch to brought slot 0..3;
44 pass). It is made as follows.

1. CG builds one reference board for the request and reads our seat's options as the screen offers them, hidden
   traps included. Public facts are the same in every guess of the opponent's build, so one board is enough.
2. No offer: the mask is that board's legal pairs.
3. An offer: each position's singles are cut to what the offer shows. A move slot stays when its move id is in
   `moves`. Mega actions stay only when `mega` is true. A switch to brought slot k stays when the species at that
   slot is in `switches`. Pass stays when `pass` is true or the position has no other single. Targets are never
   offered: they come from the board, where occupied positions are public. `locked: true` leaves the single "the
   last move, no target" (the move is read from the lines; not found is an anomaly and the position is left as the
   board has it). The pair rules (a second Mega, two switches to one Pokémon, the number of switches a replace
   needs) apply to the cut singles. A mask with no pair is an anomaly (`offer_empty`) and the board's mask is used.
4. A position the board has locked and the offer shows free (a lock that ended with no line): CG corrects its
   record of the lock before it builds the board. Counted `notes.lock_corrections`.
5. Pairs the game refused earlier in this request, and singles a refusal removed, are cleared from the mask before
   the player sees it.

Positions: `offer.positions` are the game's (`a` then `b`). When ours is mirrored, CG's left is the game's right, so
CG swaps the two positions of the offer before it cuts and swaps them back in the orders it writes. Everything
inside CG is in CG's order; everything that crosses this contract is the game's.

The mask the player sees never holds more than the screen showed. It is never the engine's own mask.

## 6. Messages from CG to the controller

### 6.1 Orders

The answer to a `decision_request`:

```
{"seq":7,"orders":[ORDER,ORDER],"notes":{...}}
```

| ORDER | Meaning |
|---|---|
| `{"kind":"move","move":"woodhammer","target":{"side":"opp","pos":1},"mega":false}` | a move with a target |
| `{"kind":"move","move":"protect","mega":false}` | a move with no target chosen |
| `{"kind":"switch","mon":"sinistcha"}` | a switch to the Pokémon, by species id |
| `{"kind":"forced"}` | no choice at this position |
| `{"kind":"forced","move":"flareblitz"}` | the same, with the move when known |
| `{"kind":"pass"}` | nothing to do at this position |

`orders[0]` is the position the game calls `a` (`p1a` or `p2a`), `orders[1]` the one it calls `b`, always both. CG
swaps them when ours is mirrored, so the controller never sees CG's labelling.

`target.side` is `own` (the ally) or `opp`. `pos` is the position letter of the game's line for that side: 0 for
`a`, 1 for `b`. It is not a screen side. A phone that shows the foe's `a` on the viewer's right maps it itself; that
is the controller's work. For their side CG writes the letter of the line, so it applies the relabelling it did when
it read their two leads; for the ally it writes the letter of ours (swapped when ours is mirrored). CG always writes
`mega` on a move. A move is named by id, a switch target by species id.

A position with no choice gets one of two forms:

| Case | Written |
|---|---|
| a locked move, a recharging Pokémon, a forced move outside its slots, Struggle | `{"kind":"forced"}`, with `"move"` set to the move id when the lines show it (Struggle: `"struggle"`) |
| a Pokémon commanding or commanded, a position not replacing, an empty position | `{"kind":"pass"}` |

The controller taps nothing for these two. In `refused.orders`, `played.orders` and `fallback.orders` a controller
writes the same two forms for such a position; CG maps both back and ignores `move` in `forced`. A refusal that
names `forced` or `pass` is not an error (they cannot be refused; the position is only reported). An order CG
cannot map back is an anomaly (`session`, `order_unreadable`) and the request is treated as having no `played`.

A turn answer with two targeted moves:

```example reply
{"seq":1,"orders":[{"kind":"move","move":"fakeout","target":{"side":"opp","pos":0},"mega":false},{"kind":"move","move":"woodhammer","target":{"side":"opp","pos":1},"mega":false}],
 "notes":{"pair":149,"legal":194,"player":"random","kind":"turn","turn":1,"mask_source":"offer","anomalies":0,"corrections":0}}
```

A move with no target and a switch:

```example reply
{"seq":2,"orders":[{"kind":"move","move":"protect","mega":false},{"kind":"switch","mon":"sinistcha"}],
 "notes":{"pair":808,"legal":98,"player":"random","kind":"turn","turn":2,"mask_source":"derived","anomalies":0,"corrections":0}}
```

A move aimed at the ally, and a Mega move, with the player's note:

```example reply
{"seq":3,"orders":[{"kind":"move","move":"encore","target":{"side":"own","pos":1},"mega":false},{"kind":"move","move":"shadowball","target":{"side":"opp","pos":1},"mega":true}],
 "notes":{"pair":484,"legal":178,"player":"random","kind":"turn","turn":3,"mask_source":"offer","model":{"fallback":false,"ms":7.4},"anomalies":0,"corrections":0}}
```

A locked position with its move (Incineroar held to Flare Blitz, slot 1: 1 * 5 + 2 = 7) and a pass:

```example reply
{"seq":4,"orders":[{"kind":"forced","move":"flareblitz"},{"kind":"pass"}],
 "notes":{"pair":359,"legal":1,"player":"random","kind":"turn","turn":4,"mask_source":"offer","single":true,"anomalies":0,"corrections":0}}
```

A locked position with no move known, and a move:

```example reply
{"seq":5,"orders":[{"kind":"forced"},{"kind":"move","move":"grassyglide","target":{"side":"opp","pos":0},"mega":false}],
 "notes":{"pair":93,"legal":14,"player":"random","kind":"turn","turn":5,"mask_source":"offer","anomalies":0,"corrections":0}}
```

A replace answer (position `a` has no replacement to make):

```example reply
{"seq":7,"orders":[{"kind":"pass"},{"kind":"switch","mon":"sinistcha"}],
 "notes":{"pair":2022,"legal":2,"player":"random","kind":"replace","turn":6,"mask_source":"offer","anomalies":0,"corrections":0}}
```

### 6.2 Picks

The answer to a `preview_request`: `{"picks":[0,1,2,5],"notes":{...}}`. The four are indices into `own_team`: the two
leads first in roster order (smaller index first), then the other two in roster order. The controller puts the first
lead at the left position. Picks given in `battle_start` are answered as given, in the order they came
(`notes.given` true). CG relabels internally and the relabelling never reaches the controller. In a cut battle the
answer has no picks (section 8).

```example reply
{"picks":[2,4,0,1],"notes":{"player":"random","kind":"preview","given":false,"anomalies":0,"corrections":0}}
```

```example reply
{"picks":[1,0,5,2],"notes":{"player":"random","kind":"preview","given":true,"anomalies":0,"corrections":0}}
```

### 6.3 Notes

`notes` is free JSON for the run record. CG's carry:

| Note | Meaning |
|---|---|
| `pair` | CG's chosen pair, 0..2024 (left choice times 45 plus right choice, in CG's order) |
| `legal` | the number of legal pairs in the mask |
| `player` | the player's name |
| `kind` | `preview`, `turn` or `replace` |
| `turn` | the turn |
| `mask_source` | `offer` or `derived` |
| `repeated` | the reply is the one given before (section 5.1) |
| `replayed` | the answer is a replayed one (section 5.2); also on a cut reply to a replayed request |
| `replaced` | the player's first pair was refused or outside the mask and a ranked pair stood in |
| `refusals` | how many pairs the game refused for this decision |
| `last_resort` | no player call: a seeded pair from the offer or the mask, or no orders when there is none; only in a battle that is not cut, when the refusal loop ran out (section 7.1), for an early replace (section 8.1), when the player failed (section 7.3), or with no orders for a `turn` request CG cannot place or has no board for (section 8) |
| `given` | picks answered as given |
| `cut` | the battle is cut (section 8): the reply has no `orders`, no `picks`, no top-level `replayed` and no `pair`, and `last_resort` is not true |
| `lock_corrections` | locks corrected from the offer |
| `header_lines` | header lines ignored |
| `structure_missing` | structure lines missing |
| `single` | the mask held one pair and the player was not asked |
| `early_replace` | a `replace` request that came before its lines (section 8.1) |
| `stale` | an older `seq` was ignored |
| `model` | what the player's `decision_notes()` returns |
| `model_cut` | `model` was cut at its cap |
| `anomalies`, `corrections` | the running counts on every picks or orders reply |

Every note is a count, a flag or a short word. The notes CG writes stay under 2 KB. `model` is as the player gave
it, capped at 16 KB; a reply, like a message, nests at most 64 levels, and a deeper `model` is cut (`model_cut`). No
note holds a guessed build of the opponent, a guessed Pokémon of theirs or the text of a line.

How `pair` maps to the orders. CG's left choice is `pair` div 45 and its right choice `pair` mod 45. A choice is
one of:

- a move: `m * 5 + t`, where `m` is the move's slot (0 to 3) in the Pokémon's `moves` in `battle_start` and `t` its
  target: 2 no target, 3 their left, 4 their right, 1 our left, 0 our right. With Mega Evolution, 20 more.
- `forced`: the locked move's slot with `t` 2; 2 itself for a move outside the slots, a recharging Pokémon or
  Struggle.
- a switch: 40 + `k`, to brought slot `k`. The brought slots are the two leads in roster order, then the other two
  in roster order (from the four of `battle_start.picks` or of CG's picks).
- `pass`: 44.

CG's left is the game's `a` and its right the game's `b`, unless ours is mirrored: then the two are exchanged, in
the orders and in our own targets. Their left and right are their `a` and `b`, unless their leads stand against
roster order (`status.reader.their_mirror`): then those two are exchanged. The reply examples of this file are of
sides that are not mirrored. With the team of section 2.1, the first reply of section 6.1 is Incineroar's Fake Out
(slot 0) at their `a`, 0 * 5 + 3 = 3, and Rillaboom's Wood Hammer (slot 2) at their `b`, 2 * 5 + 4 = 14: `pair`
3 * 45 + 14 = 149.

A reply that was a repeat. The player's first pair was outside the mask and a ranked pair stood in; its note was over
the cap:

```example reply
{"seq":1,"orders":[{"kind":"move","move":"fakeout","target":{"side":"opp","pos":0},"mega":false},{"kind":"move","move":"woodhammer","target":{"side":"opp","pos":1},"mega":false}],
 "notes":{"pair":149,"legal":194,"player":"random","kind":"turn","turn":1,"mask_source":"offer","repeated":true,"replaced":true,"model_cut":true,"anomalies":0,"corrections":0}}
```

A replayed reply, with the notes a restart brings and no orders (the order was not known):

```example reply
{"seq":7,"replayed":true,"notes":{"replayed":true,"header_lines":2,"structure_missing":1,"lock_corrections":1,"stale":1,"anomalies":0,"corrections":0}}
```

A replayed reply that has orders (from `played`):

```example reply
{"seq":1,"orders":[{"kind":"move","move":"fakeout","target":{"side":"opp","pos":0},"mega":false},{"kind":"move","move":"woodhammer","target":{"side":"opp","pos":1},"mega":false}],
 "notes":{"replayed":true,"anomalies":0,"corrections":0}}
```

An early replace, answered from the offer with no player call (section 8.1):

```example reply
{"seq":9,"orders":[{"kind":"pass"},{"kind":"switch","mon":"sinistcha"}],
 "notes":{"early_replace":true,"last_resort":true,"mask_source":"offer","kind":"replace","anomalies":1,"corrections":0}}
```

The refusal loop ran out (32 refusals): a seeded pair from the mask, marked last resort (section 7.1, step 3):

```example reply
{"seq":44,"orders":[{"kind":"move","move":"flareblitz","target":{"side":"opp","pos":1},"mega":false},{"kind":"move","move":"fakeout","target":{"side":"opp","pos":0},"mega":false}],
 "notes":{"pair":413,"legal":162,"player":"random","kind":"turn","turn":10,"mask_source":"offer","refusals":32,"last_resort":true,"anomalies":0,"corrections":0}}
```

The player failed (it gave no pair of the mask): a seeded pair, marked last resort, and an anomaly:

```example reply
{"seq":13,"orders":[{"kind":"move","move":"throatchop","target":{"side":"opp","pos":0},"mega":false},{"kind":"move","move":"grassyglide","target":{"side":"opp","pos":1},"mega":false}],
 "notes":{"pair":589,"legal":194,"player":"random","kind":"turn","turn":11,"mask_source":"offer","last_resort":true,"anomalies":1,"corrections":0}}
```

An early replace with no offer: no orders and no player call:

```example reply
{"seq":14,"notes":{"early_replace":true,"last_resort":true,"kind":"replace","anomalies":2,"corrections":0}}
```

A request of a cut battle: no orders, `notes.cut` true. The controller acts on its own for the rest of the battle:

```example reply
{"seq":15,"notes":{"cut":true,"kind":"turn","turn":8,"anomalies":1,"corrections":0}}
```

The answer to a preview request of a battle cut at the header: no picks:

```example reply
{"notes":{"cut":true,"kind":"preview","anomalies":0,"corrections":0}}
```

A request with a stale `seq` has no reply: the reply is `null`.

```example reply
null
```

### 6.4 Status

The answer to `status`:

```
{"status":{"battle":"b-0001","held":true,"ended":false,"restarts":0,"messages":41,"lines":212,
  "open_request":{"seq":7,"kind":"turn"},"cut":null,
  "reader":{"lines":212,"unplaced":0,"unparsed":0,"refused":null,"turn":6,"their_mirror":false,"result":"none"},
  "anomalies":[{"source":"session","at":120,"what":"..."}],"corrections":[{"at":88,"what":"..."}],
  "player":"random","player_status":null,"contract":"0.1","version":"0.1.0"}}
```

| Field | Meaning |
|---|---|
| `battle` | the battle CG holds (null before any `battle_start`) |
| `held` | false when the query named another battle |
| `ended`, `restarts`, `messages` | the battle has ended; how many times it was resent from the start; messages read |
| `lines` | lines held, header included |
| `open_request` | null, or `{"seq", "kind"}` with `kind` `turn` or `replace` |
| `cut` | null, or `{"turn": N, "why": W}` with `W` one of `unplaced`, `unparsed`, `refused:illusion`, `refused:ally_switch`, `showteam`, `own_team_incomplete`, `preview_incomplete` |
| `reader.lines` | lines the reader took |
| `reader.unplaced`, `reader.unparsed` | lines it could not place or parse |
| `reader.refused` | null, or the word of a refused game: `illusion`, `ally_switch`, `showteam` |
| `reader.turn` | the turn the reader is at |
| `reader.their_mirror` | null until both their leads are seen; then whether they stand against roster order |
| `reader.result` | `"none"` until `battle_end` wrote a result line (section 3), then `"p1"`, `"p2"`, `"tie"` or `"none"` (for `unknown`) |
| `anomalies` | `{source, at, what}`; `source` is `reader`, `session`, `versions`, `python` or `internal`; `at` is a message index |
| `corrections` | `{at, what}`: our recorded choice put right by the lines |
| `player`, `player_status` | the player's name; what it reports of itself (its optional `status()`, else null) |
| `contract`, `version` | the contract version CG speaks, and the package version |

No text in the status holds a line. `status` answers from a snapshot CG publishes before each player call; it never
waits for a call under way.

```example reply
{"status":{"battle":"b-0001","held":true,"ended":false,"restarts":0,"messages":8,"lines":40,
 "open_request":{"seq":7,"kind":"turn"},"cut":null,
 "reader":{"lines":40,"unplaced":0,"unparsed":0,"refused":null,"turn":6,"their_mirror":false,"result":"none"},
 "anomalies":[{"source":"session","at":5,"what":"offer_empty"}],
 "corrections":[{"at":4,"what":"recorded choice differs from the lines"},{"at":4,"what":"recorded choice differs from the lines"}],
 "player":"random","player_status":null,"contract":"0.1","version":"0.1.0"}}
```

A finished, cut battle:

```example reply
{"status":{"battle":"b-0004","held":true,"ended":true,"restarts":1,"messages":4,"lines":44,
 "open_request":null,"cut":{"turn":8,"why":"refused:ally_switch"},
 "reader":{"lines":44,"unplaced":0,"unparsed":0,"refused":"ally_switch","turn":8,"their_mirror":true,"result":"p1"},
 "anomalies":[{"source":"reader","at":2,"what":"refused"}],"corrections":[],
 "player":"random","player_status":null,"contract":"0.1","version":"0.1.0"}}
```

No battle held yet:

```example reply
{"status":{"battle":null,"held":false,"ended":false,"restarts":0,"messages":0,"lines":0,"open_request":null,"cut":null,
 "reader":{"lines":0,"unplaced":0,"unparsed":0,"refused":null,"turn":0,"their_mirror":null,"result":"none"},
 "anomalies":[],"corrections":[],"player":"random","player_status":null,"contract":"0.1","version":"0.1.0"}}
```

## 7. Errors, the refusal loop, the entry point

### 7.1 The refusal loop

Per decision CG keeps the player's ranked pairs, the pairs the game refused, the singles a refusal removed and a
count.

1. A request with `refused` for the open decision: CG adds `refused.orders`, mapped to a pair, to the refused set.
   When `position` is given, the single at that position is removed (every pair holding it leaves the mask).
2. Next choice: the first ranked pair that is in the mask and not refused and not removed. None left: the player is
   called again with the refused pairs and a mask that already excludes them; it must return a pair outside them.
3. Still none, or the count reaches 32 refusals: a last-resort pair (a seeded pair from the mask, not refused, of
   the pairs whose two singles stood least often in the refused pairs); if the mask is empty, a reply with no orders.
4. A refused **switch** at a named position is remembered with the set of their Pokémon on the field at that time.
   While that set is unchanged, later requests have that single removed. The memory ends when one of them leaves or
   a new one comes in. Without `position` nothing is remembered.
5. A refused hidden Imprison move is learnt again each turn: only switches are remembered.
6. The mask the player sees is never the engine's true mask: a hidden trap is learnt only by a refusal.
7. A `retry` repeats the last reply, written with the retry's own new `seq`; the refused set and removed singles of
   the decision are kept; it does not count as a refusal.

### 7.2 Errors

A message CG cannot read gets `{"error":{"code":C,"message":"..."}}` and never raises.

| Code | When |
|---|---|
| `bad_json` | the text is not JSON, or not a JSON object |
| `bad_type` | `type` is missing or is not one of the six types of section 2 |
| `bad_version` | `v` is present and is not `"0.1"` |
| `no_battle` | `battle` is missing or empty on a message other than `status`, or names a battle CG does not hold and the message is not `battle_start` (this needs the session; the examples here are read without one, so none shows it) |
| `bad_field` | a required field is missing or has the wrong shape, a field this contract names holds a value it does not allow, or a field this contract does not name is present, at any level; `message` names the field as a path from the top of the message (`seq`, `own_team[1].species`, `refused.orders[0].mega`, `offer.positions[0].timer`) |
| `bad_picks` | picks in a `fallback` or in `played` are not four different indices of `own_team` |
| `bad_lines` | `lines` is not a list of strings; `message` gives the index of the first that is not |
| `unsupported` | `events` and `screen_messages` (section 2.7) |
| `ruleset` | a species, move, item, ability or nature in `own_team` or `opp_preview` is not known to the session's ruleset (ids in orders are not checked here: the session maps them to the battle, section 6.1) |

A request answered with no orders is not an error: it is a reply with `notes.cut` (a cut battle, section 8) or with
`notes.last_resort` (section 6.3).

```example error bad_json
{"v":"0.1","battle":"b-0001","type":"lines","lines":[
```

```example error bad_type
{"v":"0.1","battle":"b-0001","type":"hello"}
```

```example error bad_version
{"v":"0.9","battle":"b-0001","type":"preview_request"}
```

```example error no_battle
{"v":"0.1","battle":"","type":"lines","lines":["|"]}
```

A replace request without `when`:

```example error bad_field when
{"v":"0.1","battle":"b-0001","type":"decision_request","seq":8,"kind":"replace"}
```

A request without `seq`, and one whose `seq` is not held exactly:

```example error bad_field seq
{"v":"0.1","battle":"b-0001","type":"decision_request","kind":"turn","when":"turn_start"}
```

```example error bad_field seq
{"v":"0.1","battle":"b-0001","type":"decision_request","seq":1e30,"kind":"turn","when":"turn_start"}
```

A number JSON does not allow:

```example error bad_json
{"v":"0.1","battle":"b-0001","type":"decision_request","seq":+5,"kind":"turn","when":"turn_start"}
```

A target with no `pos`, and a `forced` order with `mega`:

```example error bad_field fallback.orders[0].target.pos
{"v":"0.1","battle":"b-0001","type":"lines","lines":[],"fallback":{"seq":2,"orders":[{"kind":"move","move":"fakeout","target":{"side":"opp"}},{"kind":"pass"}]}}
```

```example error bad_field refused.orders[0].mega
{"v":"0.1","battle":"b-0001","type":"decision_request","seq":5,"kind":"turn","when":"turn_start","refused":{"orders":[{"kind":"forced","mega":false},{"kind":"pass"}]}}
```

Fields this contract does not name: `client` at the top level, `timer` in an offer position (battle `b-0003`,
whose fallbacks are in section 2.3: Whimsicott at `a`, Sinistcha at `b`) and `tap` in an order. Such a field is
refused whatever its value, `null` included:

```example error bad_field client
{"v":"0.1","type":"status","battle":"b-0001","client":"reader-2"}
```

```example error bad_field offer.positions[0].timer
{"v":"0.1","battle":"b-0003","type":"decision_request","seq":2,"kind":"turn","when":"turn_start",
 "offer":{"positions":[
  {"mon":"whimsicott","moves":["moonblast","tailwind","encore","protect"],"switches":["incineroar","kingambit"],"mega":false,"locked":false,"pass":false,"timer":31},
  {"mon":"sinistcha","moves":["matchagotcha","lifedew","ragepowder","shadowball"],"switches":["incineroar","kingambit"],"mega":false,"locked":false,"pass":false}]}}
```

```example error bad_field refused.orders[0].tap
{"v":"0.1","battle":"b-0003","type":"decision_request","seq":3,"kind":"turn","when":"turn_start",
 "refused":{"orders":[{"kind":"move","move":"tailwind","mega":false,"tap":null},{"kind":"move","move":"ragepowder","mega":false}],"position":0}}
```

```example error bad_picks
{"v":"0.1","battle":"b-0001","type":"lines","lines":[],"fallback":{"picks":[0,1,1,5],"reason":"runner chose"}}
```

The third line is not a string:

```example error bad_lines
{"v":"0.1","battle":"b-0001","type":"lines","lines":["|","|turn|1",42]}
```

```example error ruleset
{"v":"0.1","battle":"b-0006","type":"battle_start","seat":0,
 "own_team":[
  {"species":"notamon","item":"sitrusberry","ability":"intimidate","moves":["fakeout","flareblitz","throatchop","partingshot"],"nature":"impish","points":{"hp":32,"atk":0,"def":32,"spa":0,"spd":2,"spe":0},"stats":{"hp":202,"atk":135,"def":156,"spa":90,"spd":112,"spe":80}},
  {"species":"rillaboom","item":"miracleseed","ability":"grassysurge","moves":["grassyglide","fakeout","woodhammer","highhorsepower"],"nature":"adamant","points":{"hp":32,"atk":32,"def":0,"spa":0,"spd":2,"spe":0},"stats":{"hp":207,"atk":194,"def":110,"spa":72,"spd":92,"spe":105}},
  {"species":"sinistcha","item":"kasibberry","ability":"hospitality","moves":["matchagotcha","lifedew","ragepowder","shadowball"],"nature":"bold","points":{"hp":29,"atk":0,"def":14,"spa":0,"spd":23,"spe":0},"stats":{"hp":175,"atk":72,"def":154,"spa":141,"spd":123,"spe":90}},
  {"species":"whimsicott","item":"focussash","ability":"prankster","moves":["moonblast","tailwind","encore","protect"],"nature":"timid","points":{"hp":2,"atk":0,"def":0,"spa":32,"spd":0,"spe":32},"stats":{"hp":137,"atk":78,"def":105,"spa":129,"spd":95,"spe":184}},
  {"species":"kingambit","item":"lifeorb","ability":"defiant","moves":["kowtowcleave","suckerpunch","swordsdance","protect"],"nature":"adamant","points":{"hp":32,"atk":32,"def":0,"spa":0,"spd":2,"spe":0},"stats":{"hp":207,"atk":205,"def":140,"spa":72,"spd":107,"spe":70}},
  {"species":"gengar","item":"gengarite","ability":"cursedbody","moves":["protect","perishsong","shadowball","sludgebomb"],"nature":"modest","points":{"hp":2,"atk":0,"def":0,"spa":32,"spd":0,"spe":32},"stats":{"hp":137,"atk":76,"def":80,"spa":200,"spd":95,"spe":162}}],
 "opp_preview":["garchomp","ninetalesalola","excadrill","corviknight","arcaninehisui","glimmora"]}
```

An error is itself a reply:

```example reply
{"error":{"code":"bad_field","message":"when"}}
```

### 7.3 The entry point

The Python entry point below stands on the message layer: the reading of section 2's messages, the shape check of
section 6's replies and `live_spec` with its hash, in the Rust crate `env` (module `doubles::live`).
`doubles_session_check --section contract` checks this file against them; with `--replies` it plays a case for every
reply example through the session and compares the reply. The opponent's versions of a request (`versions` below,
`random@probe=1`) arrive with the version builder; until then asking for them is an anomaly (`versions`), and the
session has no reference board for the mask: a `turn` request is answered with no orders (`notes.last_resort`, an
anomaly `versions`) and the controller plays that turn alone; previews and replaces are answered.

`champions_gym.DoublesSession(*, ruleset, player="random", player_args=None, seed=0, log_dir=None, picker="random",
picker_args=None, tables=None, versions=8, options="", **kwargs)`. `handle(message)` takes each message of
section 2 (a dict or JSON text) in order and returns the reply of section 6, `None` when a message has none, or
`{"error": ...}` for a message it cannot read. It never raises.

- `ruleset` has no default. It is a ruleset name or path; a missing one is a `TypeError`.
- `player` is a built-in name, `"module:attr"` (a class or factory called with `player_args`) or an object with
  `choose(request) -> dict`. The one built-in name is `random`, with options in one name: `random` (a seeded pair
  from the mask), `random@order=first` (the lowest legal pair), `random@probe=1` (as `random`, after calling the
  request's versions once). An unknown name is a `ValueError` when the session is made.
- `picker` is `random`, a built-in doubles player's name, or an object with `picks(ctx) -> [i, j, k, l]`. CG orders
  the four it returns (leads in roster order, then the others in roster order).
- `tables` is a build-table object or None; `versions` and `options` go to the version builder unchanged.
- Keywords CG does not know are ignored and listed in `ignored_options`.
- A player may have the hooks `new_battle(tag, resend)`, `battle_end(result)`, `observe(request, pair, how)` (for
  each request answered without asking it: `played`, `given`, `repeated`, `single`, `fallback`, `unknown`),
  `status()` and `decision_notes()`. A failure in a hook is an anomaly (`python`), never raised.
- The player returns a dict: `pair` (an int, in the mask), optional `ranking` (pairs, best first) and optional
  `notes`. Anything else is an anomaly and the request falls to the next ranked pair, then to a last-resort pair.
- Threads: one `handle` at a time, a lock held for the whole call. `status()` and `open_request()` read a snapshot
  and take no lock.
- Process mode: `python -m champions_gym.doubles_live --ruleset R [--player P] [--player-args JSON] [--seed N]
  [--log-dir D] [--picker P] [--versions N] [--options S]` reads one message per line on stdin and writes exactly
  one line per input line on stdout (`null` for none).
- `champions_gym.doubles_live_spec()` returns the contract version, the message types, the error codes and a hash.
  The hash is FNV-1a (64 bits) of a text CG builds from its own lists: the version, the types, the error codes, the
  fields of every object of sections 2 and 6, the listed values and forms, the header kinds, the rule for
  unknown fields (refused in a message and in a reply), what a reply of a cut battle never holds, and the limits
  (nesting, whole numbers, stats, team, picks, moves, the notes caps, the refused line kind). It is written as 16
  hex digits. A controller does not compute it: it records it with its runs and compares, so that a changed
  contract shows. The hash of this version is `6716d37688cdb02c`.
- `log_dir` keeps one record per battle, `<tag>.jsonl` (messages in as sent, their line text included; replies
  out; anomalies), closed at `battle_end`. The session's own logs hold only kinds and indices.

## 8. When a battle is cut

The reader stops at the first line it cannot place, cannot parse, or refuses (an Illusion user, Ally Switch,
`showteam`). From that line on nothing is added to the record. The status says `cut`.

A battle is cut at the header by an Illusion user on either roster of six, an own team without nature or points
(`own_team_incomplete`), an unread preview entry (`preview_incomplete`) or a `showteam` line. After a cut, at the header or later, CG answers with no orders: every
later request of that battle gets a reply with no orders, no picks and no `pair`, with `notes.cut` true
(`{"seq":N,"notes":{"cut":true,...}}`, and `{"notes":{"cut":true,"kind":"preview",...}}` for a `preview_request`),
and `status.cut` gives the reason. Such a reply never holds the fields `orders`, `picks` and `replayed` or the note
`pair`; the note `replayed` is true when it answers a replayed request (section 5.2). No last-resort pair is given
for a cut battle: `notes.last_resort` is never true in such a reply. With such a reply the controller acts on its own for the rest of that battle; CG keeps
answering `status`. The battle's own `battle_end` is still read. A cut is counted per battle; the target is zero.

`notes.last_resort` is for a battle that is not cut: the refusal loop ran out (section 7.1), a `replace` request
came before its lines (section 8.1), or the player failed (section 7.3). A `turn` request CG cannot place in its
reading of the lines (none read yet, or after `battle_end`), or with no reference board (section 7.3), gets one
with no orders: a turn's targets need the board.

### 8.1 Cases CG answers itself

| Case | CG does |
|---|---|
| a `replace` request before the lines it answers | an anomaly `early_replace` (not a cut); no player call; a seeded pair from the offer (`notes.early_replace`, `last_resort`, `mask_source` `offer`); with no offer, a reply with no orders. The later lines (the faint, `upkeep`, the replacement `switch`) are read as usual and the replace they open is not asked again |
| `battle_end` while a request is open | the request closes unanswered; the reader closes the last turn as never played; the player is told `unknown`; the status after it has `open_request` null |
| a mask with exactly one legal pair | answered without the player (`notes.single`), counted |
| a refused Imprison move | learnt each turn again: only switches are remembered (section 7.1) |
| both seats replacing at the same time | only our request exists; the other seat's switch lines come as lines and nothing else is required |
| a player call still running when `status` arrives | `status` answers from the snapshot; it never waits for the call |
| an Illusion user, Ally Switch, `showteam` | the battle is cut at the header or at the line |

## 9. Every difference from `LIVE.md`

| # | `LIVE.md` (singles) | This contract | Why |
|---|---|---|---|
| 1 | typed events with `k`, no positions | Showdown lines, positions and targets, in a `lines` message | CG's reader reads lines |
| 2 | `events` message | `lines` message; `events` answered `unsupported` | the same |
| 3 | `own` and `opp` everywhere | `p1`, `p2` in lines, `battle_start.seat` says which is ours; `own`/`opp` elsewhere | lines are Showdown's |
| 4 | three brought, `picks` of three | four brought, `picks` of four, in game order, leads first | doubles |
| 5 | `opp_preview` six, nulls allowed | six species required | CG needs the six |
| 6 | `own_team` stats may be all there is | full sets (nature, points) required; without them the battle is cut, gets no orders and the controller plays it alone | CG cannot build its view from a partly known own side |
| 7 | one order per request | `orders`: two, left then right | two positions |
| 8 | order names a move or a switch | adds `target {side, pos}` (`pos` is the position letter of the line), `forced`, `pass`; `locked` only in `offer` | targets exist; some positions have no choice |
| 9 | `refused: {"order"}` | `refused: {"orders", "position"?}` | a pair, and which Pokémon refused |
| 10 | request kinds `turn`, `replace` | the same, plus `when` for a replace | the reader cannot see a replace's place |
| 11 | `screen_offer` optional, only logged | `offer` optional, **used**: it makes the mask (section 5.3) | the mask is the game's |
| 12 | the legal set is derived from the Battle | the mask is the offer cut over the board's options | no doubles Battle |
| 13 | `screen_messages` | not in 0.1 | later |
| 14 | the Battle builder derives 32 rules | CG's doubles reader and builder do; no list is copied | one reader |
| 15 | locked moves assumed on until a row; a `turn` request ends it for our side | the same for theirs; for ours the offer's `locked` per position, and CG corrects its record | per position |
| 16 | HP sent as the game shows it: own whole numbers, theirs percent; the Battle holds percent for both | the same rule for what is sent (rule 6), written `hp/max` and `N/100` in lines; CG keeps our HP exact | CG's doubles record holds our HP exact |
| 17 | worlds of their three | guesses of their four, built by the player's call, never by the session | |
| 18 | `notes.search` with worlds and builds | no builds in notes | privacy, size |
| 19 | picks corrected from the log (rule 32) | our four are given or answered and never corrected from lines; a member of ours that enters and is not among the picks is an anomaly and cuts the battle | four, fixed order |
| 20 | `player` a built-in name or `module:attr` | the same shape: `random` (options `order=first`, `probe=1`), or `module:attr`; plus the argument `ruleset` (required) | one name with options |
| 21 | the Battle is never refused | a game with an Illusion user, Ally Switch or `showteam` is cut | the reader refuses them |
| 22 | restart rules | the same, with `played.orders` | |
| 23 | version `0.10` | version `0.1`, own history | |
| 24 | a `replace` request may come before the rows of the turn (rule 18) | a `replace` request comes after the lines it answers; an early one is answered from the offer (section 8.1) | the reader must hold the faint and `upkeep` lines to open the replace |
| 25 | `retry` repeats the last order | the same, written with the new `seq` | |
| 26 | `battle_end` result read from the screen | the same, and CG writes the result line (section 3) and reports it in `status.reader.result` | a driver can compare it |

## 10. What never appears

Never sent by the controller: their unrevealed sets, stats, nature, points or unused moves; PP; max HP of theirs;
damage rolls; turns left of sleep, confusion, locks, weather or screens; who set a weather; our own choice for the
request under way; `showteam`; a username, a replay id, a rating.

Never in CG's replies: a guessed build, a guessed Pokémon of theirs, the engine's true mask, the text of a line.

## 11. Conformance

- CG: every example in this file is accepted or rejected as marked; every game of a set of real games, played
  through the session as each seat, reads with zero unplaced lines; the session's state agrees with the state read
  whole from the same game except in counted classes; an engine game written as lines and read back by the online
  reader gives the engine's own board.
- Controller: every message it sends validates against section 2; it never sends anything of section 10's first
  list.

## 12. Proposed, not decided

Built as written; each can change in a later version of this contract:

- The input is Showdown lines inside CG; a typed event vocabulary for a phone reader is a later step.
- This repository holds the contract; whether a doubles controller exists whose messages must be matched is not
  known.
- Left and right: leads in roster order; our side is mirrored when the game's leads stand against roster order and
  CG undoes it; theirs is relabelled once both their leads are seen.
- Whether the reader can read nature and points of our own team. Until then a team without them cuts the battle,
  every request gets a reply with no orders and the controller plays it alone; a stats-only own side would remove
  this cost.
- The phone side writes the structure lines (the blank, `upkeep`, `turn`); CG counts a missing one.
- Whether the game says which Pokémon's choice it refused; without it nothing is remembered.
- The content of `offer`: moves, switches, Mega, locked, pass per position.
- A turn on which no Pokémon of ours has a choice is not requested.
- The ruleset name is an argument of the session with no default.
- A `replace` request before its lines is not allowed and is answered from the offer.
- A refused hidden Imprison move is not remembered across turns.
- A mask with one legal pair is answered without the player.
- The notes are new and smaller than singles' (no builds).
- The time per request: the deadline in the examples is a guess; the player sizes its own budget from the deadline
  and the time elapsed, and CG adds none.
