# Contributing to Hive

Thank you for helping. Hive is a personal project with one maintainer, so an answer may take some days. Everyone here follows the [Code of Conduct](CODE_OF_CONDUCT.md).

## Report a bug

Open a [bug report](https://github.com/hive-ade/hive/issues/new?template=bug.yml). The steps that make the bug happen are the most useful part. Issues are public: take secrets and private paths out of logs and pictures.

## Propose a change

- **An idea:** open an [idea](https://github.com/hive-ade/hive/issues/new?template=idea.yml).
- **A small fix:** send a pull request.
- **Anything larger**, such as a new feature, a new dependency or a change in how something works: open an issue and wait for an answer before you write the code.

The maintainer decides what goes into Hive. The decisions already made are in [`docs/hive.md`](docs/hive.md) (in Portuguese); a pull request does not change them. One of them shapes most of the others: Hive only observes agents. It never starts, controls or talks to them.

## Set up

The README's [Development](README.md#development) section has the prerequisites, the setup and how to run the app. `bun run dev` shows the interface in a browser with a fake service, which is enough for many changes to it.

## Make the change

- **English everywhere:** code, comments, commits, documentation and the interface.
- **Logic goes in Rust.** The frontend shows what the service sends and passes the user's actions back.
- **Every change has tests.** Line coverage stays at 100% in Rust and in the frontend. Tests use temporary folders, never your real files or the real `claude`.
- **Packages only through the command line:** `cargo add` and `cargo remove` for Rust, `bun add` and `bun remove` for the frontend. Never edit dependencies or lockfiles by hand, and never use npm, pnpm, yarn or npx.
- **Commits** follow [Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/), for example `fix(ui): the tab keeps its name`.

[`CLAUDE.md`](CLAUDE.md) has the rules for coding agents working in this repository. If you use one, it must follow them, and you answer for what it writes.

## The gates

Every change must pass the checks in the README's [Tests and quality gates](README.md#tests-and-quality-gates). Run those of what you touched before you open the pull request: `MUTANTS=0 scripts/gates.sh` for Rust, and the commands under "Frontend" there for the interface. A change to documentation alone needs none.

GitHub does not run them on a pull request from a fork: the maintainer runs them on a branch of this repository before merging. Do not weaken a check to pass it (an ignored test, a silenced lint, a removed assertion). If one looks wrong, say so in the pull request.

## License of your contribution

Hive is under MIT or Apache-2.0, at the user's choice, and so is what you contribute: see [License](README.md#license).
