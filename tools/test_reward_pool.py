"""Production policy invariants across rounding, exhaustion and seed variation."""
import collections
import importlib.util
import json
import random
import unittest
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]
spec=importlib.util.spec_from_file_location("reward_pool",ROOT/"worlds/fe_engage/reward_pool.py")
m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)
CAT=json.loads((ROOT/"worlds/fe_engage/delivery_catalogue.json").read_text(encoding="utf-8"))
POL=json.loads((ROOT/"worlds/fe_engage/reward_policy.json").read_text(encoding="utf-8"))
POL.update(json.loads((ROOT/"worlds/fe_engage/generation_policy.json").read_text(encoding="utf-8")))
class PoolTests(unittest.TestCase):
 def pool(self,n,seed=1,required=()):return m.build_pool(n,required,random.Random(seed),CAT,POL)
 def test_rounding_and_exhaustion_never_lose_slots_or_break_copy_limits(self):
  rows={r["code"]:r for r in CAT["equipment"]};allowed=set(POL["equipment_codes"])
  for n in range(0,1001):
   pool=self.pool(n);counts=collections.Counter(pool);self.assertEqual(len(pool),n)
   self.assertTrue(set(pool)<=allowed|set(POL["cache_codes"].values())|set(POL["standalone_seals"])|{r["code"] for group in ("stat_boosters","bond_rings") for r in POL[group]})
   for code in allowed:self.assertLessEqual(counts[code],2 if rows[code]["kind"]==7 else 1)
   self.assertLessEqual(counts[6301201],8);self.assertLessEqual(counts[6301202],12)
   self.assertTrue(all(counts[r["code"]] <= 2 for r in POL["stat_boosters"]))
   self.assertTrue(all(counts[r["code"]] <= 1 for r in POL["bond_rings"]))
 def test_required_progression_is_reserved_before_equipment_and_filler(self):
  required=[6300008,6300102,6303002,6303002]
  self.assertCountEqual(self.pool(4,required=required),required)
  self.assertTrue(all(collections.Counter(self.pool(100,required=required))[c]>=n for c,n in collections.Counter(required).items()))
  with self.assertRaises(ValueError):self.pool(3,required=required)
 def test_initial_shares_and_staff_tiers_when_feasible(self):
  rows={r["code"]:r for r in CAT["equipment"]};pool=self.pool(100)
  equipment=[rows[c] for c in pool if c in POL["equipment_codes"]];self.assertEqual(len(equipment),40)
  self.assertEqual(sum(r["kind"]==7 for r in equipment),8)
  self.assertEqual([sum(r["rank"] in ranks for r in equipment) for ranks in ["DC","B","AS"]],[24,12,4])
  count=collections.Counter(pool);self.assertEqual([count[c] for c in [6304001,6304002,6304003,6304004]],[10,10,15,4])
 def test_seed_stability_and_personal_weapons_are_possible_not_guaranteed(self):
  self.assertEqual(self.pool(100,19),self.pool(100,19));self.assertNotEqual(self.pool(100,19),self.pool(100,20))
  sampled=[set(self.pool(100,s)) for s in range(100)]
  for code in POL["personal_weapon_codes"]:self.assertTrue(any(code in s for s in sampled));self.assertTrue(any(code not in s for s in sampled))
 def test_base_pool_targets_and_ring_roles(self):
  for seed in range(20):
   counts=collections.Counter(self.pool(254,seed,required=[-1]*54))
   self.assertEqual([counts[c] for c in (6304001,6304002,6304003,6304004,6301202,6301201)],[20,20,30,8,12,8])
   self.assertEqual(sum(counts[r["code"]] for r in POL["stat_boosters"]),10)
   rings=collections.Counter((r["rank"],r["role"]) for r in POL["bond_rings"] if counts[r["code"]])
   for role in ("physical","magic","speed","defense"):
    self.assertEqual((rings["B",role],rings["A",role]),(2,1))
 def test_allowlist_is_base_equipment_and_basic_heal_remains_eligible(self):
  allowed=set(POL["equipment_codes"]);self.assertEqual(len(allowed),97)
  self.assertIn(6301103,allowed)
  for r in CAT["equipment"]:
   if r["code"] in allowed:
    self.assertIn(r["rank"],"DCBAS");self.assertIn(r["kind"],range(1,9))
    if r["kind"]!=7:self.assertNotIn(r["id"],CAT["starter_items"].values())
  self.assertTrue({6301040,6301059,6301125} <= allowed)
 def test_generation_only_weights_do_not_change_native_contract_inputs(self):
  import hashlib
  files=[ROOT/"worlds/fe_engage/delivery_catalogue.json",ROOT/"worlds/fe_engage/reward_policy.json"]
  before=hashlib.sha256(b"".join(p.read_bytes() for p in files)).hexdigest()
  changed={**POL,"equipment_percent":50}
  self.assertNotEqual(self.pool(100),m.build_pool(100,[],random.Random(1),CAT,changed))
  self.assertEqual(before,hashlib.sha256(b"".join(p.read_bytes() for p in files)).hexdigest())
  shared=json.loads(files[1].read_text(encoding="utf-8"))
  self.assertTrue({"equipment_percent","staff_percent","rank_percent","filler_percent","resource_caps"}.isdisjoint(shared))
 def test_world_native_identity_literals_match_the_catalogue(self):
  import ast
  tree=ast.parse((ROOT/"worlds/fe_engage/__init__.py").read_text(encoding="utf-8"))
  known={row["id"] for family in ("characters","emblems") for row in CAT[family]}
  for node in ast.walk(tree):
   if isinstance(node,ast.Constant) and isinstance(node.value,str) and node.value.startswith(("PID_","GID_")):
    self.assertIn(node.value,known)
 def test_package_contains_only_authored_sources_and_one_manifest(self):
  import io,zipfile
  from package_campaign_world import world_bytes
  for release in (True,):
   with zipfile.ZipFile(io.BytesIO(world_bytes())) as archive:
    names = archive.namelist()
    self.assertEqual(len(names), len(set(names)))
    self.assertEqual([name for name in names if name.endswith("archipelago.json")], ["archipelago.json"])
    self.assertIn("fe_engage/reward_policy.json", names)
    self.assertIn("fe_engage/reward_pool.py", names)
    for name in names:
     if name == "archipelago.json":
      continue
     path = Path(name)
     if name.startswith('fe_engage/contract_inputs/'):
      logical=name.removeprefix('fe_engage/contract_inputs/')
      self.assertEqual(archive.read(name),(ROOT/logical).read_bytes())
     else:
      self.assertEqual(path.parent,Path('fe_engage'))
      self.assertIn(path.suffix,('.json','.py'))
      self.assertEqual(archive.read(name),(ROOT/'worlds'/path).read_bytes())
if __name__=="__main__":unittest.main()
