# Build the Switch client

Run the following from the root of a Windows x64 checkout in PowerShell. These steps produce the campaign NRO and the Cobalt drop-in ZIP for Engage 2.0.0. To play, use Cobalt 1.31.0 on Switch or in a supported emulator.

## Host dependencies

Install Git, Python 3.11, rustup with stable MSVC Rust, and the Visual Studio C++ build tools and Windows SDK for host linking. Run the tracked Skyline setup in a fresh PowerShell session. It installs cargo-skyline 3.5.0, the February 14, 2026 nightly, and the project-pinned Skyline Rust standard library with its backtrace submodule.

```powershell
./tools/setup_probe_toolchain.ps1
```

Extract the Arm GNU Toolchain 13.3.Rel1 Windows archive for **aarch64-none-elf** under `.tools/arm-gnu-13.3/`. The build expects `arm-gnu-toolchain-13.3.rel1-mingw-w64-i686-aarch64-none-elf/bin/aarch64-none-elf-gcc.exe` and the sibling `aarch64-none-elf-ar.exe` there.

Install Pillow for the AP preview icon build. You can install it in your Python environment or use the local target shown below. The optional SDK crypto audit also uses lz4 and capstone.

```powershell
python -m pip install --target .tools/unitypy Pillow==13.0.0
# Optional SDK crypto audit dependencies
python -m pip install --target .tools/python lz4==4.4.5 capstone==5.0.9
```

The two local Cargo patches must be prepared before resolving the client manifest. In a new shell with stable Rust available, populate the workspace cache with their upstream sources. The temporary manifest below avoids the client's references to patch directories that do not yet exist.

```powershell
New-Item -ItemType Directory -Force .tools/cargo,.tools/bootstrap/src | Out-Null
$env:CARGO_HOME = (Resolve-Path .tools/cargo).Path
@(
    '[package]'
    'name = "client-bootstrap"'
    'version = "0.0.0"'
    'edition = "2021"'
    '[dependencies]'
    'libc-nnsdk = "=0.5.0"'
    'aws-lc-sys = "=0.47.0"'
) | Set-Content -Encoding ascii .tools/bootstrap/Cargo.toml
Set-Content -Encoding ascii .tools/bootstrap/src/lib.rs ''
cargo +stable fetch --manifest-path .tools/bootstrap/Cargo.toml
python -B tools/prepare_switch_libc.py
python -B tools/prepare_aws_lc_port.py
```

Keep the fetched Cargo registry and Git dependency sources through packaging. The notice collector reads their license files. The release build fetches remaining locked dependencies on its first online run.

## Files to supply

Supply your own **Engage 2.0.0** game data and the upstream Archipelago icon. Paths on the right are relative to the checkout. Extract the three XML files and the scripts as text. Copy the ExeFS module as a binary file. Keep these inputs in the ignored `.tools/` directory.

| Original input | Destination |
| --- | --- |
| 62 original Lua scripts, one per key in the `scripts` object of [the release patch manifest](tools/release_patch_manifest.json), using the same basename with the extension `.lua` | `.tools/private-inputs/scripts/` |
| `Job.xml` | `.tools/private-inputs/Job.xml` |
| `AssetTable.xml` and `Item.xml` | `.tools/private-inputs/AssetTable.xml` and `.tools/private-inputs/Item.xml` |
| `exefs/sdk` (SDK NSO from the updated game) | `.tools/program-inspection/exefs/sdk` |
| [Archipelago launcher icon](https://github.com/ArchipelagoMW/Archipelago/blob/main/data/icon.png), original PNG bytes | `.tools/ap-item-ui-assets/archipelago-icon.png` |

The script TextAssets are under `Data/StreamingAssets/aa/Switch/fe_assets_scripts/<basename>.txt.bundle`. The first digest in each manifest script entry checks the normalized original script. Preserve the original TextAsset name and casing. The release check replays every recipe against these local reference files. The complete filename list for this snapshot is below.

```text
G001.lua G002.lua G003.lua G004.lua G005.lua G006.lua Hub_Solanel.lua Hub_SolanelCommon_P0.lua
Hub_SolanelCommon_P3.lua M001.lua M002.lua M002_Kizuna.lua M003.lua M003_Kizuna.lua M004.lua
M004_Kizuna.lua M005.lua M005_Kizuna.lua M006.lua M007.lua M008.lua M008_Kizuna.lua M009.lua
M009_Kizuna.lua M010.lua M011.lua M012.lua M012_Kizuna.lua M013.lua M014.lua M014_Kizuna.lua
M015.lua M016.lua M017.lua M017_Kizuna.lua M018.lua M018_Kizuna.lua M019.lua M019_Kizuna.lua
M020.lua M020_Kizuna.lua M021.lua M022.lua M023.lua M025.lua S001.lua S001_Kizuna.lua S002.lua
S002_Kizuna.lua S003.lua S004.lua S005.lua S006.lua S007.lua S008.lua S009.lua S010.lua
S011.lua S012.lua S013.lua S014.lua S015.lua
```

The reference copies have these SHA-256 values. The recipe verifier also normalizes CRLF to LF and strips a UTF-8 BOM from the extracted text.

| File | SHA-256 |
| --- | --- |
| AssetTable.xml | `41f61626eede590332d9bdc08298effa6bada8778d7d738068e1158fcc5d2b86` |
| Job.xml | `e47ea8048d49aaa3a6a020860a70e526b68bbc5fd9617647d9d89cfcef4a7719` |
| Item.xml | `ac8c12f66a6923d12b8f89860fbfaf6a51735ed62732a76ab1e82f0277f489df` |
| exefs/sdk | `f2d8d3399b0a4ed2db0d634f50cca6a0381c182f26d644e9be45841851c22f1a` |
| Archipelago icon | `55b8e964106cde2f52839e9bb5cdcceb95e427dce00a71892b116c91118e9273` |

## Generate, compile, and package

```powershell
python -B tools/build_runtime_recipes.py verify .tools/private-inputs .tools/private-inputs/AssetTable.xml
python -B tools/prepare_ap_item_preview_art.py
./tools/build_campaign_client.ps1 -ReleaseProfile
python -B tools/package_dropin.py artifacts/release .tools/private-inputs .tools/private-inputs/AssetTable.xml artifacts/release/Cobalt.zip
python -B tools/package_campaign_world.py --output artifacts/release/fe_engage.apworld
```

The release script compiles the client, checks its hook exports against the SDK, and writes the NRO and provenance under `artifacts/release/`. The packager verifies the provenance, replays the 65 patch recipes, and checks the campaign fingerprint embedded in the NRO. Use `-Offline` on the release script once the Cargo dependencies are cached. Distribute the ZIP, APWorld, and [example YAML](docs/Fire%20Emblem%20Engage.yaml) from the same snapshot.

After preparing the private inputs, preview art, and offline Cargo dependencies, run the full host tests, native profile checks, build-input audit, and packaging with one command. Give each run a new output directory.

```powershell
python -B tools/verify_release.py .tools/private-inputs .tools/private-inputs/AssetTable.xml artifacts/verified-release
```

To compile-check the release profile with the cached Skyline toolchain, run `python -B tools/check_probe_profiles.py --profile release-profile`.

## Editing runtime patches

The client embeds the reviewed deltas in `engage-client/patches/runtime/engage-2.0.0.json`. Each edit replaces an input byte interval with a sequence of source ranges and insertions. Every range reads from the same original TextAsset after UTF-8 BOM removal and CRLF normalization. The input and patched output are both SHA-256 checked. The game supplies the original Lua and XML on load.

To update a recipe, add `--write-to NEW_PRIVATE_FOLDER` to the verification command to materialize the current outputs. Edit the relevant local output and run `python tools/build_runtime_recipes.py compile ORIGINAL EDITED`. Review the resulting entry and both release pins before updating the recipe and manifest. Keep the original and edited game files outside the repository. Run the verification command above against the complete reference set before packaging. For an independent expected-output set, run `cargo run --locked --manifest-path campaign-core/Cargo.toml --example verify_runtime_patches -- .tools/private-inputs EXPECTED_FOLDER` to compare each file byte for byte using the production Rust patcher.
