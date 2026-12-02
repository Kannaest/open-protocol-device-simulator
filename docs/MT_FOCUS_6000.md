# Atlas Copco MT Focus 6000 simulator

This profile implements the single-tool Ethernet startup, subscriptions, digital inputs 008 and 022, and revision-1 operation result messages with Atlas Copco PIDs. It covers a subset of the controller specification.

From the project directory in PowerShell, install dependencies before building:

```powershell
npm.cmd --prefix frontend ci
cargo test --locked
cargo run --release --locked -- --config config.mt-focus.toml
```

The example listens on localhost TCP 4545 and HTTP 8081. In a separate terminal, run:

```powershell
node --test tools/mt-focus-mock.test.mjs
node tools/mt-focus-mock.mjs
```

The first command tests the client against a scripted peer. The second tests a running Rust simulator and generates simulated tightening results. Use communication revision 6, subscribe via MID 0008 to job information (0035 revision 2) or operation results (1201 revision 1), and expect MID 1202 after MID 1201.

The controller supplement is Atlas Copco printed matter 9839 0732 01, 13 June 2025. Generic simulator features remain available and the profile does not yet implement all device MIDs and revisions.