"""Collect dependency declarations and shipped license texts from Cargo sources."""
import json
import hashlib
from pathlib import Path
import tomllib

LICENSE_TEXTS = Path(__file__).resolve().parent / "notices"


def dependency_folder(entry, cargo_home):
    source = entry.get("source", "")
    name = f"{entry['name']}-{entry['version']}"
    if source.startswith("registry+"):
        candidates = list((cargo_home / "registry/src").glob(f"*/{name}"))
    elif source.startswith("git+"):
        revision = source.rsplit("#", 1)[-1]
        candidates = list((cargo_home / "git/checkouts").glob(f"*/{revision[:7]}*"))
    else:
        return None
    matches = []
    for candidate in candidates:
        for manifest in candidate.rglob("Cargo.toml") if source.startswith("git+") else [candidate / "Cargo.toml"]:
            package = tomllib.loads(manifest.read_text(encoding="utf-8")).get("package", {})
            if package.get("name") == entry["name"] and package.get("version") == entry["version"]:
                matches.append(manifest.parent)
    if not matches:
        raise ValueError(f"Dependency source unavailable for notice collection: {name}")
    return sorted(matches)[0]


def collect(lockfile, cargo_home, local_sources=None):
    payload, declarations = {}, {}
    local_sources = local_sources or {}
    standard_texts = json.loads((LICENSE_TEXTS / "sources.json").read_bytes())
    lock = tomllib.loads(Path(lockfile).read_text(encoding="utf-8"))
    for entry in lock["package"]:
        folder = local_sources.get(entry["name"])
        if folder is not None:
            folder = Path(folder)
            package = tomllib.loads((folder / "Cargo.toml").read_text(encoding="utf-8"))["package"]
            if (package["name"], package["version"]) != (entry["name"], entry["version"]):
                raise ValueError(f"Local dependency source differs from lock: {entry['name']}")
        else:
            folder = dependency_folder(entry, Path(cargo_home))
        if folder is None:
            continue
        folder = folder.resolve()
        name = f"{entry['name']}-{entry['version']}"
        manifest = tomllib.loads((folder / "Cargo.toml").read_text(encoding="utf-8"))["package"]
        license_texts = [path for path in sorted(folder.iterdir())
                         if path.is_file() and path.name.lower().startswith(("license", "copying", "notice", "authors"))]
        if entry["name"] == "aws-lc-sys":
            aws_license = folder / "aws-lc/LICENSE"
            if not aws_license.is_file():
                raise ValueError("AWS-LC source license missing")
            license_texts.append(aws_license)
        if license_file := manifest.get("license-file"):
            explicit = (folder / license_file).resolve()
            if not explicit.is_relative_to(folder.resolve()) or not explicit.is_file():
                raise ValueError(f"Declared dependency license file missing: {name}")
            if explicit not in license_texts:
                license_texts.append(explicit)
        for path in license_texts:
            payload[f"third-party/{name}/{path.relative_to(folder).as_posix()}"] = path.read_bytes()
        supplemental = []
        if not license_texts and manifest.get("license") in standard_texts:
            declaration = standard_texts[manifest["license"]]
            text = (LICENSE_TEXTS / declaration["file"]).read_bytes()
            if hashlib.sha256(text).hexdigest() != declaration["sha256"]:
                raise ValueError("Supplemental license text differs from its source record")
            relative = f"third-party/standard-licenses/{declaration['file']}"
            payload[relative] = text
            supplemental.append(relative)
        vcs = folder / ".cargo_vcs_info.json"
        declarations[name] = {
            "source": "local patched source" if entry["name"] in local_sources else entry["source"],
            "license": manifest.get("license"),
            "license_file": manifest.get("license-file"),
            "authors": manifest.get("authors", []),
            "repository": manifest.get("repository"),
            "vcs": json.loads(vcs.read_bytes()) if vcs.is_file() else None,
            "bundled_texts": [path.relative_to(folder).as_posix() for path in license_texts],
            "supplemental_texts": supplemental,
        }
    payload["third-party/standard-licenses/sources.json"] = (
        json.dumps(standard_texts, indent=2, sort_keys=True) + "\n").encode("utf-8")
    payload["third-party/upstream-source-records.json"] = (
        LICENSE_TEXTS / "upstream-source-records.json").read_bytes()
    payload["third-party/dependency-licenses.json"] = (
        json.dumps(declarations, indent=2, sort_keys=True) + "\n").encode("utf-8")
    return payload, declarations
