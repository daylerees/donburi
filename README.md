# Donburi

Switch, build and share complete Linux desktop environments.

**Early development.** Donburi can check packages and document their format. It cannot switch
environments yet. See [PLAN.md](PLAN.md).

```sh
cargo run -- check examples/quiet-forest   # check a package
cargo run -- docs                          # everything needed to write one, also for LLMs
cargo run -- adapters niri                 # what Donburi knows about a program
cargo run -- schema manifest               # JSON Schema for editors
```

- [Building a package](docs/AUTHORING.md)
- [`donburi.toml` reference](docs/reference/manifest.md)
- [Adapter reference](docs/reference/adapter.md)

The references and `schema/` are generated. After changing a format, run
`UPDATE_DOCS=1 cargo test`.
