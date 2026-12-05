"""Record and verify the ordinary release NRO's build inputs."""
import argparse
import hashlib
import json
import re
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


def source_files():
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
    return files


def inputs():
    files = source_files()
    return {
        "source_sha256": digest(json.dumps(files, sort_keys=True).encode("utf-8")),
        "lock_sha256": digest((ROOT / "engage-client/Cargo.lock").read_bytes()),
    }


def verify_build_inputs(dep_info):
    """Check Cargo's emitted inputs, including native assets and local path crates."""
    import tomllib
    files = source_files()
    target = ROOT / "engage-client/target"
    # Cargo writes absolute paths with escaped spaces and a colon-space after the target.
    _, sep, dependencies = dep_info.read_text(encoding="utf-8").strip().partition(": ")
    if not sep or not dependencies.strip():
        raise ValueError(f"Empty or malformed release dep-info: {dep_info}")
    missing = set()
    for token in re.split(r"(?<!\\)\s+", dependencies.strip()):
        path = Path(token.replace("\\ ", " ")).resolve()
        if path.is_relative_to(target):
            # This crate's build script and each embedded contract input are inventoried.
            if path.name == "contract_inputs.rs" and path.parent.name == "out":
                continue
        if not path.is_relative_to(ROOT) or path.relative_to(ROOT).as_posix() not in files:
            missing.add(str(path))
    manifests = [ROOT / "engage-client/Cargo.toml"]
    seen = set()
    while manifests:
        manifest = manifests.pop()
        if manifest in seen:
            continue
        seen.add(manifest)
        if manifest.relative_to(ROOT).as_posix() not in files:
            missing.add(str(manifest))
        config = tomllib.loads(manifest.read_text(encoding="utf-8"))
        sections = [config, *config.get("target", {}).values()]
        for section in sections:
            for kind in ("dependencies", "build-dependencies"):
                for dependency in section.get(kind, {}).values():
                    if isinstance(dependency, dict) and "path" in dependency:
                        manifests.append((manifest.parent / dependency["path"] / "Cargo.toml").resolve())
    if missing:
        raise ValueError("Release inputs missing from provenance: " + ", ".join(sorted(missing)))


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
