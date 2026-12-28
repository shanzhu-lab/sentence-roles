# sentence-roles

[![CI](https://github.com/shanzhu-lab/sentence-roles/actions/workflows/ci.yml/badge.svg)](https://github.com/shanzhu-lab/sentence-roles/actions/workflows/ci.yml)

> [!WARNING]
> This repository is a vibe coded experiment. Its outputs are known to be wrong. Do not rely on them.

`sentence-roles` is a Rust library that marks which part each word plays in a sentence of simplified Chinese, and which characters are a measure word. It works by rules over word classes, without a language model, and leaves a clause unmarked when the rules do not settle it. It is for programs that show learners the grammar of a sentence.

## Contents

- **Sentence parts**: subject 主语, predicate 谓语, object 宾语, attributive 定语, adverbial 状语, complement 补语 and the pivot 兼语.
- **Phrases as objects**: a verb or a clause that is an object as a whole, as in 喜欢**看书**, with the roles of its own words inside.
- **Measure words**: marked on their characters inside a token, as in 一**本**.
- **Reasons**: for each clause without roles, the rule that gave up.

It is written for the sentences of beginners. On sentences the rules had not seen, about half the clauses of HSK 1 to 3 got roles, and about one marked clause in fourteen had a wrong one. [`docs/RULES.md`](docs/RULES.md) describes the rules and what they leave unmarked.

## Usage

Add the crate, pinned to a commit:

```toml
sentence-roles = { git = "https://github.com/shanzhu-lab/sentence-roles", rev = "<commit>" }
```

It takes a sentence that is already cut into tokens, and [jieba](https://github.com/messense/jieba-rs) with its built-in dictionary for the word classes:

```rust
use sentence_roles::{analyze, jieba_rs::Jieba};

let jieba = Jieba::new();
let tokens = ["我", "买", "了", "一本", "书", "。"];
let analysis = analyze(&tokens, &jieba);
```

`analysis.roles` has 我 as the subject, 买 as the predicate, 一本 as an attributive and 书 as the object, and `analysis.measures` has the 本 of 一本.

A web page takes the roles from a WebAssembly module, which `nix build .#web` writes. [`docs/WEB.md`](docs/WEB.md) shows how to call it.

## Development

```sh
nix develop            # the dev shell, or `direnv allow` once
cargo nextest run --workspace   # the tests
nix build .#web        # the WebAssembly module, in result/
SENTENCE_ROLES=<file> cargo nextest run --run-ignored only --no-capture   # write the sentences of a file with their roles
nix flake check        # the checks of the flake
nix fmt                # format every file
prek install           # run the hooks before every commit
prek run --all-files   # run them by hand
```

## License

The code, the lexicon and the test sentences are under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option. Many of the test sentences were written by language models. [`REUSE.toml`](REUSE.toml) states the license of every file.
