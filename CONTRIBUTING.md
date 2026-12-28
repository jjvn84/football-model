# Contributing

Contributions are welcome via issues and pull requests on
[GitHub](https://github.com/jjvn84/football-model).

## Development environment

The repository has a Nix flake with Rust, rustfmt, clippy and rust-analyzer for
Linux and macOS (x86_64 and aarch64). It also exposes a package build and a
`nix fmt` formatter:

```sh
nix develop --command cargo test --all-targets
nix develop --command cargo test --doc
nix develop --command cargo clippy --all-targets -- -D warnings
nix develop --command cargo fmt --all -- --check
nix develop --command env RUSTDOCFLAGS="-D warnings" cargo doc --no-deps
nix build
nix fmt
```

Without Nix, install Rust 1.88 or newer with the rustfmt and clippy components
and run the same Cargo commands directly.

## Checks

Before opening a pull request, make sure the full test suite, doctests,
clippy, formatting and documentation checks pass. New behaviour should be
covered by tests, and public API documentation should stay synchronised with
the implementation.
