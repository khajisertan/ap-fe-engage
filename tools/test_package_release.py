import json
from copy import deepcopy
from pathlib import Path
from struct import pack, pack_into, unpack_from
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import release_build_provenance as provenance
import package_dropin
import release_contract
from release_build_provenance import digest
from package_campaign_world import validate_shop_callbacks


class WorldPackageTests(unittest.TestCase):
    def test_unrelated_local_files_are_excluded(self):
        from shutil import copytree
        import package_campaign_world as packager

        expected = packager.world_bytes()
        with TemporaryDirectory() as tmp:
            world = Path(tmp) / 'worlds/fe_engage'
            copytree(packager.ROOT / 'worlds/fe_engage', world)
            (world / 'debug.py').write_text('raise RuntimeError()')
            (world / 'slot_dump.json').write_text('{"private": true}')
            with patch.object(packager, 'ROOT', Path(tmp)):
                self.assertTrue(expected == packager.world_bytes())


class ShopCallbackTests(unittest.TestCase):
    def test_current_layout_and_malformed_catalogs(self):
        catalog = json.loads((Path(__file__).resolve().parents[1] / 'worlds/fe_engage/shop_catalog.json').read_bytes())
        validate_shop_callbacks(catalog)
        for mutation in ('reorder', 'extra', 'retarget'):
            changed = deepcopy(catalog)
            rows = changed['locations']
            if mutation == 'reorder':
                rows[0], rows[2] = rows[2], rows[0]
            elif mutation == 'extra':
                rows.append(deepcopy(rows[0]))
            else:
                rows[0]['key'] = 'shop.weapon.2'
            with self.subTest(mutation=mutation), self.assertRaisesRegex(ValueError, 'Shop catalog'):
                validate_shop_callbacks(changed)


class ReleaseBuildTests(unittest.TestCase):
    def test_matching_build_passes_and_stale_inputs_fail(self):
        with TemporaryDirectory() as tmp:
            binary_path = Path(tmp) / "client.nro"
            lock = Path(tmp) / "Cargo.lock"
            binary = bytes(16) + b"NRO0"
            binary_path.write_bytes(binary)
            lock.write_bytes(b"locked")
            inputs = {"source_sha256": "source", "lock_sha256": digest(b"locked")}
            record = provenance.record_body(binary, lock, inputs)
            binary_path.with_suffix(".build.json").write_text(json.dumps(record), encoding="utf-8")
            with patch.object(provenance, "inputs", return_value=inputs):
                self.assertEqual(provenance.verify(binary_path, lock), (binary, record))
                binary_path.write_bytes(binary + b"different NRO")
                with self.assertRaisesRegex(ValueError, "differs from the NRO or current sources"):
                    provenance.verify(binary_path, lock)
                binary_path.write_bytes(binary)
                lock.write_bytes(b"different lock")
                with self.assertRaisesRegex(ValueError, "lockfile differs"):
                    provenance.verify(binary_path, lock)
            lock.write_bytes(b"locked")
            with patch.object(provenance, "inputs", return_value=dict(inputs, source_sha256="changed")):
                with self.assertRaisesRegex(ValueError, "differs from the NRO or current sources"):
                    provenance.verify(binary_path, lock)


class CobaltContractTests(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.inputs = {"a.rs": b"first input\n", "b.json": b'{"next":true}\n'}
        authored = json.loads((release_contract.CONTRACT_DIR / "contract_manifest.json").read_bytes())
        self.manifest = json.dumps(dict(authored, inputs=list(self.inputs))).encode()
        # Compute the relocated digest for the fixture independently of the verifier.
        framed = bytearray(b"engage-contract-v1\0")
        for name, data in {"contract_manifest.json": self.manifest, **self.inputs}.items():
            key = name.encode()
            framed += pack(">Q", len(key)) + key + pack(">Q", len(data)) + data
        self.reviewed = digest(framed)
        # Stray legacy alias data must not override the embedded contract inputs.
        self.aliases = f"{self.reviewed} {'b' * 64}\n".encode()
        (self.root / "contract_manifest.json").write_bytes(self.manifest)
        calculator = release_contract.CONTRACT_DIR / "contract_digest.py"
        (self.root / calculator.name).write_bytes(calculator.read_bytes())
        self.pins = self.root / "release.json"
        self.pins.write_text(json.dumps({"messages": {}, "reviewed_contract_sha256": self.reviewed}))
        for module, name, value in ((release_contract, "CONTRACT_DIR", self.root),
                                    (release_contract, "PATCH_MANIFEST", self.pins),
                                    (package_dropin, "PATCH_MANIFEST", self.pins)):
            override = patch.object(module, name, value)
            override.start()
            self.addCleanup(override.stop)

    def nro(self, inputs):
        nro = bytearray(128)
        pack_into("<I", nro, 4, 32)
        nro[16:20] = b"NRO0"
        nro[32:36] = b"MOD0"
        pack_into("<i", nro, 36, 16)
        nro += self.manifest + self.aliases
        relocations = []
        table = bytearray()
        for name, body in inputs.items():
            key = name.encode()
            relocations.extend((len(nro), len(nro) + len(key)))
            nro += key + body
            table += pack("<QQQQ", 0, len(key), 0, len(body))
        table_offset = len(nro)
        nro += table
        relocation_offset = len(nro)
        for index, source in enumerate(relocations):
            nro += pack("<QQq", table_offset+16*index, 1027, source)
        pack_into("<8Q", nro, 48, 7, relocation_offset, 8, len(relocations)*24, 9, 24, 0, 0)
        return bytes(nro)

    def build(self, nro, output):
        with patch.object(package_dropin, "verify_all"), \
                patch.object(package_dropin, "verify_release_build", return_value=(nro, {})), \
                patch.object(package_dropin, "collect_notices", return_value=({}, {})):
            package_dropin.build(self.root, None, self.root, self.root, output)

    def test_packaged_wire_digest_must_match_before_replacing_release_zip(self):
        output = self.root / "Cobalt.zip"
        self.build(self.nro(self.inputs), output)
        self.assertEqual(release_contract.verify_cobalt_contract(output), self.reviewed)
        previous = output.read_bytes()
        drifted = self.nro(self.inputs | {"a.rs": b"changed input\n"})
        actual = release_contract.client_digest(drifted)
        with self.assertRaisesRegex(ValueError, f"Expected {self.reviewed}, got {actual}"):
            self.build(drifted, output)
        self.assertEqual(output.read_bytes(), previous)

    def test_finished_apworld_must_match_packaged_client(self):
        from zipfile import ZipFile
        cobalt = self.root / "Cobalt.zip"
        world = self.root / "fe_engage.apworld"
        self.build(self.nro(self.inputs), cobalt)
        for contents in (self.inputs, self.inputs | {"a.rs": b"drifted"}):
            with ZipFile(world, "w") as archive:
                archive.writestr("fe_engage/contract_manifest.json", self.manifest)
                for name, data in contents.items():
                    archive.writestr("fe_engage/contract_inputs/" + name, data)
            if contents == self.inputs:
                self.assertEqual(release_contract.verify_release_pair(cobalt, world), self.reviewed)
            else:
                with self.assertRaisesRegex(ValueError, "Packaged contracts differ"):
                    release_contract.verify_release_pair(cobalt, world)

    def test_unreadable_contract_table_cannot_create_release_zip(self):
        output = self.root / "Cobalt.zip"
        nro = bytearray(self.nro(self.inputs))
        relocation_offset, = unpack_from("<Q", nro, 56)
        pack_into("<Q", nro, relocation_offset+8, 0)
        with self.assertRaisesRegex(ValueError, "complete contract input table"):
            self.build(bytes(nro), output)
        self.assertFalse(output.exists())


if __name__ == "__main__":
    unittest.main()
