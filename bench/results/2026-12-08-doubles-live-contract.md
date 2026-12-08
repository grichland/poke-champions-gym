# Doubles plan, phase L3, first stage: the live contract and its message layer, gate run

Branch `doubles-c1` on top of commit `6a76b05`. A release build. Development desktop, other work running on it.

The stage adds `contracts/LIVE-DOUBLES.md` (contract 0.1: what a controller sends during a live doubles battle
and what Champions Gym answers), the message layer `env/src/doubles/live` (`spec.rs`, `message.rs`, `reply.rs`:
it reads and checks a message and checks a reply; it plays nothing) and the tool `doubles_session_check`, whose
section `contract` reads the contract file and runs every example in it through the message layer. No session
exists yet; nothing calls the message layer but its tests and the tool.

Decided by the owner and built so: a field the contract does not name is refused (`bad_field` with its path,
whatever its value); after a cut the reply names the cut and holds no orders and no picks; HP is read as in
singles; their six at preview are the species shown, in the order shown.

## What must be unchanged

The 49 logs of the previous gate (`2026-12-08-doubles-fours.md`: singles reference lines, doubles per-position
and per-seat lines, tapes, `doubles_seat_check`, `doubles_open_twin`, `doubles_expand_check`, the four-from-six
agreement, the Showdown tools' tests) are identical line for line, timing fields and the test runner's notices
aside.

## Tests

| What | Result | Before this stage |
|---|---|---|
| Rust, `cargo test --offline --release --workspace --no-fail-fast` | 144 test binaries, 1,032 passed, 1 failed, 5 ignored | 141 binaries, 999 passed, 1 failed, 5 ignored |
| Python with numpy, `pytest python/tests` | 237 passed, 2 failed | the same |
| `pytest tools/showdown/tests` | 60 passed | the same |

The failures are the three of the baseline. New tests: `env/tests/doubles_live_message.rs` (21),
`bench/tests/doubles_session_check.rs` (12). No existing test was changed.

## The contract section

`doubles_session_check --section contract --file contracts/LIVE-DOUBLES.md`: PASS.

| | |
|---|---|
| Spec | contract 0.1, 6 message types, 2 unsupported, 9 error codes, 27 shapes, hash `6716d37688cdb02c` |
| Examples in the file | 70: 30 read as valid, 18 refused with the error the file states, 22 replies |
| Counts that must be 0 | 19, all 0 (among them: an example whose verdict differs from its mark, a field of the spec the file does not mention, a table field the spec does not hold, the hash in the file differing from the code's) |
| Refused for a field the contract does not name | 3 examples (minimum 3): at the top level, in an offer position, in an order with the value null |
| Reply kinds with an example | all 8 (picks, orders, replayed, last resort, cut, stale, status, error) |
| Fields and values with an example | 153 of 153 |

## Deliberate breaks

Each made in a copy of the tree and built there; the files in the working tree had the same checksum before and
after.

| Break | Message tests | Tool tests | Contract section |
|---|---|---|---|
| The parser accepts every field it does not know | 4 of 21 fail | | FAIL: 3 verdicts differ, 0 of 3 unknown-field examples |
| The key check of an order is removed | fail | 4 of 12 fail | FAIL |
| A cut reply may hold orders | fail | fail | passes (reply examples are positive only) |
| A cut reply may hold picks | fail | fail | passes |
| A cut example in the file is given orders | pass | fail | FAIL |
| The three unknown-field examples are removed from the file | pass | fail | FAIL (0 of 3) |

## Known limits

- The contract section cannot see a reply check that accepts too much: its reply examples are all valid ones.
  The two test files cover those cases.
- The session that answers the messages, the line reader's use of the contract's HP rule on our side, and the
  answer to every request of a cut battle come in the later stages.
