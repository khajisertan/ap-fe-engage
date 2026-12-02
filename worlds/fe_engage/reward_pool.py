"""Seed-local production reward allocation; no AP/runtime dependencies.

Required progression is supplied by the caller and never displaced. Integer
shares use largest deficits (stable input-order ties). Exhausted categories spill
into other eligible equipment, then supply filler; copy limits always win.
"""
import json
from pathlib import Path

def apportion(total, weights, caps=None):
    if total < 0 or any(w < 0 for w in weights) or sum(weights) <= 0:
        raise ValueError("invalid allocation")
    caps = [total] * len(weights) if caps is None else list(caps)
    if len(caps) != len(weights) or any(c < 0 for c in caps):
        raise ValueError("invalid capacities")
    result = [0] * len(weights)
    denominator = sum(weights)
    for _ in range(min(total, sum(caps))):
        eligible = [i for i in range(len(weights)) if result[i] < caps[i]]
        i = max(eligible, key=lambda i: (total * weights[i] - result[i] * denominator, -i))
        result[i] += 1
    return result

def build_pool(total_slots, required_codes, rng, catalogue, policy):
    required_codes = list(required_codes)
    if total_slots < len(required_codes):
        raise ValueError("not enough locations for required progression")
    remaining = total_slots - len(required_codes)
    equipment_target = apportion(remaining, [policy["equipment_percent"], 100-policy["equipment_percent"]])[0]
    allowed = set(policy["equipment_codes"])
    rows = [r for r in catalogue["equipment"] if r["code"] in allowed]
    tiers = [[r for r in rows if r["rank"] in ranks] for ranks in ("DC", "B", "AS")]
    weapon_caps = [sum(r["kind"] != 7 for r in tier) for tier in tiers]
    staff_caps = [2 * sum(r["kind"] == 7 for r in tier) for tier in tiers]
    equipment_count = min(equipment_target, sum(weapon_caps) + sum(staff_caps))
    tier_counts = apportion(equipment_count, policy["rank_percent"],
                            [a + b for a, b in zip(weapon_caps, staff_caps)])
    staff_target = apportion(equipment_count, [policy["staff_percent"], 100-policy["staff_percent"]])[0]
    minimum = [max(0, n - w) for n, w in zip(tier_counts, weapon_caps)]
    maximum = [min(n, cap) for n, cap in zip(tier_counts, staff_caps)]
    staff_count = min(max(staff_target, sum(minimum)), sum(maximum))
    staffs = minimum[:]
    for _ in range(staff_count - sum(staffs)):
        eligible = [i for i in range(3) if staffs[i] < maximum[i]]
        i = max(eligible, key=lambda i: (staff_count * policy["rank_percent"][i] - staffs[i] * 100, -i))
        staffs[i] += 1
    equipment = []
    for tier, count, staff in zip(tiers, tier_counts, staffs):
        weapons = [r["code"] for r in tier if r["kind"] != 7]
        staff_rows = [r["code"] for r in tier if r["kind"] == 7]
        rng.shuffle(weapons)
        equipment.extend(weapons[:count - staff])
        # One shuffled pass before a second: max two, without biasing early IDs.
        rng.shuffle(staff_rows)
        copies = staff_rows + staff_rows
        equipment.extend(copies[:staff])
    filler_count = remaining - len(equipment)
    targets = policy["base_rewards"]
    base_size = sum(targets.values())
    counts = dict(zip(targets, apportion(min(filler_count, base_size), list(targets.values()))))
    caches = ("gold", "bond", "refinement", "supply")
    extra = apportion(max(0, filler_count - base_size), [targets[k] for k in caches])
    filler = []
    for key, overflow in zip(caches, extra):
        policy_key = "materials" if key == "refinement" else key
        filler.extend([policy["cache_codes"][policy_key]] * (counts[key] + overflow))
    for key, code in zip(("second_seal", "master_seal"), policy["standalone_seals"]):
        filler.extend([code] * counts[key])
    boosters = [row["code"] for row in policy["stat_boosters"]]
    filler.extend(rng.sample(boosters * 2, counts["booster"]))
    for rank in ("B", "A"):
        rings = [r for r in policy["bond_rings"] if r["rank"] == rank]
        roles = sorted({r["role"] for r in rings})
        rng.shuffle(roles)
        for role, count in zip(roles, apportion(counts["ring_" + rank.lower()], [1] * len(roles))):
            filler.extend(rng.sample([r["code"] for r in rings if r["role"] == role], count))
    result = required_codes + equipment + filler
    rng.shuffle(result)
    assert len(result) == total_slots
    return result
