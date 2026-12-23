"""Verify a release from reviewed retail inputs and build a matching local pair."""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
import sys

from release_build_provenance import verify_build_inputs
from release_contract import verify_release_pair

ROOT = Path(__file__).resolve().parents[1]


def find_powershell():
    return shutil.which("powershell") or shutil.which("pwsh")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("game_data", type=Path, help="Directory containing scripts/")
    parser.add_argument("asset_table", type=Path, help="Retail AssetTable.xml next to Item.xml and Job.xml")
    parser.add_argument("output", type=Path, help="New directory for this verification run")
    args = parser.parse_args()
    powershell = find_powershell()
    if powershell is None:
        parser.error("Install PowerShell to build the native client.")
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    env = dict(os.environ, CARGO_HOME=str(ROOT / ".tools/cargo"))
    python = sys.executable

    def run(*command, cwd=ROOT):
        print(subprocess.list2cmdline(list(map(str, command))), flush=True)
        subprocess.run(command, cwd=cwd, env=env, check=True)

    for suite in ("test_campaign_build_profiles", "test_contract_digest", "test_crystal_pacing", "test_package_release", "test_reward_pool"):
        run(python, "-m", "unittest", "-v", suite, cwd=ROOT / "tools")
    run("cargo", "test", "--locked", "--offline", "--manifest-path", "campaign-core/Cargo.toml")
    run("cargo", "test", "--locked", "--offline", "--all-features", "--manifest-path",
        "engage-client/policy_tests/Cargo.toml")
    run(python, "tools/test_host_matrix.py", "--output", output / "host")
    run(python, "tools/check_probe_profiles.py", "--output", output / "profiles")
    candidate = output / "release"
    run(powershell, "-NoProfile", "-File", "tools/build_campaign_client.ps1", "-ReleaseProfile",
        "-Offline", "-CandidateDirectory", candidate)
    verify_build_inputs(ROOT / "engage-client/target/aarch64-skyline-switch/release/libengage_ap.d")
    run(python, "tools/package_dropin.py", candidate, args.game_data.resolve(),
        args.asset_table.resolve(), candidate / "Cobalt.zip")
    run(python, "tools/package_campaign_world.py", "--output", candidate / "fe_engage.apworld")
    contract = verify_release_pair(candidate / "Cobalt.zip", candidate / "fe_engage.apworld")
    print(f"Verified packaged client and APWorld contract {contract}")


if __name__ == "__main__":
    main()
