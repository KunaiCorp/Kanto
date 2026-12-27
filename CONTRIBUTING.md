# Contributing to Kanto

Thank you for your interest in the project. Interactions follow the [code of conduct](CODE_OF_CONDUCT.md).

## Reporting a bug

Open an *issue* stating:

- the Kanto version and the Windows version;
- the processor, the graphics card and the selected model (Base, Small, Large v3 Turbo);
- the application the text was supposed to be written into;
- what was expected, what happened, and how to reproduce it.

The log `%LOCALAPPDATA%\Kanto\journal.log` helps with diagnosis, but **it contains the dictated text**: reread it and remove anything private before publishing an excerpt.

For a security vulnerability, do not open a public *issue*: write to <kunai-technology@proton.me>.

## Proposing a change

Open an *issue* before coding, except for a small fix. Design decisions (the "D…" references) and their reasons are in [`WHITEPAPER.md`](WHITEPAPER.md).

One principle is non-negotiable: voice and text stay on the machine. The network is only used to download models and to test the connection.

## Setting up your machine

Requirements, building and running are described in the [README](README.md#development).

## Code rules

- Names and comments in English. Older comments are still in French; translate them when you touch that code.
- Variables in `PascalCase`, including in Rust, TypeScript and Python.
- PowerShell scripts compatible with 5.1 and 7.
- Interface in French and English (every user-facing string in both, see D39), readable in light and dark themes.
- The capsule must never take focus, otherwise the dictated text no longer reaches the right window.
- A new third-party component must be added to [`THIRD-PARTY-NOTICES.md`](THIRD-PARTY-NOTICES.md).

## Check before submitting

```bash
cargo test -p kanto-core --release   # unit tests
cd app && npm run build              # types and interface
```

For a change to the engine, insertion or the capsule, also run the end-to-end test (see [Tests](README.md#tests)). Finally, try it with your own voice: the test audio files use synthetic speech, which is clearer than a real voice.

Tests must not touch the configuration, clipboard or windows of the person running them.

## Submitting a *pull request*

- One topic per *pull request*, with short commit messages, in English.
- Explain why the change is made and what was tested.
- Attach a screenshot if the interface changes.
- Update the README or the whitepaper if behaviour changes.

## Contribution licensing

You keep the copyright on your contribution. By submitting it:

1. you agree that it is distributed under the project license, [GNU AGPL v3.0](LICENSE);
2. you additionally grant Jeremy CHOMAZ, the project author, a non-exclusive, free of charge, irrevocable, transferable, worldwide right, for the entire legal term of copyright protection, to reproduce, modify, distribute and exploit this contribution, and to grant sublicenses of it, on any medium and under any other license, including commercial ones;
3. you confirm that you are its author or have the right to submit it on these terms, with your employer's consent if necessary.

Point 2 makes it possible to offer Kanto under a commercial license without having to contact every contributor again. Versions already released under the project license remain so.

To mark your agreement, add this sentence to the description of your *pull request*:

> I have read and accept the "Contribution licensing" section of CONTRIBUTING.md.
