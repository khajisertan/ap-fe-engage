"""Build a player SD-card overlay using the verified native release and patch inputs."""
import argparse
import json
from pathlib import Path
import re
from tempfile import TemporaryDirectory
from zipfile import ZipFile, ZipInfo, ZIP_DEFLATED

from build_runtime_recipes import verify_all
from diagnostic_notices import collect as collect_notices
from release_build_provenance import ROOT, digest, verify as verify_release_build
from release_contract import CLIENT, MOD, PATCH_MANIFEST, verify_cobalt_contract

MARKERS = {"campaign/runtime": "engage-ap-campaign"}


def build(candidate, reference, game_data, asset_table, output):
    verify_all(game_data, asset_table)
    version = re.search(r'^version = "([^"]+)"', (ROOT / "engage-client/Cargo.toml").read_text(), re.M)[1]
    lock = candidate / f"Cargo.campaign-{version}-release-profile.lock"
    binary, _ = verify_release_build(candidate / f"engage-ap-campaign-{version}-release-profile.nro", lock)
    notices, _ = collect_notices(lock, ROOT / ".tools/cargo", {
        "aws-lc-sys": ROOT / ".tools/aws-lc-sys-switch",
        "libc-nnsdk": ROOT / "ap-runtime/vendor/libc-nnsdk",
    })
    files = {CLIENT: binary}
    for name, value in MARKERS.items():
        files[f"engage/archipelago/{name}.enabled"] = (value + "\n").encode()
    for path, expected in json.loads(PATCH_MANIFEST.read_bytes())["messages"].items():
        body = ((reference or ROOT / "engage-client") / path).read_bytes()
        if digest(body) != expected:
            raise ValueError(f"Message patch differs: {path}")
        files[f"{MOD}/{path}"] = body
    for path, data in notices.items():
        files[f"{MOD}/{path}"] = data
    output.parent.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(dir=output.parent) as staging:
        staged = Path(staging) / output.name
        with ZipFile(staged, "w") as archive:
            for path, data in sorted(files.items()):
                info = ZipInfo(path, (2026, 11, 10, 0, 0, 0))
                info.compress_type = ZIP_DEFLATED
                archive.writestr(info, data)
        contract = verify_cobalt_contract(staged)
        staged.replace(output)
    print(f"{output}: {digest(output.read_bytes())} (contract {contract})")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("reference", type=Path, nargs="?")
    for name in ("game_data", "asset_table", "output"):
        parser.add_argument(name, type=Path)
    build(**vars(parser.parse_args()))
