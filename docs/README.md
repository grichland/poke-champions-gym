# Documentation index

This folder holds the user guide, the design documents behind the doubles and neural-player
interfaces and two worked examples. The repository's front door is the [README](../README.md); the normative interface
definitions are under [contracts/](../contracts/README.md).

## User documentation

| Document | Contents |
|---|---|
| [guide.md](guide.md) | The user guide: installation and build, the batched environments, team pools, observations, trees of games, every built-in player and its options, doubles, live play, the neural player, tuning `lookahead` with a scorer, tests, speed and the repository layout |
| [neural-player.md](neural-player.md) | How `champions_gym.neural` puts a singles model behind the Player interface: the shell and the policy, the protocol, its guarantees, the decision log and the checks to run before a model plays live |
| [doubles-interface.md](doubles-interface.md) | The specification of the per-seat doubles mode (interface D2): decisions, the action numbering and the pair mask, the perfect-information observation, Showdown games as simulator games, the table call and the calls for ladder play |

## Examples

| File | Contents |
|---|---|
| [examples/doubles_quickstart.py](examples/doubles_quickstart.py) | A doubles game loop: the built-in `tower` against `max_damage` under Reg M-D |
| [examples/pcsa_former_policy.py](examples/pcsa_former_policy.py) | An adapter that runs an external transformer policy as a `champions_gym.neural` policy; a template for the model side of the neural player |
