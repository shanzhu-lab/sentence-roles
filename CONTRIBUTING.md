# Contributing

A contribution comes in under the license of the files it changes, as [`REUSE.toml`](REUSE.toml) states it.
There is nothing to sign.

## Rules

A new rule comes with sentences in `src/roles.golden`, and with sentences in `src/roles.unmarked` for what it must leave alone.
[`docs/RULES.md`](docs/RULES.md) describes the rules and both files.
Never copy a sentence from a textbook, an exam or another work.

## Code

The code, the lexicon and the sentences are under MIT OR Apache-2.0, at your option.
Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.

## Checks

Run the hooks before you open a pull request:

```sh
nix develop -c prek run --all-files
nix flake check
```
