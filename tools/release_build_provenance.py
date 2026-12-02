"""Record and verify the ordinary release NRO's build inputs."""
import argparse
import hashlib
import json
from pathlib import Path


def digest(body):
    return hashlib.sha256(body).hexdigest()


def inventory(path):
    if not path.exists():
        return None
    if path.is_file():
        return {"file": digest(path.read_bytes())}
    result = {}
    for item in sorted(path.rglob("*")):
        if item.is_symlink() or getattr(item.lstat(), "st_file_attributes", 0) & 0x400:
            raise ValueError(f"Linked file in managed directory {item}")
        if item.is_file():
            result[item.relative_to(path).as_posix()] = digest(item.read_bytes())
    return result


ROOT = Path(__file__).resolve().parents[1]
SOURCE_DIRS = (
    "engage-client/src",
    "campaign-core/src",
    "ap-runtime/src",
    "ap-runtime/vendor/libc-nnsdk",
    ".tools/aws-lc-sys-switch",
)
INPUT_FILES = (
    "engage-client/Cargo.toml",
    "engage-client/patches/runtime/engage-2.0.0.json",
    "campaign-core/Cargo.toml",
    "campaign-core/build.rs",
    "ap-runtime/Cargo.toml",
    "tools/build_campaign_client.ps1",
    "tools/campaign_build_profiles.json",
    ".tools/ap-item-ui-assets/ap-preview-48.rgba",
    ".tools/ap-item-ui-assets/ap-item-64.rgba",
    "engage-client/assets/tutorials/temporary_allies_art.png",
    "engage-client/assets/tutorials/ap_items.png",
    "engage-client/assets/tutorials/ap_items2.png",
)


def inputs():
    files = {name: digest((ROOT / name).read_bytes()) for name in INPUT_FILES}
    for name in SOURCE_DIRS:
        contents = inventory(ROOT / name)
        if not contents:
            raise ValueError(f"Release build source missing: {name}")
        files.update({f"{name}/{path}": checksum for path, checksum in contents.items()})
    for path in (ROOT / "worlds/fe_engage").iterdir():
        if path.suffix not in ('.json','.py'):
            continue
        files[path.relative_to(ROOT).as_posix()] = digest(path.read_bytes())
    return {
        "source_sha256": digest(json.dumps(files, sort_keys=True).encode("utf-8")),
        "lock_sha256": digest((ROOT / "engage-client/Cargo.lock").read_bytes()),
    }


def record_body(binary, lock, current):
    if digest(lock.read_bytes()) != current["lock_sha256"]:
        raise ValueError("Release build lockfile differs from engage-client/Cargo.lock")
    if binary[16:20] != b"NRO0":
        raise ValueError("Build the release-profile client before packaging")
    return dict(schema=1, profile="release-profile", binary_sha256=digest(binary), **current)


def verify(binary_path, lock):
    sidecar = binary_path.with_suffix(".build.json")
    if not sidecar.is_file() or not lock.is_file():
        raise ValueError("Release build record missing. Rebuild with -ReleaseProfile before packaging")
    binary = binary_path.read_bytes()
    expected = json.loads(sidecar.read_bytes())
    if expected != record_body(binary, lock, inputs()):
        raise ValueError("Release build record differs from the NRO or current sources. Rebuild before packaging")
    return binary, expected


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("capture")
    record = commands.add_parser("record")
    record.add_argument("captured")
    record.add_argument("binary", type=Path)
    record.add_argument("lock", type=Path)
    args = parser.parse_args()
    current = inputs()
    captured = f"{current['source_sha256']}:{current['lock_sha256']}"
    if args.command == "capture":
        print(captured)
        return
    if captured != args.captured:
        raise ValueError("Release inputs changed during the build. Rebuild before packaging")
    body = record_body(args.binary.read_bytes(), args.lock, current)
    args.binary.with_suffix(".build.json").write_text(json.dumps(body, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
