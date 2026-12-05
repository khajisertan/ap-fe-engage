"""Verify the campaign wire digest of a packaged Cobalt client."""
import argparse
from importlib.util import module_from_spec, spec_from_file_location
import json
from pathlib import Path
import re
from struct import error as StructError, iter_unpack, unpack_from
from zipfile import BadZipFile, ZipFile

from release_build_provenance import ROOT

MOD = "engage/mods/Archipelago"
CLIENT = f"{MOD}/libengage_ap.nro"
PATCH_MANIFEST = ROOT / "tools/release_patch_manifest.json"
CONTRACT_DIR = ROOT / "worlds/fe_engage"


def relative_relocations(nro):
    """Read the NRO loader's AArch64 relative pointer relocations."""
    mod, = unpack_from("<I", nro, 4)
    if nro[16:20] != b"NRO0" or nro[mod:mod+4] != b"MOD0":
        raise ValueError("Packaged client is missing NRO0 or MOD0")
    dynamic = mod + unpack_from("<i", nro, mod+4)[0]
    tags = {}
    if dynamic < 0:
        raise ValueError("Invalid packaged NRO dynamic table offset")
    while True:
        tag, value = unpack_from("<qQ", nro, dynamic)
        dynamic += 16
        if tag == 0:
            break
        tags[tag] = value
    # DT_RELA, DT_RELASZ, DT_RELAENT and R_AARCH64_RELATIVE.
    start, size, entry_size = tags[7], tags[8], tags[9]
    if entry_size != 24 or start + size > len(nro):
        raise ValueError("Invalid packaged NRO relocation table")
    return {target: source for target, kind, source in iter_unpack("<QQq", nro[start:start+size])
            if kind == 1027}


def calculate_contract(manifest, read_input):
    # Load the trusted standalone calculator without importing the APWorld package.
    spec = spec_from_file_location("engage_contract_digest", CONTRACT_DIR / "contract_digest.py")
    calculator = module_from_spec(spec)
    spec.loader.exec_module(calculator)
    return calculator.calculate(manifest, read_input)


def client_digest(nro):
    manifest = (CONTRACT_DIR / "contract_manifest.json").read_bytes()
    if nro.count(manifest) != 1:
        raise ValueError("Packaged NRO must contain one copy of the release contract manifest")
    names = [name.encode("utf-8") for name in json.loads(manifest)["inputs"]]
    if not names:
        raise ValueError("Release contract manifest has no inputs")
    try:
        pointers = relative_relocations(nro)

        def read_slice(slot):
            address = pointers[slot]
            length, = unpack_from("<Q", nro, slot+8)
            if not 0 <= address <= address + length <= len(nro):
                raise ValueError("Packaged contract input points outside the NRO")
            return nro[address:address+length]

        # Rust embeds INPUTS as consecutive (&str, &[u8]) entries. Each
        # entry has two pointer/length pairs, with relocations on the pointers.
        candidates = [slot for slot, address in pointers.items()
                      if nro[address:address+len(names[0])] == names[0]
                      and all(slot+32*i in pointers and read_slice(slot+32*i) == name
                              for i, name in enumerate(names))]
        if len(candidates) != 1:
            raise ValueError("Packaged NRO must contain one complete contract input table")
        inputs = {name.decode("utf-8"): read_slice(candidates[0]+32*i+16)
                  for i, name in enumerate(names)}
    except (KeyError, StructError) as error:
        raise ValueError("Cannot read the packaged NRO contract input table") from error

    return calculate_contract(manifest, inputs.__getitem__)


def verify_cobalt_contract(package):
    expected = json.loads(PATCH_MANIFEST.read_bytes()).get("reviewed_contract_sha256", "")
    if not isinstance(expected, str) or re.fullmatch(r"[a-f0-9]{64}", expected) is None:
        raise ValueError("Missing or invalid reviewed_contract_sha256 in release_patch_manifest.json")
    with ZipFile(package) as archive:
        if archive.namelist().count(CLIENT) != 1:
            raise ValueError(f"Cobalt ZIP must contain exactly one {CLIENT}")
        actual = client_digest(archive.read(CLIENT))
    if actual != expected:
        raise ValueError(f"Packaged Cobalt contract digest differs from the reviewed release. "
                         f"Expected {expected}, got {actual}. Review the contract inputs before updating the pin.")
    return actual


def verify_release_pair(cobalt, apworld):
    client = verify_cobalt_contract(cobalt)
    with ZipFile(apworld) as archive:
        names = archive.namelist()
        if len(names) != len(set(names)):
            raise ValueError("APWorld contains duplicate archive entries")

        def read_input(name):
            member = (name.removeprefix("worlds/") if name.startswith("worlds/fe_engage/")
                      else "fe_engage/contract_inputs/" + name)
            return archive.read(member)

        world = calculate_contract(archive.read("fe_engage/contract_manifest.json"), read_input)
    if client != world:
        raise ValueError(f"Packaged contracts differ. Client {client}, APWorld {world}")
    return client


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("package", type=Path)
    args = parser.parse_args()
    try:
        actual = verify_cobalt_contract(args.package)
    except (ValueError, OSError, BadZipFile) as error:
        parser.exit(1, f"{args.package}: {error}\n")
    print(f"{args.package}: contract {actual}")
