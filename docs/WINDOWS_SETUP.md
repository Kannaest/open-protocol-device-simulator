# Open Protocol Device Simulator Windows setup

Use these instructions in PowerShell on Windows x64. Install frontend dependencies before building Rust: the current `build.rs` embeds the frontend during the Rust build.

## Install the prerequisites

You need Git, Node.js with npm, stable Rust using the MSVC toolchain, and the Microsoft C++ compiler plus a Windows SDK. Installing Node before Rust is fine. If your work computer already has them, check their versions before reinstalling anything.

```powershell
git --version
node --version
npm.cmd --version
rustc --version
cargo --version
rustup show
```

The repository's Rust 1.70 minimum is outdated; its source uses edition 2024. Use current stable Rust. The installer commands below use WinGet. If work policy requires managed installations, ask IT to install these same components. Allow sufficient free disk space for tools, downloads and compilation; 15 GB free is a practical starting allowance.

Run only the installation commands for missing prerequisites, one at a time, and wait for each to finish:

```powershell
winget install --id Git.Git -e --source winget
winget install --id OpenJS.NodeJS.LTS -e --source winget
winget install --id Microsoft.VisualStudio.2022.BuildTools -e --source winget --override "--wait --norestart --add Microsoft.VisualStudio.Component.VC.Tools.x86.x64 --add Microsoft.VisualStudio.Component.Windows11SDK.26100 --addProductLang en-US"
winget install --id Rustlang.Rustup -e --source winget
```

Approve Windows administrator prompts when permitted. In an existing Visual Studio installation, use Visual Studio Installer > Modify to add the C++ x64/x86 build tools and Windows SDK instead. The Desktop development with C++ workload includes these but needs more space.

Close and reopen PowerShell after installation so it gets the updated PATH. Restart Windows if an installer requires it. Then:

```powershell
rustup default stable
rustup update stable
```

For an already-open terminal only, the standard installation paths can be added temporarily:

```powershell
$env:Path = "C:\Program Files\nodejs;$env:USERPROFILE\.cargo\bin;$env:Path"
```

## Download the source

Use a short local folder outside OneDrive for the work copy, for example:

```powershell
New-Item -ItemType Directory -Force "$env:USERPROFILE\source" | Out-Null
Set-Location "$env:USERPROFILE\source"
git clone https://github.com/Jarrekstar/open-protocol-device-simulator
Set-Location open-protocol-device-simulator
```

If you already cloned it, change into that directory instead. Run each command on its own line; `git clone ... cd ...` is not a single valid command.

## Install and build in the correct order

From the repository root:

```powershell
npm.cmd --prefix frontend ci
```

Wait for successful completion before running:

```powershell
cargo build --release --locked
```

`npm.cmd` avoids the PowerShell script-policy problem affecting `npm.ps1`. `ci` uses the supplied lockfile. The Rust build compiles bundled SQLite, which is why the C compiler is required. Keep Node and npm on PATH for the Rust build as well.

The installation fix adds a `prepare` script that runs `svelte-kit sync` during `npm ci`. This generates `frontend/.svelte-kit/tsconfig.json`, which the frontend TypeScript configuration references even when Cargo builds assets into its separate `.cargo-svelte` directory. If installing an older checkout without that script, run these commands before the Rust build:

```powershell
Set-Location frontend
npx.cmd svelte-kit sync
Set-Location ..
```

## Run the backend and frontend

Open two PowerShell terminals and leave both running.

Terminal 1, from the repository root:

```powershell
Set-Location "$env:USERPROFILE\source\open-protocol-device-simulator"
cargo run --release --locked -- --bind-address 127.0.0.1
```

Terminal 2:

```powershell
Set-Location "$env:USERPROFILE\source\open-protocol-device-simulator\frontend"
npm.cmd run dev -- --host 127.0.0.1 --strictPort
```

Open <http://localhost:5173>. The backend provides Open Protocol TCP on port 8080 and the HTTP API/WebSocket on port 8081. The commands above bind the backend to this computer. For connections from another computer, use `--bind-address 0.0.0.0` and arrange the required inbound firewall access with IT.

Press Ctrl+C in each terminal to stop. On later starts, run these same two commands; reinstalling dependencies is unnecessary unless the dependency files change.

## Check that it works

In a third PowerShell terminal:

```powershell
Invoke-RestMethod http://localhost:8081/state
Invoke-RestMethod -Method Post -Uri http://localhost:8081/simulate/tightening -ContentType 'application/json' -Body '{"torque":12.5,"angle":40.0,"ok":true}'
```

The dashboard should connect and show the simulated tightening. You can also trigger one from the Control Panel. These commands create simulated data only.

## Troubleshooting

| Symptom | Action |
| --- | --- |
| `cargo`, `rustc`, or `npm` is not recognized | Reopen PowerShell after installation, then check the version commands. Rust normally lives under `%USERPROFILE%\.cargo\bin`; Node under `C:\Program Files\nodejs`. |
| `npm.ps1 cannot be loaded` or scripts are disabled | Use `npm.cmd` as shown above; no execution-policy change is needed. |
| `vite` not found, or the Rust build reports WebUI build failure | Install frontend dependencies first, and ensure npm is on PATH. |
| Failed to resolve `extends: ./.svelte-kit/tsconfig.json` | From `frontend`, run `npx.cmd svelte-kit sync`, then retry the Cargo build from the repository root. The installation fix runs this automatically through the `prepare` script. |
| `link.exe` missing, compiler not found, or a SQLite C build fails | Install the MSVC x64/x86 compiler and Windows SDK, then reopen the terminal. If needed, use Developer PowerShell for VS 2022. |
| `An Application Control policy has blocked this file (os error 4551)` | Windows is blocking a generated executable, not reporting a Rust compilation error. Ask IT for an approved Rust development environment or an application-control policy that permits the required build helpers. After IT resolves the block, rerun the build. Reinstalling Node or changing PowerShell execution policy does not resolve this error. |
| Visual Studio reports insufficient disk space | Free space or ask IT to choose an installation location. The full workload requested 6.71 GB on the tested machine, in addition to space needed by Rust and this project. |
| `EPERM` during npm cleanup | Stop this project's dev server, close programs holding files, and retry. Prefer a work folder outside OneDrive. |
| Address already in use or Windows error 10048 | Check `Get-NetTCPConnection -State Listen` for ports 8080, 8081 and 5173. Stop your previous simulator instance or choose unused ports. Changing the API port also requires updating the frontend API URL. |
| Dashboard opens but stays disconnected | Check that Terminal 1 is still running and `http://localhost:8081/state` responds. |
| Downloads fail only on the company network | Give IT the exact failing URL and error. Downloads use GitHub, npm, Rust distribution/crate servers and Microsoft installer servers. Use your company's approved proxy/certificate configuration. |

For a reproducible error report, save the output of the version commands and the failing command. For example:

```powershell
cargo build --release --locked 2>&1 | Tee-Object build-windows.log
```

## Verification on this computer


- Installed Node.js 26.13.1 and npm 11.20.0.
- Installed stable Rust and Cargo 1.100.0 for `x86_64-pc-windows-msvc`.
- Installed Visual Studio Build Tools 2022 17.14.45 with the MSVC x64/x86 compiler and Windows SDK 26100.
- `npm.cmd ci` passed after correcting the private feed URL. It reported 18 dependency vulnerabilities; dependency versions were retained for this setup.
- `npm.cmd run build` passed, and the frontend development server returned HTTP 200 on port 5173.
- `cargo build --release --locked` was blocked by Windows Application Control, error 4551. The backend and end-to-end simulation remain unverified. The temporary frontend server was stopped after the checks.

Windows Code Integrity events 3077 and 3033 identify Cargo's generated `build_script_build.exe` files as failing signing requirements. Event 3118 identifies Smart App Control. Examples include build helpers for `proc-macro2`, `serde_core`, `quote`, and `windows_x86_64_msvc`. Security settings were not changed.

Give IT this description if the same error occurs at work:

> Building the open-protocol-device-simulator Rust project fails with Windows error 4551 when Cargo executes locally compiled build_script_build.exe helpers under target\release\build. Node, Rust, MSVC and the Windows SDK are installed. Please provide an approved Rust development environment or the appropriate application-control policy for these generated build executables. Relevant logs are under Event Viewer > Applications and Services Logs > Microsoft > Windows > CodeIntegrity > Operational, events 3077, 3033 and 3118.

This policy block was observed on this computer. The original work-computer error has not been supplied, so it may have a different cause.


## References

- [Project source and original instructions](https://github.com/Jarrekstar/open-protocol-device-simulator)
- [Rust MSVC prerequisites](https://rust-lang.github.io/rustup/installation/windows-msvc.html)
- [Public adapter package metadata](https://registry.npmjs.org/@sveltejs%2fadapter-static/3.0.10)
