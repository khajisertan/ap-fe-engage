import importlib.util
import json
from pathlib import Path
import unittest
from unittest.mock import patch
from zipfile import ZipFile
from io import BytesIO

from package_campaign_world import world_bytes

ROOT=Path(__file__).resolve().parents[1]
spec=importlib.util.spec_from_file_location('digest_under_test',ROOT/'worlds/fe_engage/contract_digest.py')
digest=importlib.util.module_from_spec(spec)
spec.loader.exec_module(digest)


class ContractDigestTests(unittest.TestCase):
    def test_named_inputs_cover_all_authored_data_and_native_policies(self):
        manifest=(ROOT/'worlds/fe_engage/contract_manifest.json').read_bytes()
        names=set(json.loads(manifest)['inputs'])
        self.assertTrue({p.relative_to(ROOT).as_posix() for p in (ROOT/'campaign-core/src').glob('*.rs')}<=names)
        self.assertTrue({p.relative_to(ROOT).as_posix() for p in (ROOT/'worlds/fe_engage').glob('*.json') if p.name not in ('world_manifest.json','contract_manifest.json')}<=names)
        self.assertTrue({p.relative_to(ROOT).as_posix() for p in (ROOT/'worlds/fe_engage').glob('*.py')} <= names)
        base=digest.calculate(manifest,lambda name:(ROOT/name).read_bytes())
        for changed in names:
            with self.subTest(input=changed):
                self.assertNotEqual(base,digest.calculate(manifest,lambda name:(ROOT/name).read_bytes()+(b' ' if name==changed else b'')))
        crlf=lambda data:data.replace(b'\r\n',b'\n').replace(b'\n',b'\r\n')
        self.assertEqual(base,digest.calculate(crlf(manifest),lambda name:crlf((ROOT/name).read_bytes())))

    def test_presentation_changes_only_build_provenance(self):
        import release_build_provenance as provenance
        manifest=(ROOT/'worlds/fe_engage/contract_manifest.json').read_bytes()
        names=set(json.loads(manifest)['inputs'])
        cosmetic=('ap-runtime/src/ap_log.rs',
                  'ap-runtime/src/chat_transport.rs',
                  'engage-client/src/pending_menu.rs',
                  'ap-runtime/src/pending_delivery.rs',
                  'ap-runtime/src/campaign_toasts.rs',
                  'worlds/fe_engage/world_manifest.json')
        original_read=Path.read_bytes
        base=digest.calculate(manifest,lambda name:original_read(ROOT/name))
        build=provenance.inputs()
        for changed in cosmetic:
            with self.subTest(input=changed):
                self.assertNotIn(changed,names)
                def read(path):
                    return original_read(path)+(b' ' if path==ROOT/changed else b'')
                with patch.object(Path,'read_bytes',read):
                    self.assertEqual(base,digest.calculate(manifest,lambda name:(ROOT/name).read_bytes()))
                    self.assertNotEqual(build['source_sha256'],provenance.inputs()['source_sha256'])
        self.assertTrue({'campaign-core/src/run.rs','campaign-core/src/recovery.rs',
                         'ap-runtime/src/receipt_policy.rs','ap-runtime/src/worker.rs',
                         'engage-client/src/completion_retry_policy.rs','engage-client/src/queued_recovery_policy.rs',
                         'engage-client/src/time_crystal.rs','worlds/fe_engage/receipt_policy.json',
                         'worlds/fe_engage/generation_policy.json'}<=names)

    def test_source_and_archive_have_identical_digest(self):
        manifest=(ROOT/'worlds/fe_engage/contract_manifest.json').read_bytes()
        expected=digest.calculate(manifest,lambda name:(ROOT/name).read_bytes())
        for release in (True,):
            with self.subTest(release=release),ZipFile(BytesIO(world_bytes())) as archive:
                self.assertEqual(expected,digest.calculate(archive.read('fe_engage/contract_manifest.json'),lambda name:archive.read(name.removeprefix('worlds/') if name.startswith('worlds/fe_engage/') else 'fe_engage/contract_inputs/'+name)))
                self.assertEqual(len(archive.namelist()), len(set(archive.namelist())))
                # The actual packaged generator must also normalize identically.
                self.assertEqual(digest.normalize('worlds/fe_engage/__init__.py',(ROOT/'worlds/fe_engage/__init__.py').read_bytes()),digest.normalize('worlds/fe_engage/__init__.py',archive.read('fe_engage/__init__.py')))

    def test_manifest_rejects_duplicate_and_unsafe_inputs(self):
        body=json.loads((ROOT/'worlds/fe_engage/contract_manifest.json').read_bytes())
        for inputs in (['../secret'],['a','a'],['z','a']):
            with self.subTest(inputs=inputs):
                changed=dict(body,inputs=inputs)
                with self.assertRaises(ValueError):digest.calculate(json.dumps(changed).encode(),lambda name:b'')

    def test_packaged_digest_reads_live_generator_files(self):
        with ZipFile(BytesIO(world_bytes())) as archive:
            files={name:archive.read(name) for name in archive.namelist()}
        def read(package,name):return files['fe_engage/'+name]
        with patch.object(digest.pkgutil,'get_data',side_effect=read),patch.object(digest,'__file__',str(ROOT/'missing.apworld/fe_engage/contract_digest.py')):
            original=digest.current()
            manifest = files['fe_engage/contract_manifest.json']
            raw = digest.calculate(manifest, lambda key: files[key.removeprefix('worlds/') if key.startswith('worlds/fe_engage/') else 'fe_engage/contract_inputs/' + key])
            self.assertEqual(original, raw)
            for name in ('opening_catalog.json','reward_policy.json','start_policy.py','__init__.py'):
                key='fe_engage/'+name
                files[key]+=b' '
                self.assertNotEqual(original,digest.current(),name)
                files[key]=files[key][:-1]


if __name__=='__main__':unittest.main()
