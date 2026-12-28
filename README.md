# Fire Emblem Engage for Archipelago

A Fire Emblem Engage APWorld and Cobalt client for multiworld campaigns. The APWorld generates the item placements and access rules. The in-game client connects to Archipelago, delivers items, tracks checks, and routes missions through the Somniel.

## Play

For new rooms, use the 1.0.1 APWorld. The 1.0.0 and 1.0.1 releases use the same Cobalt drop-in ZIP. Players install the ZIP on the Switch or emulator SD card. The host uses the APWorld and the players’ YAML files to generate the room. Connect from New Game in Engage.

- [Install and connect](docs/INSTALL.md)
- [Player guide](docs/PLAYER_GUIDE.md)
- [Example player YAML](docs/Fire%20Emblem%20Engage.yaml)

## Build the APWorld

From the repository root with Python 3.11 or later:

```powershell
python tools/package_campaign_world.py --output artifacts/fe_engage.apworld
python tools/test_reward_pool.py
```

The APWorld and native client share a campaign fingerprint. Build them from the same source snapshot. Run `cargo test --locked --manifest-path campaign-core/Cargo.toml` to test the shared Rust campaign rules.

See [Testing the Engage APWorld](docs/TESTING.md) for packaged-world tests, local fuzzing and the Waimea configuration.

## Native client build inputs

The client source is in `engage-client/`. It shares receipt and network code with `ap-runtime/` and game-independent rules with `campaign-core/`. Native packaging targets Engage 2.0.0 and Cobalt 1.31.0.

Follow the [native build guide](NATIVE_BUILD.md) for the required game files, upstream artwork, toolchain versions and commands to build the NRO and player drop-in ZIP. The three project tutorial PNGs are in [engage-client/assets/tutorials](engage-client/assets/tutorials/).

## AI Disclosure

This project includes extensive use of AI (specifically Codex) for coding, reviewing, debugging, and documentation. All changes are manually tested via emulator prior to merge.

This project does not (and will never) contain any AI-generated artwork.

## License and credits

The project's original code and documentation are available under the [MIT License](LICENSE).

Fire Emblem Engage imagery in the [tutorial screenshots](engage-client/assets/tutorials/) belongs to its respective rights holders. The Archipelago launcher icon comes from the Archipelago project. Third-party code and artwork retain their respective terms and notices.
