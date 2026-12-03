# Developer quickstart

Build the integrated source from the current checkout. To reproduce a published package, check out the source revision listed in its release notes before building.

```sh
git clone https://github.com/loktoto/All-in-one-monitor-testing-hub.git
cd All-in-one-monitor-testing-hub
cargo build --release --locked
cargo run --release --locked
```

Install Rust 1.88 or newer with [rustup](https://rustup.rs/). Windows requires MSVC C++ build tools. macOS requires Xcode command-line tools (`xcode-select --install`). On Debian or Ubuntu, install the libraries used by CI.

```sh
sudo apt-get update
sudo apt-get install -y libgl1-mesa-dev libx11-dev libxi-dev libxcursor-dev libxrandr-dev libxinerama-dev libxkbcommon-dev libwayland-dev
```

Run from a graphical desktop. The built binary is `target/release/hardware-hub` (Windows: `hardware-hub.exe`).

```sh
cargo fmt --all -- --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
cargo run --release --example smoke --locked
```

Run smoke workloads only on a suitable supervised development machine.

| Source | Responsibility |
| --- | --- |
| [src/main.rs](https://github.com/loktoto/All-in-one-monitor-testing-hub/blob/2e0561494d2a2db54f7778e580d30acca67b5a62/src/main.rs) | App entry and state |
| [src/ui](https://github.com/loktoto/All-in-one-monitor-testing-hub/tree/2e0561494d2a2db54f7778e580d30acca67b5a62/src/ui) | Native UI modules |
| [src/telemetry.rs](https://github.com/loktoto/All-in-one-monitor-testing-hub/blob/2e0561494d2a2db54f7778e580d30acca67b5a62/src/telemetry.rs) | Live snapshots |
| [src/sensors.rs](https://github.com/loktoto/All-in-one-monitor-testing-hub/blob/2e0561494d2a2db54f7778e580d30acca67b5a62/src/sensors.rs) / [src/specs.rs](https://github.com/loktoto/All-in-one-monitor-testing-hub/blob/2e0561494d2a2db54f7778e580d30acca67b5a62/src/specs.rs) | Sensors / OS inventory |
| [src/stress.rs](https://github.com/loktoto/All-in-one-monitor-testing-hub/blob/2e0561494d2a2db54f7778e580d30acca67b5a62/src/stress.rs) | Manual checks |
| [src/diskbench.rs](https://github.com/loktoto/All-in-one-monitor-testing-hub/blob/2e0561494d2a2db54f7778e580d30acca67b5a62/src/diskbench.rs) / [src/smart.rs](https://github.com/loktoto/All-in-one-monitor-testing-hub/blob/2e0561494d2a2db54f7778e580d30acca67b5a62/src/smart.rs) | Storage |
| [src/report.rs](https://github.com/loktoto/All-in-one-monitor-testing-hub/blob/2e0561494d2a2db54f7778e580d30acca67b5a62/src/report.rs) / [src/logging.rs](https://github.com/loktoto/All-in-one-monitor-testing-hub/blob/2e0561494d2a2db54f7778e580d30acca67b5a62/src/logging.rs) | Reports and logging |
| [examples](https://github.com/loktoto/All-in-one-monitor-testing-hub/tree/2e0561494d2a2db54f7778e580d30acca67b5a62/examples) | Smoke and performance examples |

[Architecture](https://github.com/loktoto/All-in-one-monitor-testing-hub/blob/2e0561494d2a2db54f7778e580d30acca67b5a62/docs/architecture.md) · [Contributing](../CONTRIBUTING.md)

## Download the source without Git or an account

[Download the source ZIP](https://codeload.github.com/loktoto/All-in-one-monitor-testing-hub/zip/refs/heads/main), extract it and run the locked Cargo commands in the extracted directory.
