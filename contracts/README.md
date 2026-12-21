# Contracts

The files in this directory are the versioned, normative interface specifications of Champions Gym
(CG). Each one fixes the data that crosses one boundary between CG and a caller: the messages of a live
session, the observation arrays a model reads, or the batches a scorer is asked about. A contract states
its own version; a change of the data bumps it, and both sides record the version they speak.

| Contract | Version | What it specifies | Implemented by |
|---|---|---|---|
| [LIVE.md](LIVE.md) | 0.10 | The messages a controller sends CG during a live singles battle and the replies CG sends back. It also defines what a Battle may contain: in training the engine emits the same events, limited to this list. | `battle` (`battle/src/event.rs`, `CONTRACT_VERSION`; `battle/src/live.rs`), the `emit` crate, `bindings/src/live.rs`, `champions_gym.live` (`Session`) |
| [LIVE-DOUBLES.md](LIVE-DOUBLES.md) | 0.1 | The messages and replies of a live doubles battle. It follows the shape of LIVE.md and lists every difference from it. | `env/src/doubles/live.rs` and `env/src/doubles/live/` (`spec.rs`, `CONTRACT`), `champions_gym.doubles_live` |
| [MODEL.md](MODEL.md) | 0.7 | The observation arrays, action numbering and masks a model receives at each decision of a singles game, and what it returns. | the `obs` crate (`obs/src/lib.rs`, `obs/src/layout.rs`), `champions_gym.obs`, `champions_gym.env`, `champions_gym.neural` (`MODEL_CONTRACT`) |
| [MODEL-DOUBLES.md](MODEL-DOUBLES.md) | 0.3 | The per-position observation and the actions of a doubles game (bring four of six, two Pokémon on the field per side). | `obs/src/doubles/` (`layout.rs`, `CONTRACT_VERSION`), `env/src/doubles/observe.rs`, `bindings/src/doubles.rs`, `champions_gym.doubles` |
| [MODEL-DOUBLES-OPEN.md](MODEL-DOUBLES-OPEN.md) | interface D2 | The perfect-information observation of the per-seat doubles mode: one observation per seat and decision, with both team sheets shown in full. It carries no version number; it is identified by its interface name and the spec hash stated in the file. | `obs/src/doubles/open.rs` (`INTERFACE`), `bindings/src/doubles.rs`, `champions_gym.doubles` |
| [SCORER.md](SCORER.md) | 0.8 | What the `lookahead` player gives a caller's scorer (batches of positions built on MODEL.md's arrays), what the scorer returns, and how the search and team preview use the answers. | `env/src/scorer.rs`, `env/src/lookahead.rs`, `env/src/lookahead/playouts.rs`, `bindings/src/scorer.rs`, `champions_gym.scorer` |

The five numbered contracts are marked draft in their own text.

## Checks that read the contract text

Some tests compare a contract's text with the code, so those passages must be regenerated, not edited
by hand:

- `obs/tests/doubles_contract.rs` and `obs/tests/doubles_open_contract.rs` compare the generated column
  lists of MODEL-DOUBLES.md and MODEL-DOUBLES-OPEN.md (between the `columns:begin` and `columns:end`
  marks) with the code; `CG_WRITE_CONTRACT=1` rewrites them.
- `python/tests/test_doubles_obs.py` and `python/tests/test_doubles_open.py` read the same two files, and
  `python/tests/test_neural.py` reads MODEL.md.
- `env/tests/doubles_live_message.rs`, `bench/tests/doubles_session_check.rs` and
  `bench/src/session_replies.rs` read LIVE-DOUBLES.md.

No code or test reads LIVE.md or SCORER.md.
