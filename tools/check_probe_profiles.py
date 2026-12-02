"""Compile-check the production release and retained diagnostic fixtures with the local Skyline target."""
import argparse
import json
import os
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--profile", action="append", help="Check only a named profile, repeat as needed")
    parser.add_argument("--output", type=Path, default=ROOT / "artifacts/probe-profiles")
    args = parser.parse_args()
    output = args.output
    output.mkdir(parents=True, exist_ok=True)
    env = os.environ.copy()
    env.update(CARGO_HOME=str(ROOT / ".tools/cargo"), RUSTUP_HOME=str(ROOT / ".tools/rustup"),
               RUST_TARGET_PATH=str(ROOT / ".tools/cargo/skyline"), RUSTFLAGS="-Zunstable-options",
               CC_aarch64_skyline_switch=str(ROOT / ".tools/arm-gnu-13.3/arm-gnu-toolchain-13.3.rel1-mingw-w64-i686-aarch64-none-elf/bin/aarch64-none-elf-gcc.exe"),
               AR_aarch64_skyline_switch=str(ROOT / ".tools/arm-gnu-13.3/arm-gnu-toolchain-13.3.rel1-mingw-w64-i686-aarch64-none-elf/bin/aarch64-none-elf-ar.exe"))
    config = output / "cargo-patch.toml"
    config.write_text(
        f'patch.crates-io.aws-lc-sys.path="{(ROOT / ".tools/aws-lc-sys-switch").as_posix()}"\n'
        f'patch.crates-io.libc-nnsdk.path="{(ROOT / "ap-runtime/vendor/libc-nnsdk").as_posix()}"\n',
        encoding="utf-8")
    definitions = json.loads((ROOT / "tools/campaign_build_profiles.json").read_text(encoding="utf-8"))
    if definitions["schema"] != 1:
        raise ValueError("Unsupported campaign build profile schema")
    profiles = list(definitions["profiles"])
    if args.profile:
        unknown = set(args.profile) - set(profiles)
        if unknown:
            parser.error(f"Unknown profiles: {sorted(unknown)}")
        profiles = args.profile
    results = []
    for profile in profiles:
        command = ["cargo", "+skyline-v3", "check", "-Zbuild-std=std,panic_abort",
                   "--manifest-path", "engage-client/Cargo.toml", "--target", "aarch64-skyline-switch",
                   "--lib", "--offline", "--locked", "--config", str(config)]
        command.extend(["--features", ",".join(definitions["profiles"][profile]["features"])])
        log = output / f"{profile.replace(',', '-')}.log"
        with log.open("w", encoding="utf-8") as stream:
            completed = subprocess.run(command, cwd=ROOT, env=env, stdout=stream, stderr=subprocess.STDOUT)
        results.append(dict(profile=profile, exit_code=completed.returncode, command=command, log=log.name))
        print(f"{profile}: {completed.returncode}", flush=True)
    (output / ("selected-results.json" if args.profile else "results.json")).write_text(json.dumps(results, indent=2) + "\n", encoding="utf-8")
    raise SystemExit(any(row["exit_code"] for row in results))

if __name__ == "__main__":
    main()
