# Security policy

## Supported versions

Security fixes are made on `main` and released in the next version of the `champions_gym` package. Older
releases are not patched.

## Reporting a vulnerability

Report a vulnerability privately through GitHub security advisories: on the repository page open the
**Security** tab and choose **Report a vulnerability**. Do not open a public issue or pull request for
it.

Include what is needed to reproduce the problem: the package version (`champions_gym.__version__`) or
commit, the platform, the input that triggers it (a team file, a ruleset file, a live-play message, a
model file) and what happens. If the input holds personal data, replace it with made-up data first.

Reports of interest include memory unsafety or crashes of the native extension reachable from Python,
code execution or file access caused by loading a team, ruleset, table or model file, and personal data
found in the repository or in a released package.

The maintainers acknowledge a report through the advisory, agree a fix and a disclosure date there, and
credit the reporter in the advisory unless asked not to.

## Privacy rule

No personal data enters the repository. This holds for code, data, tests, documents, logs, benchmark
results and commit messages.

- **No player names.** No username, nickname, trainer name, team name or account identifier of any
  player, on any service.
- **No battle ids.** No battle id, replay id, room id or timestamp that identifies a real game. Team
  pools refer to observed games only by neutral tags (`b0001`, ...) whose mapping to real ids is kept
  outside the repository.
- **No personal environment details.** No device identifier, machine name, personal file path, network
  address, credential or token.
- **No chat.** No text typed by a player.

Data derived from real games is cleaned before it is committed. The replay tools refuse to write raw
replays or name-bearing files inside a git work tree and check every clean set for names and ids before
writing it (`tools/showdown/README.md`, "Privacy rules"). Tests use made-up games only.

A file that breaks this rule is treated as a vulnerability: report it as described above so that it can
be removed from the repository and from published packages.
