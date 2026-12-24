"""Compile a local original and edited TextAsset into a source-relative recipe.

Strings contain project identifiers or language syntax. Other output is copied
from the verified original, including native text moved from elsewhere in it.
"""
import argparse
from difflib import SequenceMatcher
from hashlib import sha256
import json
from pathlib import Path
import re

# Prefer readable AP symbols over sequences of short source matches. Never
# classify a native identifier by prefix alone (e.g. the "if" in an identifier).
TOKEN = re.compile(
    rb"(?:AP_[A-Za-z0-9_]+|(?:MIID_H_|MIID_|IID_)?APLoan_[A-Za-z0-9_]+|"
    rb"(?:g_)?ap_[A-Za-z0-9_]+|if|then|else|elseif|end|return|local|function|"
    rb"while|do|nil|true|false|and|or|not)(?![A-Za-z0-9_])"
)

def normalized(data):
    return data.removeprefix(b"\xef\xbb\xbf").replace(b"\r\n", b"\n")

def longest_copy(source, data, pos):
    """Longest exact prefix starting at pos that exists in the original."""
    limit = len(data) - pos
    width = 1
    best = 0
    offset = -1
    while width <= limit:
        match = source.find(data[pos:pos + width])
        if match < 0:
            break
        best, offset = width, match
        width *= 2
    high = min(width - 1, limit)
    while best < high:
        width = (best + high + 1) // 2
        match = source.find(data[pos:pos + width])
        if match < 0:
            high = width - 1
        else:
            best, offset = width, match
    return offset, best

def replacement_parts(source, data):
    parts = []
    pos = 0
    while pos < len(data):
        offset, length = longest_copy(source, data, pos)
        token = TOKEN.match(data, pos)
        if token and (not pos or not re.match(rb"[A-Za-z0-9_]", data[pos-1:pos])):
            if len(token[0]) > length:
                parts.append(token[0].decode("ascii"))
                pos = token.end()
                continue
        if length:
            parts.append([offset, length])
            pos += length
        else:
            # Newly introduced ASCII characters (e.g. punctuation absent from
            # a particular script). Never encode unavailable non-ASCII text.
            parts.append(data[pos:pos + 1].decode("ascii"))
            pos += 1
    return parts

def compile_recipe(original, edited):
    original, edited = normalized(original), normalized(edited)
    before, after = original.splitlines(keepends=True), edited.splitlines(keepends=True)
    offsets = [0]
    for line in before:
        offsets.append(offsets[-1] + len(line))
    edits = []
    for op, a, b, c, d in SequenceMatcher(None, before, after, autojunk=False).get_opcodes():
        if op != "equal":
            parts = replacement_parts(original, b"".join(after[c:d]))
            edits.append([offsets[a], offsets[b], parts])
    return [sha256(original).hexdigest(), sha256(edited).hexdigest(), edits]

def apply_recipe(key, source, recipe):
    before, after, edits = recipe
    source = normalized(source)
    if sha256(source).hexdigest() != before:
        raise ValueError(f"Unexpected original file for {key}")
    out = bytearray()
    cursor = 0
    for start, end, parts in edits:
        if not cursor <= start <= end <= len(source):
            raise ValueError(f"Invalid edit range in {key}")
        out.extend(source[cursor:start])
        for part in parts:
            if isinstance(part, str):
                if not (TOKEN.fullmatch(part.encode("ascii")) or
                        len(part) == 1 and part.encode("ascii") not in source):
                    raise ValueError(f"Unexpected literal in {key}")
                out.extend(part.encode("ascii"))
            else:
                offset, length = part
                if offset < 0 or length <= 0 or offset + length > len(source):
                    raise ValueError(f"Invalid source range in {key}")
                out.extend(source[offset:offset + length])
        cursor = end
    out.extend(source[cursor:])
    if sha256(out).hexdigest() != after:
        raise ValueError(f"Incorrect patched output for {key}")
    return bytes(out)


def verify_all(game_data, asset_table, output_dir=None):
    """Validate each committed delta against its pinned input and output."""
    root = Path(__file__).resolve().parents[1]
    manifest = json.loads((root / "tools/release_patch_manifest.json").read_bytes())
    recipes = json.loads((root / "engage-client/patches/runtime/engage-2.0.0.json").read_bytes())
    pins = {Path(name).name: pair for name, pair in manifest["scripts"].items()}
    pins.update(manifest["tables"])
    if pins.keys() != recipes.keys():
        raise ValueError("Recipe set differs from the release manifest")
    paths = {"assettable": asset_table, "item": asset_table.with_name("Item.xml"),
             "job": asset_table.with_name("Job.xml")}
    for script in (game_data / "scripts").glob("*.lua"):
        key = script.stem.lower() + ".txt"
        if key in paths:
            raise ValueError(f"Ambiguous input for {key}")
        paths[key] = script
    outputs = {}
    for key, recipe in recipes.items():
        before, after, _ = recipe
        if key not in paths or pins[key] != [before, after]:
            raise ValueError(f"Missing input or incorrect release pins for {key}")
        out = apply_recipe(key, paths[key].read_bytes(), recipe)
        if output_dir is not None:
            outputs[key] = out
    if output_dir is not None:
        output_dir.mkdir(parents=True, exist_ok=False)
        for key, data in outputs.items():
            (output_dir / key).write_bytes(data)
    return len(recipes)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    compile_cmd = commands.add_parser("compile", help="compile one locally edited file")
    compile_cmd.add_argument("original", type=Path)
    compile_cmd.add_argument("edited", type=Path)
    verify_cmd = commands.add_parser("verify", help="replay all reviewed recipes")
    verify_cmd.add_argument("game_data", type=Path)
    verify_cmd.add_argument("asset_table", type=Path)
    verify_cmd.add_argument("--write-to", type=Path, help="write verified outputs to a new private folder")
    args = parser.parse_args()
    if args.command == "verify":
        print(f"Verified {verify_all(args.game_data, args.asset_table, args.write_to)} file pairs.")
    else:
        print(json.dumps(compile_recipe(args.original.read_bytes(), args.edited.read_bytes()), separators=(",", ":")))
