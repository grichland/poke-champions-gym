# CG live contract

Version 0.10, draft, 3 Dec 2026. Owned by CG. What a phone controller sends CG during a live battle and what
CG sends back. It is also the definition of what a Battle may contain: in training, CG's engine emits the
same events from its State, limited to this list, so a training Battle and a live Battle are built from the
same input by the same code.

Version 0.2 is aligned with the recorded phone battles (548 battles, 37,420 log rows, 306 message templates:
`docs/investigation/findings/phone-log-inventory.md`, template ids PL-nnn) and the user's review of them.
Version 0.3 adds the controller's review of 0.2 (`pcsa-controller/docs/cg-live-v02-report.md`, ids CT-n).
Version 0.4 adds what replaying the controller's stream of the recorded battles through CG's builder showed
(ids CF-n).
Version 0.5 adds what building the events from CG's own engine showed: fields and values the rows carry
that 0.4 had no place for, and more section-5 rules (ids X-n). Nothing in 0.4 changes meaning.
Version 0.6 answers the controller's questions on 0.5 (ids LV5Q-n, `docs/live-0.5-reply.md`): shapes for rows
the phone writes with fewer names than CG's engine had sent (no PP left, an ability stopping a move, Bug Bite,
Trick, a called move, a Future Sight landing), a `fallback` without an order, a `replace` request before the
rows it answers, and the entry point (section 3). CG's engine now emits these shapes too. Messages of 0.2 to
0.5 are still read unchanged. Later in 0.6 (no message changes): rule 18 covers a second replacement and
Revival Blessing before the rows (LVA-2, LVA-4), and CG's training environment sends replace requests before
the rows of their turn as the phone does (LVA-1).
Version 0.7 answers the controller's questions from building its adapter (ids S8-n, `docs/live-s8-reply.md`):
the three brought in `battle_start.picks` or a preview `fallback`, picks put right from the log (rule 32),
requests replayed after a restart with the order the game took (`replay`, `played`), several fallbacks in
one message, `mega` optional where CG reads an order, and the entry point's arguments (section 3). Nothing
in 0.6 changes meaning; messages of 0.2 to 0.6 are still read.
Version 0.8 answers the controller's questions from running against CG (ids S9-6, S10-n,
`docs/live-s10-reply.md`): the `status` message and the running counts in `notes` (section 3), a preview
fallback later in the battle (section 3, rule 32), the rows putting our recorded choice right and what to
send when a tap is not confirmed (rule 31), and the threads rule (section 3). Only additions; messages of
0.2 to 0.7 are still read.
Version 0.9 adds the model player (section 3): `champions_gym.neural:load` as the `player`, the optional
Player hooks the Session calls (`new_battle`, `battle_end`, `observe`, `status`, `decision_notes`), and two
fields on CG's side: `notes.model` in replies and `player_status` in the `status` answer. Nothing the
controller sends changes; messages of 0.2 to 0.8 are still read.
Version 0.10 adds `notes.search` to replies answered by the built-in `lookahead`: what its search saw
(section 3, "Search notes"). Nothing the controller sends changes.
Version 0.10 adds the `crit` event: since game version 1.3.0 the log writes "A critical hit!" as its own
nameless row after the hit (section 4; section 5 rules 1 and 17; section 6). CG's engine writes it where
the phone does. Messages of 0.2 to 0.9 are still read unchanged.
Version 0.10 adds `to` on `boost`, a stage set rather than changed: Belly Drum's "cut its own HP and
maximized its Attack!" (and Anger Point's "maxed its Attack!") writes no stat row with a change (section 4,
section 5 rule 12). CG's engine writes these rows this way; `boost` with `by` is read as before.
Version 0.10 makes a `screen_offer` move barred by Disable, Encore, Taunt, Torment, Imprison or a Choice
lock expected: the game's move list shows such a move like any other, so it is no anomaly, and the reply
names it in `notes.screen_offer_barred` (sections 2 and 3). Nothing the controller sends changes.
Version 0.10 adds the `screen_messages` message (section 2): the battle messages read on screen before a
replacement, applied to a provisional copy of the Battle that answers the replace request, never added to
the event list, and dropped when the turn's log rows come (rules 9 and 18).
Version 0.10, as CG 0.9.0.dev4 writes it, adds fields to `notes.search` (section 3, "Search notes"): the
evidence kinds `leftovers`, `life_orb`, `rocky_helmet` and `speed` in `reasons`, their facts in `dropped`, and
`repaired`. Only fields were added; nothing the controller sends changes. CG 0.9.0.dev11 adds the evidence
kinds `sitrus_berry` and `focus_sash` (in `reasons` and `dropped`) and the member fields `replaced` and
`can_mega`; again only fields. CG 0.9.0.dev13 adds the evidence kind `damage` (in `reasons` and `dropped`),
the member field `damage`, and `item_before` and `item` in `repaired`; only fields.
Version 0.10, as CG 0.9.0.dev6 writes it, adds to each world member of `notes.search` `build` (how its build
was made), `movefix` (the moves a function match swapped) and `topped`, and the world id's `-m` part (section 3,
"Search notes"); every member's build is now complete, so `item`, `ability`, `nature` and `points` are null only
for a build the caller supplied. Only fields were added; nothing the controller sends changes.
Version 0.10, as CG 0.9.0.dev7 writes it, adds `notes.search` to the **picks** reply of `lookahead` with a
scorer (section 3, "Search notes", and contracts/SCORER.md 0.5 section 2.2): the team preview is chosen by the
scorer and its reply says how. Only a field was added; nothing the controller sends changes.
Version 0.10, as CG 0.9.0.dev9 writes it, adds `table` (what the build table was made from: teams or
sightings, how many are dated, the date range, the date filter) and `item_shares` (per opposing Pokémon, its
item shares across the worlds next to the table's) to `notes.search` (section 3, "Search notes"). The worlds'
builds are drawn so that their shares follow the table's counts (stratified over the worlds); world ids keep
their form and meaning. Only fields were added; nothing the controller sends changes.
Version 0.10, as CG 0.9.0.dev13 writes it, adds `seenweight` and `seen` to `notes.search.table` (section 3,
"Search notes"): the lookahead option `seenweight` weights the live sightings of the pool's `pcsa-ladder` teams
(their recorded `brings`) in the table. Only fields were added; nothing the controller sends changes.
Version 0.10, as CG 0.9.0.dev14 writes it, adds `holders` and `theirmega` to each world of `notes.search`
(turns and team preview; section 3, "Search notes") when the lookahead option `theirmega` is below 1, as at
its default 0.3 (with `theirmega=1` the notes are as before; at team preview with `previewmega=0,theirlead=none`
too, since 7 Dec 2026). Only fields were added; nothing the controller sends changes.
Version 0.10, as CG 0.9.0.dev14 writes it from 7 Dec 2026, adds `theirlead` and `previewmega` to team preview's
`notes.search` (section 3, "Team preview's search notes") when those lookahead options are on, as by default
(with `theirlead=none,previewmega=0` the notes are as before). Only fields were added; nothing the controller sends changes.
Version 0.10, as CG 0.9.0.dev15 writes it, adds, with a scorer and the lookahead option `rewardmix` above 0
(pcsa's request Q; default 0, then the notes are as before), `score_scorer` and `score_reward` to each action of
`notes.search`, `scores_scorer` and `scores_reward` to each world, and `rewardmix` and `rewardscale` to
`notes.search.scorer` (section 3, "Search notes"). Only fields were added; nothing the controller sends changes.
Changes bump the version; both sides record the version they speak.

## 1. Rules

1. Only what the game shows. An event exists only if the game's battle log (or a screen the controller
   reads) showed it.
2. Unknown is absent. A field the game did not show is left out. It is never sent as a guess, a default or
   zero.
3. One row, one event. A row is sent once: the same row read from two overlapping screen captures is one
   row (CF-13). The controller turns each log row into one event and never merges neighbouring rows
   or fills a field of one row from another. All linking of rows (who a nameless row is about, what caused
   an HP change, who set a weather) is done by CG's Battle builder with the fixed rules of section 5, so it
   is done the same way in training and live.
4. Every row is mapped. A row the controller cannot map is sent as `unread` (section 4) and counted as a
   controller bug; it is never dropped silently.
5. Names, not numbers. Species, moves, items and abilities are Showdown ids as strings (`garchompmegaz`,
   `makeitrain`). Numeric ids are private to each side.
6. Sides are `own` and `opp`. There is no p1 or p2.
7. A Pokémon is named by side and species id as brought (`{"side":"opp","mon":"garchomp"}`). A team cannot
   hold two of a species, and a form change does not change the name it is addressed by. Under Illusion or
   Transform the controller sends the name the row shows; the builder re-addresses it (CT-14). `side` is
   read from the colour of the row's category pill where the row has one (CT-1).
8. HP is sent as the game shows it (whole numbers for own Pokémon, percent for the opponent's). The Battle
   holds percent only, for both sides: CG divides own HP by the max HP of the set in `battle_start`.
9. Events are sent in the order the game showed them, and each battle's events form one growing list. CG can
   rebuild a Battle from the full list of messages at any time (the events with the requests and fallbacks
   in their places, and what we played: rules 10, 18, 31, 32), so a restart needs nothing but the list
   again, sent as section 2 says under "Restart". Battle messages read on screen are not log rows: they go
   in a `screen_messages` message (0.10), never in the event list.
10. CG decides what is legal, from the Battle. The controller never filters choices. When the game refuses a
    choice, the controller reports the refusal (section 3) and CG asks its Player again.

## 2. Messages from the controller to CG

All are JSON objects with `v` (contract version) and `battle` (a tag that is stable across a restart).

**`battle_start`**
```
{"v":"0.8","battle":"b-20261117-0042","type":"battle_start",
 "own_team":[SET x6],            // as read from the game, in team-select order
 "opp_preview":["glimmora","garchomp", ...],   // six species ids as shown at preview; null where unread
 "picks":[4,1,2]}                // optional (0.7): the three brought, when already known
```
`picks` are indices into `own_team`, lead first, sent only when the three brought are known before CG is
asked: a resend after a restart, or a runner that chose them itself (S8-1). CG then does not ask its Player at
`preview_request` and answers with these picks. Picks that are not three different indices are ignored and
logged.
`SET`: `{species, item, ability, moves:[4 ids], nature, points:{hp,atk,def,spa,spd,spe},
stats:{hp,atk,def,spa,spd,spe}}`. `stats` are the numbers the game shows. `points` and `nature` are included
only when read from the game; if only `stats` were read, they are omitted (rule 2).

**`preview_request`**: `{..., "type":"preview_request", "deadline_ms": 45000}`. CG answers with picks.

**`events`**: `{..., "type":"events", "events":[EVENT, ...]}`. May be sent any number of times; each call
appends.

**`decision_request`**
```
{..., "type":"decision_request", "seq": 7,
 "kind":"turn",                  // "turn" or "replace" (a forced switch: a faint or a pivot move)
 "deadline_ms": 12000,
 "refused": {"order": ORDER}}    // only after a refusal
```
`seq` rises with every request; an answer to an older `seq` is ignored. A request is sent at its place in
the game: a `turn` request after that turn's `turn` event, a `replace` request after the faint or pivot row
it answers (CF-9, CF-10), or, when the log is not read on the replacement screen, as soon as that screen
shows: the rows of the turn then come after the answer, in their own order (LV5Q-7, rule 18). `refused` is
set only when the game refused the choice; when the controller is repeating a tap that did not register, or
the same replacement screen came back, it sets `"retry": true` instead (CF-8, LV5Q-6). The game shows no
text for a refusal: the controller knows it because the action screen came back in the same turn. CG
answers a repeated request (the same `seq`, a `retry`, or the replay after a restart) with the order it gave
before, without asking its Player again.

**`screen_messages`** (0.10): optional.
```
{"v":"0.10", "battle": TAG, "type":"screen_messages", "turn": 1,
 "events": [ {"k":"move","side":"own","mon":"azumarill","move":"playrough"},
             {"k":"move","side":"opp","mon":"golisopod","move":"gunkshot"},
             {"k":"result","how":"super"},
             {"k":"faint","side":"own","mon":"azumarill"} ]}
```
The battle messages the game showed in turn N before a replacement screen, read while the log could not be
(it is not offered on that screen). Sent before the `replace` request of turn N they precede, with every
message read so far in turn N, each converted as its log row would be; there are no HP rows (the game shows
none as messages). A later `screen_messages` of turn N replaces the earlier one. They are provisional:
- CG applies the events to a copy of the Battle and answers requests from that copy while the message
  stands (the legal set, the Player's Battle, `notes.screen_messages`: the number of events the copy took).
  The events are not added to the battle's event list and the Battle itself does not take them.
- Requests, answers, fallbacks and `refused` events that come while it stands apply to the Battle as they
  always do, and to the copy.
- The copy is dropped at the first `events` message with a log row (any event but `refused`): the turn's
  rows, which come after the answer in their own order as before (rule 18), or the `turn` event N+1; also
  at a `turn` request, `battle_end` or `battle_start`. The rows then apply to the Battle as without the
  message, so the Battle is the one built without it.
- An event the copy cannot take is left out and reported as an anomaly (`builder`), and the Battle is not
  changed: one the builder would report (a Pokémon that is not on the field, an unknown id), a `faint` of a
  Pokémon not on the field, or a `turn`, `end`, `refused` or `gap` event. A `faint` of a Pokémon at full HP
  by the Battle is not a conflict: the HP rows before it are never shown. A `screen_messages` for another
  turn than the Battle's, or after the battle ended, is ignored and reported.
- After a restart they are sent again in their places in the message list, and give the same result.

**`battle_end`**: `{..., "type":"battle_end", "result":"win"|"loss"|"tie"|"forfeit"|"unknown"}`. Read from
the result or forfeit screen, not from the log. `forfeit` means the opponent forfeited: the screen names no
side and the controller never forfeits (CT-9). Before it, the controller sends an `events` message with
every row it could still read after the last request, and the `end` event; a final turn it could not read
is simply missing (section 7 item 5, S8-5).

**Restart (0.7, S8-2).** When CG restarts (a new process, a new `Session`), the controller sends the battle
again from `battle_start` with the same `battle` tag: the events, fallbacks and requests in their places, as
first sent, with the picks in `battle_start.picks` when known. Requests that were already answered are
marked:
```
{..., "type":"preview_request", "replay": true}
{..., "type":"decision_request", "seq": 7, "kind":"turn", "replay": true, "played": ORDER}
```
`played` is the order the game took for that request (CG's answer, or the controller's own fallback); it is
left out when not known, and also when the controller is not sure its tap registered (rule 31, S10-4). A request with `played` implies `replay`. CG records `played` as our choice and
does not ask its Player; it answers with that order, `"replayed": true` in `notes`. Without `played`, CG uses
the answer it gave before if it has one (a session that did not restart), else our choice for that request
is unknown, as for a fallback without an order (rule 31), and the reply is `{"seq":N,"replayed":true}` with
no order. A replayed `preview_request` may carry `"played":{"picks":[i,j,k]}`, read like
`battle_start.picks`. It is answered from `battle_start.picks` or `played`, else from CG's earlier
answer, else with `{"replayed":true}` and no picks (they then come from the log, rule 32). The controller
ignores every answer to a replayed request. The request after the replayed ones is a live request again.
Unmarked requests are read as in 0.6: a request CG has answered before gets the same answer, otherwise its
Player is asked. Marked or not, nothing is applied twice: `battle_start` rebuilds the Battle from nothing,
and a request with an older `seq` than the latest, without a new `battle_start`, is not applied.

**`status`** (0.8, S10-5): `{"type":"status"}`, optionally with `"battle"` (and `v`). Not part of a battle:
it may be sent at any time, in either transport, changes nothing and is not written to the `log_dir` record.
It is answered as section 3 says.

Optional, never required: `screen_offer` inside a `decision_request`, listing the move rows and switch
targets the screen showed when the controller happened to read them. CG uses it only to log a disagreement
with its own legal set. The game's move list does not grey out a move barred by Disable, Encore, Taunt,
Torment, Imprison or a Choice lock (or Gorilla Tactics), so a listed move of ours outside the legal set for
one of these is expected (0.10): it is not an anomaly, and the reply's `notes.screen_offer_barred` lists it
(`[{"move": id, "by": "disable"|"encore"|"taunt"|"torment"|"imprison"|"choice"}]`). Every other
disagreement is an anomaly (`session`). One exception (X7): while our Pokémon is transformed, `screen_offer` may be
`{"moves":[ids in screen order], "ability": id}`, and the Battle takes its copied moves and ability from
it, because the log names neither.

## 3. Messages from CG to the controller

The entry point is `champions_gym.live.Session(player="tower", seed=0, log_dir=None)`: `handle(message)`
takes each message of section 2 (a dict or JSON text) in order and returns the answer below, `None` when a
message has none, or `{"error": ...}` for a message it cannot read (it never raises). As a process,
`python -m champions_gym.live --player tower [--seed N] [--log-dir D]` reads one message per line on stdin
and writes exactly one line per input line on stdout (`null` when there is no answer). `player` is a
built-in player's name or an object with `teampreview(battle)` and `choose_move(battle)`.

**Threads (0.8, S9-6).** A Session may be made on one thread and used from any other, one call at a time.
Calls from several threads at once are serialised: each waits for the one under way (a lock held for the
whole call, a Python Player's choice included; the Player is called on the calling thread). No call
raises because of the thread it comes from. The same holds for the objects a live user touches through the
Session: the `Battle` handed to a Player, `champions_gym.tensors(battle)` and `RustPlayer`. `BatchEnv` (the
training environment) may also be used from any thread, one call at a time; a call made while another
thread's call is under way raises an ordinary `RuntimeError` ("Already mutably borrowed"). CG before 0.8
(package 0.2.0) panicked on any call from another thread than the one that made the object.

**Picks** (answer to `preview_request`): `{"picks":[4,1,2]}`: indices into `own_team`, lead first. A
Player's notes go in `notes` as on an order (a `lookahead` with a scorer: `notes.search`, below).

**Order** (answer to `decision_request`):
```
{"seq": 7, "order": {"kind":"move","move":"earthquake","mega":false}}
{"seq": 7, "order": {"kind":"switch","mon":"garchomp"}}
```
A move is named by id, a switch target by species id. CG always writes `mega`; where CG reads an order
(`refused`, `fallback`, `played`) `mega` may be left out and means false (S8-3). The controller maps these to a screen row or a party
entry. `notes` (free JSON for the run record and the dashboard) may accompany an order; CG's carry `action`
(0..10), `legal` (the legal actions), `player`, `kind`, `turn`, and `repeated`, `replayed`, `replaced`,
`last_resort`, `screen_offer_barred` or `screen_messages` (0.10, section 2) when they apply. When the Battle allows nothing, CG still sends an order, marked
`"last_resort": true`. Picks given in `battle_start` are answered `{"picks":[...],"notes":{"given":true}}`.
Every picks or order reply (a replayed reply without an order too) carries in `notes` the running counts
`anomalies` and `corrections` (0.8, S10-5): the lengths of the lists the `status` answer gives.

**Status** (answer to `status`, 0.8):
```
{"status": {"battle": "b-20261117-0042", "held": true, "ended": false, "restarts": 0, "messages": 41,
            "open_request": {"seq": 7, "kind": "turn"},
            "anomalies": [{"source": "builder", "at": 120, "what": "..."}],
            "corrections": [{"at": 88, "what": "..."}],
            "player": "tower", "player_status": null, "contract": "0.10", "version": "0.4.0"}}
```
`battle` is the battle the Session holds (null before any `battle_start`); `held` is false when the query
named another battle. `open_request` is null when none is open; its `kind` is `preview`, `turn` or
`replace`. `anomalies` (`source`: `builder`, `session`, `internal`, `python`) and `corrections` (picks
put right, rule 32; our recorded choice put right, rule 31) are the same lists as `Session.anomalies` and
`Session.corrections`. `contract` is the version CG speaks, `version` the package version. `player_status`
(0.9) is what the Player reports of itself (its optional `status()`; null for a built-in player); for the
model player see "Model player" below.

If CG cannot answer in time, the controller acts on its own fallback and tells CG what it did with a
`fallback` field on the next `events` message: `{"seq":N,"order":ORDER,"reason":"..."}`. When the game chose
for us and the order could not be read, `order` is left out: `{"seq":N,"reason":"..."}` (LV5Q-1); the
turn's rows still show what was done. When the team brought differs from CG's picks (the runner overruled
them, or chose without CG), the fallback is `{"picks":[i,j,k],"reason":"..."}` with no `seq` (0.7, S8-1),
on the first `events` message after the preview. A later preview fallback may follow at any time in the
battle when the controller learns the three brought better (0.8, S10-3): it replaces the picks if it holds
the lead first and every own Pokémon that has entered so far; otherwise it is an anomaly and the picks held
stay. Send it as soon as it is known (a party screen read), not only when the Pokémon enters (rule 32). `fallback` may be one object or a list (0.7, S8-3); a list
applies in its order, all before the message's events, as if each were sent alone on an empty `events`
message just before it. Each fallback is sent once, on the first `events` message after the request it
answers. When the controller is not sure a tap registered (the screen did not confirm it), it sends a
fallback without an order for that request (`{"seq":N,"reason":"tap not confirmed"}`), before the next
request: as an `events` message with no events if the next message would be a request (rule 31).

The entry point's arguments (0.7, S8-10) are keywords a config can give: `player` (a built-in name: `random`,
`max_damage`, `tower`, `best_matchup_max_damage`, `disciplined`, `endgame`, `pilot_encore`, `pilot_weather`,
`pilot_hazard`, `pilot_priority`; or `"module:attr"`, a class or factory called with `player_args`; or a
Player object), `player_args` (a dict), `seed`, `log_dir`. An unknown player fails when the Session is made.
Keywords CG does not know yet are ignored and listed in `Session.ignored_options`. The process takes the same
as `--player`, `--player-args JSON`, `--seed`, `--log-dir`. The `log_dir` record of a battle is closed at its
`battle_end`.

**Model player (0.9).** A neural network plays through `player: "champions_gym.neural:load"` with
`player_args: {policy: "pkg.mod:Factory", checkpoint: "...", device: "cpu", fallback: "tower", log_dir: "..."}`
(`docs/neural-player.md`); no controller code changes between models. CG's shell around the model applies
the legal mask, falls back to a built-in player when the model fails or is too slow, and keeps a decision
record `<log_dir>/<battle tag>.neural.jsonl` beside the Session's `<battle tag>.jsonl`. Each order reply it
answers carries `notes.model`:
```
"notes": {..., "model": {"fallback": false, "ms": 7.4, "reused": false, "slow": false, "value": 0.21}}
```
`fallback` is false or the reason the fallback answered (the reply is still a legal order); `ms` the model's
time; `reused` the scores of the refused request before were reused; `slow` the call took longer than its
limit. `status.player_status` holds the model's id and hash, the checkpoint, the contract check (`layout_ok`,
`mismatch`, `allow_mismatch`), the fallback player, counts for the battle and in total (`decisions`,
`fallbacks`, `fallback_reasons`, `slow`, `reused`, `observed`, `ms_median`, `ms_max`) and
`handed_to_fallback` (false, or why the rest of the battle is the fallback's).

**Player hooks (0.9).** A Player object may have these; the Session calls each one it has, and a failure in
one is recorded as an anomaly (`python`), never raised:
- `new_battle(tag, resend)`: at a `battle_start` it accepts. `resend` is true when it is the battle held,
  sent again from the start (a restart).
- `battle_end(result)`: at `battle_end`, with its `result`.
- `observe(battle, action, how)`: for each request answered without asking the Player (a replayed request,
  one with `played`, picks given in `battle_start`, or a request repeated from the Session's record after a
  resend): `battle` is the Battle as it was at that request (preview: before any picks), `action` the action
  played (0..10, or 11..70 at preview; None when unknown) and `how` one of `played`, `given`, `repeated`,
  `unknown`. A Player with memory takes the step it would have taken when asked, so its answers after a
  restart are the answers it would have given without one.
- `status()`: a JSON object for `status.player_status`.
- `decision_notes()`: a JSON object for `notes.model` of the reply to the request it was just asked.
A fallback the controller reports, and our recorded choice that the log puts right (rule 31), are not
passed to the Player: they change the Battle, which the next request shows.

**Search notes (0.10).** An order reply answered by the built-in `lookahead` carries its search in
`notes.search` (other players' replies have none; it is absent when no search ran: one legal action, no
State, or a repeated or replayed reply):
```
"notes": {..., "search": {"ms": 41.2, "steps": 5230, "depth": 2, "world_count": 10,
  "actions": [{"action": 4, "order": {"kind":"move","move":"earthquake","mega":true}, "score": 3.1}, ...],
  "chosen": 4,
  "worlds": [{"id": "c013-d0-r0", "weight": 0.1,
              "three": [{"mon": "garchomp", "shown": true, "item": "choicescarf", "ability": "roughskin",
                         "nature": "jolly", "points": [2,32,0,0,0,32], "moves": ["earthquake", ...],
                         "given": false, "build": "exact", "passed_over": 0,
                         "reasons": {"move": 0, "item": 0, "mega_stone": 0, "ability": 0, "choice_lock": 0,
                                     "entry": 0, "leftovers": 0, "life_orb": 0, "rocky_helmet": 0,
                                     "sitrus_berry": 0, "focus_sash": 0, "speed": 0, "damage": 0,
                                     "item_clause": 0},
                         "dropped": []}, ...],
              "theirs": [{"kind":"move","move":"flamethrower","mega":false}, {"kind":"switch","mon":"rotomwash"}, ...],
              "matrix": [[1.5, -4.0, ...], ...], "scores": [3.1, null, ...]}, ...],
  "table": {"from": "builds", "sightings": 5919, "dated": 410, "first": "2026-12-02", "last": "2026-12-05",
            "filter": "recent=500", "seenweight": null, "seen": 0},
  "item_shares": [{"mon": "glimmora", "slot": 0,
                   "items": [["focussash", 0.55, 0.547], ["glimmoranite", 0.36, 0.36], ["airballoon", 0.09, 0.093]]},
                  ...]}}
```
`ms` is the time the decision took, `steps` the engine steps the search took, `depth` its depth and
`world_count` the number of worlds. `actions` are our legal actions searched, each with its order as CG
writes it and its final score (the worlds' weighted mean; null when none, as for actions not searched to the
full depth); `chosen` is the action sent. Each world is one guess of the opponent's three, in the order of
the engine State's team (those entered first, the lead first), and of their builds. Every build is complete
(CG 0.9.0.dev6): four moves (fewer only when the species has fewer legal moves: Ditto), an item, an ability, a
nature and stat points within the ruleset, none against what it revealed; `item`, `ability`, `nature` and
`points` are null only where the caller supplied the build (`oracle=1`, `sets=`: the Battle's values are used).
`given` is true when the build was not drawn (the caller supplied it, or the fill made it); `build` says how it
was made: `given` (supplied by the caller), `exact` (a build of the table that agrees with every reveal),
`matched` (no build agrees with the revealed moves, so one that agrees by function: a damaging move for a
damaging move of its type, a non-damaging move for a non-damaging one; lookahead option `movefix`), or
`generated` (the fill: no build agrees even by function, or the species has none); a matched build carries
`movefix`, the moves swapped, each `{"out": "flamethrower", "in": "heatwave"}`; a build short of something (a
builds file's set with three moves or no item) completed by the fill carries `"topped": true`. Readers take
`build` as a string whose values may grow;
`passed_over` counts the builds the draw preferred that a reveal or an evidence check now excludes, by kind in
`reasons` (`move`, `item`, `mega_stone`, `ability` are reveals, `item_clause` the item clause). The evidence
checks: `choice_lock` (it chose two different moves in one stay: no Choice item), `entry` (it came in without
the announcement that build's ability or item makes on entry, such as Intimidate, a weather or terrain setter,
Pressure or Air Balloon), `leftovers` (it ended a turn on the field below full HP with no Leftovers row),
`life_orb` (its damaging move took HP and no Life Orb row came; after a move with secondary effects a Sheer
Force build passes), `rocky_helmet` (our contact move took HP from it and no Rocky Helmet row came),
`sitrus_berry` (it was on the field at 48% HP or less with no Sitrus Berry row), `focus_sash` (our move's
first hit took it from surely full HP to 0 with no Focus Sash row), `speed`
(its place in a turn's order against our known speed, where every speed the build can have there is on the
other side of ours; from CG 0.9.0.dev13 also a turn where its plain move came first and ours, a plain move of
the same priority, was stopped before acting: it fainted, flinched or could not move) and `damage` (CG
0.9.0.dev13: a damaging hit between the actives that the build could not deal or take by CG's damage
estimate over the whole roll range; such a build is down-weighted in the draws, not excluded, unless the
lookahead option `damage_hard=1`, so `reasons.damage` counts only under that option). They are recorded only while the battle has had no gap, `unread` row or anomaly: from the
first one on, nothing for the rest of the battle, since an unread row may hide a Magic Room or Gravity
(lookahead options `checks`, `choice_lock`, `entry`, `leftovers`, `life_orb`, `rocky_helmet`, `berry`, `sash`,
`speed`, `speed_one`, `damage`). Readers
take `reasons` as an object whose keys may grow. `dropped` names the evidence facts set aside for that Pokémon
because no build that agrees with its reveals passed them all (from 9 Dec 2026 the fewest that leave one):
`choice_lock`, `entry:intimidate` (one per announcement), `speed` once when any of its turn-order facts was set aside (no build passes it and none
can be repaired), and `damage` (CG 0.9.0.dev13) when no build that passes the other checks explains every
hit; usually empty. Until 9 Dec 2026 the item-effect facts `leftovers`, `life_orb`, `life_orb_sf` (the Life
Orb fact after a move with secondary effects), `rocky_helmet`, `sitrus_berry` and `focus_sash` could be
named too; now they are never set aside: the build is drawn and its item replaced (`replaced` below). With damage facts in use a member carries `damage`: `{"facts": 2, "down": 37, "fails": 0}`,
its facts in use, how many of its candidates they down-weighted (or excluded), and how many the build drawn
fails (null when the build was not drawn from the table). From CG 0.9.0.dev11: `replaced`,
`{"item": "focussash", "why": "item_clause"}`, when the build drawn held an item another of theirs had (while
items cannot have changed hands) or a teammate drew in the same world, and no build left kept to Item
Clause, so its item was replaced by another (option `clause`; never noted when the item stays); from 9 Dec
2026 also when no build passed an item-effect fact, `why` naming it (`sitrus_berry`, `leftovers`,
`life_orb`, `rocky_helmet`, `focus_sash`; the new item agrees with every fact); and
`can_mega` on a build holding its own Mega Stone that has not Mega Evolved: false once another of theirs
has (it keeps the stone, in its base form). The id is
`c<the three preview indices>-d<draw>-r<builds passed over in all three>`: a world keeps its id from one reply
to the next until a reveal replaces one of its builds, so an id that changed between replies marks a world
replaced. A build whose nature and Speed points `lookahead` repaired to fit the turn order seen (option
`speedfix`) carries `repaired`: `nature_before`, `points_before`, `nature`, `points` and `donor` (the stat
the points came from, or null), and from CG 0.9.0.dev13 `item_before` and `item` when no nature and points
fitted and the repair gave it a Choice Scarf (option `scarf`; points a repair frees go to HP with `speedhp`); the world's id then ends in `-s` and four hex digits that change with the
repair. A world with a matched build (`movefix`) has an id ending in `-m` and four hex digits that change with
the swaps (after the `-s` part when both). `theirs` are the opponent's choices in that world (null where it does not choose), `matrix[i][j]`
the one-turn score of our action `actions[i]` against `theirs[j]` (null where the step failed) and `scores`
the world's final score per action. `closed` lists the actions a rule mask closed at this request, each
`{"action": 2, "rule": "null_move"}` (an empty list with the rules off); closed actions are not in `actions`.
`table` (CG 0.9.0.dev9) says what the build table the worlds draw from was made from: `from` is `builds` (the
`builds=` file), `pool` (the pool in use) or `shipped` (the shipped pool); `teams` (a pool, or a builds file
that is a list of teams) or `sightings` (a builds file of species: each set's `count`, or its `dates`) counts
what was read after the date filter, `dated` how many of those carry a date, `first` and `last` the date range
(null when none is dated), and `filter` the lookahead options `recent`/`since` when given. `seenweight` (CG
0.9.0.dev13) is the lookahead option of that name, the weight of one live sighting (default 5 since 0.9.0.dev15, 1 before; null when the
table is a `builds=` file, which ignores it), and `seen` the sightings counted on top of the teams: per battle
recorded in a `pcsa-ladder` team's `brings`, each member brought (0 with `seenweight=0` or no `brings`; README
"Weighted teams, build alternatives and brings"). `item_shares` (CG
0.9.0.dev9, with `worlds` 2 or more) lists each opposing Pokémon whose builds were drawn (`mon`, its preview
`slot`): per item `[item, share across the worlds, share in the table]`, the worlds' share weighted by the
worlds' weights over the worlds holding it, the table's by count among the builds that pass its reveals,
evidence checks and Item Clause against items another of theirs showed (`""` is no item); items by the table's
share, largest first. The draws keep each build's share across the worlds within about one world's weight of
its count share (other members' items, Item Clause within a world, can move a few draws).
With the lookahead option `theirmega` below 1 (CG 0.9.0.dev14; default 0.3) each world also carries `holders`,
its Mega Stone holders (a member that Mega Evolved, or whose item shown, else whose build, is a Mega Stone of
its species), and `theirmega`: true when its weight was multiplied by the option (its three does not hold
exactly one holder), false when another world's was and its own weight was only renormalised, null when the
rule did not act on the worlds drawn with it (no world, or every world, holds exactly one, or those holding
one weigh nothing). At team preview with `previewdraws` above 1 each draw is weighted on its own, so one
draw's worlds can be null while another's are true or false. With `theirmega=0` the worlds without exactly
one holder are left out, so `world_count` is smaller. The team preview's worlds (below) carry the same two
fields.
With a scorer and the lookahead option `rewardmix` W above 0 (CG 0.9.0.dev15; contracts/SCORER.md 0.8 section
2.1 step 6) each line end's value is (1 − W) × the scorer's value + W × the line's built-in reward put on the
scorer's scale, so `score` and `matrix` hold mixed values; each action then also carries `score_scorer` and
`score_reward`, the two parts of its `score` on the scorer's scale (`score` = (1 − W) × `score_scorer` + W ×
`score_reward`; both null where `score` is), each world `scores_scorer` and `scores_reward` beside `scores`,
and `scorer` carries `rewardmix` and `rewardscale`. A world's `value` stays the scorer's. With W = 0 none of
these keys is written.
Numbers are finite; no NaN is written.

**Team preview's search notes (CG 0.9.0.dev7).** With a scorer (`player: "lookahead@..."`,
`player_args: {"scorer": ...}`) the team preview is chosen by the scorer (contracts/SCORER.md section 2.2) and
the picks reply carries its `notes.search`, told apart by `"preview": true`: `options` (each of our threes with
a lead, `picks` and `mons`, its `score`, `mean` and `worst`), `chosen` and `picks`, `worlds` (each of their
threes with a lead: `id` such as `c013-d0-r0-l1`, `weight`, `used`, `lead`, `three` with members as above),
`matrix` (option by used world), `world_count`, `answered_by`, `reason`, `ms`, and `scorer` (`positions`,
`worlds_used`, `worlds_available`, `budget_stopped`, `previewms`, `obs_ms`, `scorer_ms`, `blend`, `scale`).
It takes up to `previewms` (lookahead option, default 5000 ms) to build plus the scorer's time; CG sets no
deadline of its own, so the controller waits up to its own preview deadline. A preview the scorer could not
answer is answered by the matchup preview with `{"answered_by": "fallback", "reason": "preview: ..."}`.
Without a scorer a picks reply has no `notes.search`, as before.
Two rules of the owner (CG 0.9.0.dev14, 7 Dec 2026) cut their worlds at team preview, the turn search
unchanged: `theirlead` (default `grimmsnarl+ninetales+ninetalesalola`, `none` off) keeps, when a listed
species is among their six, only the worlds it leads (any listed one present); then `previewmega` (default
1, 0 off) leaves out the worlds whose three holds no Mega Stone holder. A rule that would leave no world,
or only worlds of weight 0, changes nothing. The worlds left keep their weights (they need not sum to 1), so `worlds` and
`worlds_available` hold only those. With the option on, the notes carry `theirlead`: null when it removed
nothing, else `{"leads": [species ids present], "removed": N}`, and `previewmega`: null or the number of
worlds removed (after `theirlead`).
With `previewplayouts=1` (contracts/SCORER.md 0.6, section 2.3) the preview then plays our options out to
the end of the game with the scorer as both sides' policy, and its notes gain `playouts`: the rounds, playouts
per option, each option's results, the options left, positions, calls and times, and why it chose (SCORER.md
section 9); `chosen` and `picks` are then the playouts' answer, and `previewms` bounds the whole preview, the
scorer's time included (pcsa: 25000).

## 4. Events

Every event has `k` (kind). Fields in brackets are sent only when the row showed them. `side`, `mon` in
brackets means the row may name no Pokémon; section 5 says how the builder fills it.

### From the controller's own screens (not log rows)

| k | Fields | When |
|---|---|---|
| `turn` | `n` | a new turn began. Sent for every turn of the game, including turns where the game shows no action screen because our Pokémon is locked into a move, charging or recharging: the log screen shows one page per turn headed "Turn N", so when the heading jumps the controller pages back, reads each missed turn and sends `turn` and that turn's rows in order. |
| `gap` | `what` (`turn`, `rows`), [`n`] | rows of the battle were not read: a whole turn (`what: turn`, with its number) or part of a page. CG keeps building and marks the Battle as incomplete from that point. |
| `refused` | `order` | the game refused our choice (mirrors `decision_request.refused`) |
| `end` | `result` | the battle ended (mirrors `battle_end`) |

### From log rows

| k | Fields | Row |
|---|---|---|
| `enter` | `side`, `mon`, [`forced`: true when dragged in] | "Go! X!", "TRAINER sent out X!". Carries no HP. |
| `withdraw` | `side`, `mon`, [`pivot`: true] | A Pokémon was called back. `pivot` is set for the wording the game uses after U-turn, Volt Switch, Flip Turn, Parting Shot and the like. |
| `move` | `side`, `mon`, `move`, [`priority`: signed], [`called_by`: move or ability id] | `Move:` row. `priority` when the row category showed `+N` or `-N Priority`. `called_by` is the move that called this one (Metronome, Sleep Talk, Copycat) or the ability that did (Dancer, Magic Bounce) (X4); the phone does not show it, so it is left out and the builder takes the caller from the row before (rule 29, LV5-8). Still read when sent. |
| `prepare` | `side`, `mon`, [`move`] | the charging turn of a two-turn move |
| `cant` | [`side`, `mon`], `reason` (a status, condition, move or ability id; `recharge`; `nopp`; `other`) | a Pokémon could not move. An ability id when its own ability stopped it (Truant). "X cannot use MOVE!" (another Pokémon's Damp, Dazzling, Queenly Majesty, Armor Tail) names X, the Pokémon that could not use the move, with the move id as `reason`, after the holder's `ability` row (rule 30, LV5Q-2). "But there was no PP left for the move!" names nobody: `reason` `nopp` with no `side` and `mon`, right after the `move` row it is about (rule 1, LV5Q-2, LV5-9). An `ability` event for an ability comes just before a `cant`, `fail` or `blocked` it caused. |
| `protect` | `side`, `mon` | "X protected itself!" |
| `miss` | `side`, `mon` (the Pokémon that avoided the attack) | "X avoided the attack!" |
| `fail` | [`side`, `mon`], [`reason`] | "But it failed!" `reason` only when the row itself says why: `hpfull` ("X's HP is full!"), or the id of the move, ability, item, status or condition named (X1). |
| `result` | `how` (`super`, `extreme`, `resisted`, `mostly_ineffective`, `immune`, `ohko`), [`side`, `mon`] | effectiveness rows. Only the immune row names a Pokémon. |
| `hits` | `n` | "The Pokémon was hit N times!" |
| `crit` | (none) | "A critical hit!" (game version 1.3.0 and later): a nameless row after the hit's HP row and its effectiveness row, before a secondary effect's row (0.10). A multi-hit move may write one per critical hit; any number is read. |
| `hp` | `side`, `mon`, `dir` (`lost`, `restored`), own: `before`, `after` (numbers); opp: `before_pct`, `after_pct` | `HP Lost:` and `HP Restored:` rows. No max HP, no cause. |
| `cause` | `effect` (the mechanic when the wording names one alone: `sandstorm`, `brn`, `psn`, `stealthrock`, `spikes`, `recoil`, `leechseed`, `curse`, `wish`, `healingwish` (Lunar Dance too), `saltcure`, `futuresight`, `pain_split`, a trapping move's id; otherwise the wording: `energy_drained`, `hp_restored`, `crashed`, `was_hurt`, `lost_some_hp`), [`side`, `mon`], [`of`: side and mon] | a row that says why HP changed: weather, a hazard, poison, burn, recoil, a crash, Leech Seed, "had its energy drained", "had its HP restored", "was hurt!", Pain Split |
| `pp` | `side`, `mon`, `move`, `lost` (number) | "X lost N PP from MOVE!" (Spite, Eerie Spell) |
| `faint` | `side`, `mon` | `Fainted:` row |
| `status` | `side`, `mon`, `status` (brn par slp frz psn tox), [`effect`] | a status began. `effect: "slept_and_restored"` for Rest's row. |
| `cure` | `side`, `mon`, `status`, [`item`] | a status ended |
| `volatile` | `side`, `mon`, `effect`, [`detail`: a move id or a number] | a condition began or its shown count changed (Substitute, Encore, Taunt, Leech Seed, confusion, a trapping move, Disable, Smack Down, a Perish count with `detail` N, `endure` for "braced itself", `type_power_rose` with the type as `detail`: Flash Fire is `fire`) (X8) |
| `volatile_end` | `side`, `mon`, `effect` | a condition ended (includes Illusion wearing off) |
| `volatile_hit` | `effect`, [`side`, `mon`] | a condition acted (the Substitute took the hit, "hurt itself in its confusion", "endured the hit"). Effect ids: `substitute`, `confusion_self_hit`, `endured_hit`, `confusion` ("X is confused!" before it acts), `attract`. |
| `boost` | `side`, `mon`, `stats` (a list; one row can name several), `by` (signed) or `to` (a stage, -6..6; 0.10) | a stat stage changed by `by`, or set to `to`: "X cut its own HP and maximized its Attack!" (Belly Drum) and "X maxed its Attack!" (Anger Point, after its `ability` row) are `to: 6` (`-6` under Contrary). Accuracy and evasion included. |
| `boost_limit` | `side`, `mon`, `stats` (a list), `dir` (`up`, `down`) | "X's STAT won't go any higher / lower!" |
| `boost_reset` | [`side`, `mon`], `what` (`all`, `negative`, `positive`, `copy`, `swap`, `invert`), [`of`], [`stats`] | Haze (no Pokémon named: both sides), Clear Smog, White Herb (`negative`), Psych Up (`copy` with `of`), Heart Swap, Power Swap, Guard Swap (`swap` with `of`, and `stats` for Power Swap and Guard Swap), Topsy-Turvy (`invert`). `positive` is reserved: CG's engine never writes it. Speed Swap, Power Split and Guard Split change stats, not stages, and are `once` rows (X2). |
| `blocked` | `effect` (what did the blocking), [`side`, `mon`], [`what`] | something was prevented: a stat drop, a status or priority move by terrain, Berries by Unnerve. `effect` is `unnerve` (with `what: berries`, no Pokémon), `stat_drop` (an ability stopped a stat drop and the row names no cause), or the id of the ability, item, terrain, side effect or condition that blocked; `what` is the id of the thing blocked when the row names it (X6). |
| `ability` | `side`, `mon`, `ability` | `Ability:` row, or a plain sentence that names an ability (Pressure, Mold Breaker) |
| `ability_change` | `side`, `mon`, `from`, `to` | `Ability Changed: X: OLD → NEW` |
| `item` | [`side`, `mon`], `item`, `what` (`activated`, `used`, `removed`, `received`, `found`), [`of`] | `activated`: a `Held Item:` row, which does not say whether the item is spent. `used`, `removed`, `received`: plain rows that say so (Focus Sash, Air Balloon popped, Knock Off, Red Card). `found`: Frisk and Harvest. A Gem's row names only a move, so it has no side or mon. "X stole and ate its target's BERRY!" (Bug Bite, Pluck) is `removed` with `of` = X and no side or mon; X's `Held Item:` row for that Berry names X only (rule 28, LV5Q-5). Trick's "X obtained ITEM." is `received` on X with no `of` (rule 23, LV5Q-4). |
| `mega_stone` | `side`, `mon`, `stone` | "X's STONE is reacting to TRAINER's Omni Ring!" |
| `mega` | `side`, `mon`, [`form`] (species id of the Mega) | `Mega Evolution:` row. `form` is left out when the species has more than one Mega: the row does not say which. |
| `form` | `side`, `mon`, `form` | any other form change (Disguise busted, Zero to Hero) |
| `transform` | `side`, `mon`, `into` (species id) | "transformed into X" |
| `types` | `side`, `mon`, [`type`], [`lose`], [`add`] | "X transformed into the T type!"; `lose` for a type burned out or used up (Burn Up, Double Shock); `add` for a type added to the others (Forest's Curse, Trick-or-Treat) (X3) |
| `weather` | `weather` (id), `what` (`start`, `end`) | weather began or ended. The row names no setter. |
| `field` | `effect` (terrain or room id), `what` (`start`, `end`) | a field-wide effect |
| `side` | `side`, `effect` (hazard, screen, Tailwind, Safeguard, ...), `what` (`start`, `end`, `acted`), [`mon`] with `acted` | a side effect began, ended, or acted on a Pokémon coming in (Sticky Web) |
| `once` | `effect`, [`side`, `mon`] | a one-off announcement with no other kind (Perish Song's "all Pokémon that heard the song": `perishsong`; Struggle's "no moves left": `no_moves_left`; Chilly Reception's line; Destiny Bond taking the attacker down: `took_attacker_down`, followed by that Pokémon's `hp` row; Skill Swap: `skillswap`, followed by one `ability_change` per Pokémon; Future Sight and Doom Desire: `futuresight_start` naming the user when the move is used, and `futuresight` naming the target when it lands (two different sentences on the phone; the landing's row is the cause of the HP row after it, with no `cause` row, LV5Q-3); Trick and Switcheroo: `trick` naming the user ("switched items with its target!"), followed by a `received` row per Pokémon that got an item (LV5Q-4); `speedswap` and the two Splits; a charge of power) (X9, X10) |
| `revive` | `side`, `mon` | Revival Blessing |
| `unread` | `text`, [`category`] | a row the controller could not map (rule 4) |

## 5. What CG's Battle builder derives

These are done by CG from the event list, by the same code in training and live. The controller does none
of them.

1. **Nameless rows.** `fail`, `hits`, `result`, `crit`, a nameless `once`, `blocked` or `cant`: the row belongs to the
   most recent `move` event above it (its user, and the Pokémon it was used on). A nameless `cant` `nopp`
   right after that `move` row undoes it as a use (no lock, Choice lock or last move) and leaves the move
   with no PP. A nameless
   `volatile_hit` ("It hurt itself in its confusion!") belongs to the last Pokémon named in a row above
   it, which is the confused one, not the last to move.
2. **Cause of an HP change.** An `hp` event takes the nearest `cause` event beside it in the same step; with
   none, the cause is the most recent `move`.
3. **Who set a weather, terrain or side effect.** The Pokémon of the most recent `ability` or `move` event
   above the row.
4. **A stat at its limit** (`boost_limit`) is tied to the most recent `move` or `ability` above it.
5. **Weather, terrain, room and screen turns.** The Battle counts turns from the `start` row. An `end` row
   ends the effect; a new weather replaces the old one and restarts the count. The game writes no
   "continuing" row and never says how many turns remain.
6. **PP.** A move's use is never shown as a PP change. The Battle counts uses per move from `move` events (two per use while an opposing
   Pressure has been shown), against the move's maximum in the Champions data, and subtracts what a `pp` row says was lost.
7. **Items.** Our own items are known from `battle_start`; the opponent's only from events. `item` with
   `what: activated` is resolved from a table in CG's data: an item that is spent when it acts (a Berry,
   Focus Sash, White Herb) is marked gone; one that is not (Leftovers, Rocky Helmet, an Air Balloon's
   entry line) is marked shown.
8. **Own HP as percent** (rule 8). Entering Pokémon have no HP row: the Battle keeps the percent it last
   held for that Pokémon (100 if never seen).
9. **Switches.** `withdraw` then `enter` on a side is a switch. `withdraw` with `pivot` is a pivot move's switch,
   normally after that side's `move` in the same turn (accepted without one: the Move row can be lost); the `replace` decision for our side comes between the
   two. `enter` with `forced` and no `withdraw` is a drag (Red Card included). Eject Button's `item` row
   followed by an `enter` is a switch with no `withdraw` row.
10. **Locked moves.** Outrage and the like last two or three turns and the game does not say which. The
    lock is assumed to continue until a row shows otherwise (the fatigue confusion row, a different move,
    a switch). For our own side a `decision_request` of kind `turn` also ends it, because the game shows
    no action screen while we are locked.
11. **Silent effects of a known ability** (Regenerator, Natural Cure on switching out) are applied when
    the ability is known: ours always, the opponent's once shown.
12. **Layers and stat kinds.** Spikes and Toxic Spikes layers are counted from repeated `start` rows.
    `boost` covers accuracy and evasion as well as the five battle stats. A `boost` with `to` sets the
    stage whatever it was; one with `by` changes it, within -6..6.
13. **Mega form.** When `mega` has no `form`, it is the Mega of the stone in the `mega_stone` event just
    above; for our own side it is also known from the set.
14. **Illusion and Transform.** Rows under a disguise carry the shown name. When Illusion ends the active
    slot is re-addressed to the real Pokémon. A transformed Pokémon keeps its own name.
15. **Preview is a hint.** An opposing Pokémon that enters and matches none of the six preview species
    takes an unseen preview entry, and the Battle records a preview misread (CF-12).
16. **No withdraw row.** Baton Pass, Shed Tail, Emergency Exit and Wimp Out write none: the `enter` that
    follows is the switch (CF-2). Emergency Exit's and Wimp Out's `ability` row is their activation: it takes
    the holder off the field at once, as Eject Button's `item` row does (rule 9), so at a `replace` request
    between it and the `enter` the holder is out (a forced exit), and its action this turn, if it had one
    left, does not come (against a pivot move both sides switch). A holder that faints after the row and
    before the `enter` (Destiny Bond, recoil) fainted: its departure is not counted.
17. **Critical hits** (0.10). A `crit` row marks the move it belongs to (rule 1) as a critical hit in that
    side's record of the turn; several rows for one move mark it once. Nothing else the Battle holds
    changes because of it yet (the HP the move took, the largest hit, the estimates). A critical hit
    without a `crit` row (a battle logged before game version 1.3.0, or a row not read) is not guessed
    from damage.
18. **End of turn before a replacement.** A `decision_request` of kind `replace` that follows our faint or
    end-of-turn rows means the turn's end has passed: effects that expire at the end of a turn (Endure,
    a Yawn count, Throat Chop, a trap whose user left) are expired before the request is answered. A
    weather, terrain, room or side effect started by a Pokémon that came in after the end of the turn
    counts its turns from the next turn (X14). A `replace` request sent before the rows of its turn
    (LV5Q-7) is answered from what the Battle holds then: the legal set is the same (the active Pokémon is
    never a replacement; when our order that turn was a switch, the Pokémon it named is the one being
    replaced, though no row shows it yet), and the rows that follow are applied as they come: the faint, the expiries at
    the next `turn` event, the replacement's `enter`. The Battle at the next request is the same as with the
    request after the rows; only the Player's view at the replacement lacks that turn's rows, apart from
    what a `screen_messages` (0.10, section 2) gave its provisional copy. Our answer to a replacement does not change
    what we chose for the turn. A second `replace` request before any row
    (not a `retry`, not refused) replaces the Pokémon our last answer sent in; the one it replaced is offered,
    since it may have pivoted out, and the game refuses it if it fainted (LVA-2). In a turn we chose Revival
    Blessing the request may be the revival's choice or a replacement before we moved: fainted and healthy
    Pokémon are both offered and the game refuses the wrong kind (LVA-4); an answer naming a fainted one
    sends no one in. When no one else can be offered, the Pokémon taken to be on the field is (it was
    dragged out by Red Card, Roar or Dragon Tail in the unread rows). A refusal at a replace request holds
    for that screen (and a `retry` of it); a new replace request is a new question and may offer it again. In training CG asks replacements in
    this order too (`replace_before_rows`, the default): a seat's rows reach its Battle at its next `turn`
    request, and at the end of the game before `battle_end` (CG applies the final turn's rows, which the
    phone usually cannot read, section 7 item 5).
19. **Regenerator inferred.** A Pokémon known to have Regenerator gets a third of its HP back when it
    leaves, and that HP is marked as an estimate until its next HP row. For an opposing Pokémon whose
    ability is not yet shown, the next HP row after it returns corrects the Battle's HP (X11).
20. **A lock ends** also when the locked move misses, is blocked or the user hurts itself in confusion. A
    confusion caused by the other Pokémon's move during a lock turn does not end it.
21. **A partial trap ends** at the end of the turn in which the Pokémon that set it left the field, or at
    the end of the next turn if the trap's damage for this turn had already been dealt.
22. **Charge** ends when its holder next uses an Electric move (not one called by another move), and also
    when that move is stopped before it is used. For the opponent that second case is not shown, so their Charge is then marked uncertain.
23. **Item exchanges.** Trick and Switcheroo write their `once` `trick` row, then a `received` row per
    Pokémon that got an item; both active Pokémon gave theirs, so one named in no `received` row holds
    nothing. A theft (Thief, Covet, Pickpocket, Magician) writes one
    `received` row with `of`: the giver holds nothing. `activated` with `of` is another Pokémon's Berry
    acting on this one (Fling, Bug Bite, Pluck): it is `of`'s item that is gone (X13).
24. **Hidden trapping ability.** A switch the game refused stays unavailable while the same opposing
    Pokémon remains on the field, not only for that one request.
25. **Our own Illusion.** Rows about our disguised Pokémon carry its real name in training and are expected
    to on the phone, which shows our own party truthfully; the opponent's carry the shown name (rule 7) (X12).
26. **Healing Wish and Lunar Dance** write their row when the replacement comes in, even at full HP. Both
    arrive as `healingwish`, so the PP Lunar Dance restores is not credited.
27. **A delayed attack** (Future Sight, Doom Desire) landing is not its user's move that turn: the rows
    after it do not change what that user is charging, locked into or recharging from.
28. **A Berry eaten by another Pokémon** (Bug Bite, Pluck): `item` `removed` with only `of` (the eater)
    takes the Berry from the other active Pokémon; the eater's `activated` or `cure` rows for that Berry
    that follow, until the next `move` or `turn`, are not about the eater's own item.
29. **A called move without `called_by`.** A `move` row right after a calling move's row of the same
    Pokémon (Sleep Talk, Copycat, Metronome, Assist, Me First, Mirror Move, Nature Power) is the called
    move; one right after the same Pokémon's Magic Bounce or Dancer `ability` row is that ability's.
30. **An ability stopping another Pokémon's move.** A `cant` whose `reason` is a move id, right after the
    `ability` row of another Pokémon's Damp, Dazzling, Queenly Majesty or Armor Tail, is that move stopped
    (even where a condition shares the move's name, such as Taunt).
31. **A fallback.** The order in a `fallback` is what we chose that turn; with no order, it is unknown
    (Charge is then not ended by a move we could not use, and is marked uncertain). The turn's rows still
    show the move. A replayed request's `played` is our choice the same way, and a replayed request without
    one leaves it unknown. Our choice is used for three things only: Charge (rule 22), the Pokémon our
    switch named when a `replace` request comes before its rows (rule 18), and the order repeated to a
    `retry`. Everything else about our side comes from the rows. The rows win over the recorded choice
    (0.8, S10-4): our active's own `move` or `prepare` row (not a called move), a `cant` that names the move,
    or a switch by choice (a `withdraw` row, then the `enter`) to another Pokémon than our recorded switch,
    replaces it and is recorded as a correction (not an anomaly); an unknown choice is learnt from those
    rows without a correction. A recorded move followed by a switch is left as it is (Emergency Exit writes
    the same rows; the choice is not used once the rows show the switch). The rows come too late for the
    three uses: a `cant` for a reason other than the move names no move, and a `replace` request before its
    rows and a `retry` have no row yet. So a `played` or fallback order the game did not take is wrong in
    them, while an unknown one is the safer guess: send an order only when the game confirmed it.
32. **Picks from the log.** The three brought are known from `battle_start.picks`, a preview fallback, or
    CG's answer to the preview; with none of these, from what enters (lead first, then in order of first
    entry; until then the others are unknown, and no switch action goes to them). The log corrects held
    picks: when our first `enter` is not the first pick, the lead becomes the first pick (it swaps places
    with it when it was among the picks, else it takes its place); when an own Pokémon enters that full
    picks do not hold, it takes the place of the first pick not yet seen entering. Picks the log has not
    contradicted stay as they were: the rows (picks first, in pick order) and switch actions (switch to pick
    p is row p) follow the corrected picks from that `enter` on. A fourth own Pokémon after three have
    entered is still an anomaly. A preview fallback later in the battle (0.8, S10-3) replaces the picks
    when the log agrees with it (the lead is its first pick, every own Pokémon that entered is among them);
    the rows, the switch actions and an open request's legal set follow it from then on, a refused switch
    stays refused for its Pokémon, and it is recorded as a correction. One that contradicts the log is an
    anomaly and rule 32's picks stay. In training the picks are always given and never corrected.

## 6. What never appears

Because the game's log does not show it, no event carries: the damage roll; a Choice Scarf or any unrevealed
item or ability; the opponent's stats, nature, points or unused moves; PP left or spent by using a move; max HP; how many turns of sleep,
confusion, a trap, a lock, a weather or a screen remain; who attacked on a miss; who set a weather; the
cause of an HP change inside the HP row; the order two simultaneous effects were resolved in beyond the
order of the log.

CG's engine, when it produces events for training, obeys the same list.

## 7. Still to settle (before version 1.0)

1. (Settled in 0.10: critical hits are the `crit` row of game version 1.3.0. See sections 4 and 5.)
2. Rows never seen in the recordings, whose wording is still unknown: Electric and Misty Terrain, Gravity,
   Magic Room, hazard removal, our own side's screens, Tailwind and Safeguard on our side, items passed by
   Trick or Thief, a freeze, Forewarn. Each needs a recorded example before version 1.0.
3. (Settled: the effect ids are in section 4 under `cause`; also `volatile_hit` `endured_hit` and
   `volatile` `type_power_rose` with the type as `detail`.) A name damaged in reading is sent as the single
   nearest legal id (CT-15); with no unique nearest, the row is `unread`.
4. (Settled: turns come from the "Turn N" heading of each log page.) Still to confirm on a phone: that
   paging back with the arrows works mid-battle and older pages stay readable.
5. (Settled: the `gap` event.) Open: the battle's final turn. The log cannot be opened after the last
   move, so 542 of 548 recorded battles end without their final turn's rows. The Battle is then one turn
   short at `end`; the result still comes from the result screen. CG wants whatever rows were read after
   the last request in an `events` message (with `end`) before `battle_end` (S8-5), and needs nothing more.
6. (Settled, CT-9.) The wording of a tie is unknown.
7. Phone wording not yet recorded for rows the engine produces (ids LG-n): a Berry flung or eaten by Bug
   Bite or Pluck; an item taken by Pickpocket or Magician and whether an `Ability:` row precedes it; where
   White Herb and Air Balloon rows fall relative to Trick's "received" row; whether a disguised own
   Pokémon is named by its real name (rule 25); the 0.6 shapes taken from Showdown's sentences ("cannot
   use", "no PP left", "stole and ate", "switched items", "obtained", "took the Future Sight attack"), and
   whether the Damp holder's `Ability:` row comes first. None of the six 0.6 wordings appears in the
   controller's 549 recorded battle logs (LVA-3, 19 Nov); the controller sends the first phone recording of
   each. CG's emitter uses the order and fields of sections 4 and 5 until a recording says otherwise.
8. Known limits, where the log gives too little and the Battle can differ from the game until a later row
   corrects it: an opposing Illusion (the disguise's name is all that is shown); an unshown Regenerator or
   Natural Cure; an unshown trapping ability until the first refusal; a lock that ends while the Pokémon
   is already confused; Imprison against moves not yet seen.

## 8. Conformance

- CG: every recorded phone battle, converted to events, builds a Battle without error; and a battle played
  by CG's engine, emitted as events and read back, gives the same Battle as the one built alongside it.
- Controller: every one of the 306 recorded templates maps to a kind in section 4; every event it emits
  validates against section 4; nothing in section 6 ever appears; the share of `unread` rows is reported
  per battle.
