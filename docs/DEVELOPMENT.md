# Developer quickstart

Build the integrated source from the current checkout. To reproduce a published package, check out the source revision listed in its release notes before building.

```sh
git clone https://github.com/loktoto/MonitorHub.git
cd MonitorHub
cargo build --release --locked
cargo run --release --locked
```

Install Rust 1.88 or newer with [rustup](https://rustup.rs/). Windows requires MSVC C++ build tools. macOS requires Xcode command-line tools (`xcode-select --install`). On Debian or Ubuntu, install the libraries used by CI.

```sh
sudo apt-get update
sudo apt-get install -y libgl1-mesa-dev libx11-dev libxi-dev libxcursor-dev libxrandr-dev libxinerama-dev libxkbcommon-dev libxkbcommon-x11-0 libwayland-dev
```

Run from a graphical desktop. The built binary is `target/release/monitor-hub` (Windows: `monitor-hub.exe`).

```sh
cargo fmt --all -- --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
cargo run --release --example smoke --locked
```

Run smoke workloads only on a suitable supervised development machine.

| Source | Responsibility |
| --- | --- |
| [src/main.rs](../src/main.rs) | App entry and state |
| [src/ui](../src/ui) | Native UI modules |
| [src/telemetry.rs](../src/telemetry.rs) | Live snapshots |
| [src/sensors.rs](../src/sensors.rs) / [src/specs.rs](../src/specs.rs) | Sensors / OS inventory |
| [src/stress.rs](../src/stress.rs) | Manual checks |
| [src/diskbench.rs](../src/diskbench.rs) / [src/smart.rs](../src/smart.rs) | Storage |
| [src/report.rs](../src/report.rs) / [src/logging.rs](../src/logging.rs) | Reports and logging |
| [examples](../examples) | Smoke and performance examples |

[Architecture](../docs/architecture.md) · [Contributing](../CONTRIBUTING.md)

## Download the source without Git or an account

[Download the source ZIP](https://codeload.github.com/loktoto/MonitorHub/zip/refs/heads/main), extract it and run the locked Cargo commands in the extracted directory.
