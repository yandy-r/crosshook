# Native UI fixture inputs

These two profile TOMLs and the first eight log lines come from the M0-01 [benchmark fixture generator](../../../../crosshook-core/examples/bench_fixtures/main.rs) with seed 42.

```sh
fixture_dir=$(mktemp -d)
cargo run --locked -p crosshook-core --example bench_fixtures -- --seed 42 --out "$fixture_dir"
```

Copy profiles `bench-game-0000.toml` and `bench-game-0001.toml` from `config/crosshook/profiles`, and the first eight lines of `logs/launch-50k.log` into `launch.txt`. The fixture app substitutes its temporary directory for the root token and rebuilds SQLite metadata from the profiles at startup.
