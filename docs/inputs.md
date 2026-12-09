# Reference inputs

| Input | Source | Used for |
|---|---|---|
| Lean Soar spec, locked release 2026-11-14 | `cmcsoar-release-2026-11-14.zip` in Soar-Lean-Agents/CMC (git tag `release-2026-11-14`); Lean 4.35.0 | The specification being ported; `soar-lean` for differential testing; regression programs in `tests/` |
| Soar 9.6.6 | `SoarSuite_9_6_6-bigbugfixrelease-Multiplatform.zip` in Soar-Lean-Agents/Soar (kernel reports 9.6.50) | Reference kernel for differential testing; `SoarJavaDebugger.jar` |
| Soar source | github.com/SoarGroup/Soar, commit matching 9.6.6 | SML wire protocol, event set and XML trace format; command-line output formats |
| Soar Manual 9.6 | Soar release | Specification of the user command set |

## Setting up a session

1. Clone this repository.
2. Copy the two zips into `reference/` and unpack them there.
3. Install Lean 4.35.0 (elan) and build `soar-lean` in `reference/cmcsoar`.
4. `cargo build --release`.
