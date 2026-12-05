"""Build interface regressions for retired and conflicting profiles."""
import json
from pathlib import Path
import subprocess
import tempfile
import unittest

from verify_release import find_powershell

ROOT = Path(__file__).resolve().parents[1]
POWERSHELL = find_powershell()


class BuildProfileTests(unittest.TestCase):
    def test_retained_profiles_are_production_plus_one_fixture(self):
        profiles = json.loads((ROOT / 'tools/campaign_build_profiles.json').read_bytes())['profiles']
        self.assertEqual(set(profiles), {'release-profile', 'shop-recovery-fixture',
            'battle-recovery-fixture', 'admission-fixture', 'completion-loot-fixture',
            'engagelink-preview-fixture', 'credits-row-fixture'})
        variants = set()
        for name, row in profiles.items():
            self.assertIn('release-profile', row['features'])
            self.assertNotIn(row['variant'], variants)
            variants.add(row['variant'])
            self.assertEqual(len(row['features']), 1 if name == 'release-profile' else 2)

    @unittest.skipUnless(POWERSHELL, 'PowerShell required')
    def test_retired_switches_refuse_before_writing(self):
        for switch in ['GuestPrototype', 'GeneralNetworkTests', 'FundingFixture', 'Fx3Probe', 'ClassicQACombatAssist', 'QualificationCombatAssist']:
            with self.subTest(switch=switch), tempfile.TemporaryDirectory() as tmp:
                destination = Path(tmp) / 'candidate'
                result = subprocess.run([POWERSHELL, '-NoProfile', '-File',
                    str(ROOT / 'tools/build_campaign_client.ps1'), '-' + switch,
                    '-CandidateDirectory', str(destination)], cwd=ROOT, capture_output=True, text=True)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(switch, result.stdout + result.stderr)
                self.assertFalse(destination.exists())

    @unittest.skipUnless(POWERSHELL, 'PowerShell required')
    def test_conflicting_fixtures_refuse_before_writing(self):
        with tempfile.TemporaryDirectory() as tmp:
            destination = Path(tmp) / 'candidate'
            result = subprocess.run([POWERSHELL, '-NoProfile', '-File',
                str(ROOT / 'tools/build_campaign_client.ps1'), '-ShopRecoveryFixture',
                '-BattleRecoveryFixture', '-CandidateDirectory', str(destination)],
                cwd=ROOT, capture_output=True, text=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn('Select only one diagnostic fixture', result.stdout + result.stderr)
            self.assertFalse(destination.exists())


if __name__ == '__main__':
    unittest.main()
