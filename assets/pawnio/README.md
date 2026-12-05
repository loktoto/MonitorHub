# Official Signed PawnIO Hardware Modules

The unmodified `.bin` bytecode modules in this folder come from the upstream
open-source release **`namazso/PawnIO.Modules` v0.2.12** and are licensed under
the **GNU Lesser General Public License v2.1 or later (`LGPL-2.1-or-later`)**
(see [`COPYING`](COPYING)).

- **Upstream source & releases**: <https://github.com/namazso/PawnIO.Modules>
- **Upstream release archive**: `release_0_2_12.zip`
- **Archive SHA-256**: `09698897ce19b92f1043a2e322cfcf0b1fe823e0b576971b178a65244fb0af9d`

Monitor Hub loads these modules dynamically at runtime (read-only) through the
user-installed Microsoft WHQL-signed PawnIO kernel driver (`PawnIOLib.dll`,
<https://pawnio.eu/>) only when elevated via standard Windows UAC. You may
replace or remove any `.bin` file in this directory independently of Monitor Hub.

Included modules:
- `AMDFamily17.bin` — AMD Zen (Family 17h–1Ah) read-only MSR & SMN telemetry
- `IntelMSR.bin` — Intel Core read-only DTS, RAPL & VID MSR telemetry
- `LpcIO.bin` — Motherboard Super-I/O (ITE / Nuvoton) read-only sensor telemetry
