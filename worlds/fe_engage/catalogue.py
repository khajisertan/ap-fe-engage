"""Authored catalogues and the ordered generation inputs."""
import json
import pkgutil


def load_catalogue(name):
    catalogue = json.loads(pkgutil.get_data(__name__, name))
    for field in ("locations", "loot"):
        rows = catalogue.get(field, [])
        # Source rows are grouped for review; retain the original seeded order.
        rows.sort(key=lambda row: row.get("authored_order", float("inf")))
        for row in rows:
            row.pop("authored_order", None)
    return catalogue


CATALOG = load_catalogue("opening_catalog.json")
DELIVERY_BYTES = pkgutil.get_data(__name__, 'delivery_catalogue.json')
DELIVERY = json.loads(DELIVERY_BYTES)
ITEM_NAMES = json.loads(pkgutil.get_data(__name__, 'item_names.json'))
for item in CATALOG['items']:
    item['name'] = ITEM_NAMES.get(str(item['code']), item['name'])
POLICY_BYTES = pkgutil.get_data(__name__, 'reward_policy.json')
POLICY = {**json.loads(POLICY_BYTES), **load_catalogue('generation_policy.json'),
          **load_catalogue('mission_policy.json')}
FIRENE = load_catalogue('firene_catalog.json')
BRODIA = load_catalogue('brodia_catalog.json')
ELUSIA = load_catalogue('elusia_catalog.json')
SOLM = load_catalogue('solm_catalog.json')
START_BYTES = pkgutil.get_data(__name__, 'start_policy.json')
START_POLICY = json.loads(START_BYTES)
UNIQUE_CLASS_BYTES = pkgutil.get_data(__name__, 'unique_classes.json')
UNIQUE_CLASSES = json.loads(UNIQUE_CLASS_BYTES)
FIRENE_STAGE2 = load_catalogue('firene_stage2_catalog.json')
ELUSIA_STAGE2 = load_catalogue('elusia_stage2_catalog.json')
LYTHOS_RETURN = load_catalogue('lythos_return_catalog.json')
GRADLON = load_catalogue('gradlon_catalog.json')
RECRUITMENT = load_catalogue('recruitment_paralogue_catalog.json')
TRIALS = load_catalogue('emblem_paralogue_catalog.json')
SHOPS = load_catalogue('shop_catalog.json')
GOAL_EMBLEMS = {row['id']: row for row in DELIVERY['emblems'] if row['adapter'] in ('god-pool', 'linked-pending')}
DLC_ROUTES = load_catalogue('dlc_route_catalog.json')
XENOLOGUE_LOCATIONS = json.loads(pkgutil.get_data(__name__, 'xenologue_locations.json'))
DIVINE_BRACELETS = [*DLC_ROUTES['divine'], DLC_ROUTES['divine_intro']]
DIVINE_ITEMS = {row['emblem']: {'name': row['name'], 'code': row['item_code'], 'family': 'emblems'} for row in DIVINE_BRACELETS}
DIVINE_LOCATIONS = [{'code': row['location_code'], 'key': row['acquisition_key'], 'mission': row.get('mission', 0), 'name': f"Divine Bracelet - {row['name']}"} for row in DIVINE_BRACELETS]
GAME = CATALOG['game']
GENERAL_ITEMS = []
for family in ('characters', 'emblems', 'equipment', 'resources', 'regional_keys'):
    for row in DELIVERY[family]:
        if row.get('code') is None or (family == 'emblems' and row['adapter'] != 'god-pool'):
            continue
        name = row.get('name', {'gold': 'Gold (1000)', 'bond_fragments': 'Bond Fragments (100)', 'iron': 'Iron (10)', 'steel': 'Steel (5)', 'silver': 'Silver (1)'}.get(row['id'], row['id']))
        GENERAL_ITEMS.append({'name': ITEM_NAMES.get(str(row['code']), name), 'code': row['code'], 'family': family})
assert len(GENERAL_ITEMS) == len({r['name'] for r in GENERAL_ITEMS}) == 180
LINKED_ITEMS = [{'name': r['name'], 'code': r['code'], 'family': 'emblems'} for r in DELIVERY['emblems'] if r['adapter'] == 'linked-pending']
CACHE_ITEMS = [{'name': name, 'code': code, 'family': 'cache'} for name, code in zip(['Gold Cache', 'Bond Fragment Cache', 'Refinement Cache', 'Supply Cache'], [6304001, 6304002, 6304003, 6304004])]
CAPABILITY_ITEMS = list(json.loads(pkgutil.get_data(__name__, 'capability_items.json')).values())
FEL_ITEMS = [dict(name=r['name'], code=r['code'], family='characters') for r in DELIVERY['dlc_characters']]
FEL_NAMES = {row['name'] for row in FEL_ITEMS}
ALL_ITEMS = FEL_ITEMS + CAPABILITY_ITEMS + GENERAL_ITEMS + LINKED_ITEMS + CACHE_ITEMS + list(DIVINE_ITEMS.values())
ALL_ITEMS.extend({'name': ITEM_NAMES[str(row['code'])], 'code': row['code'], 'family': 'bond_rings'}
                 for row in POLICY['bond_rings'])
ALL_ITEMS.extend({'name': ITEM_NAMES[str(row['code'])], 'code': row['code'], 'family': 'stat_boosters'}
                 for row in POLICY['stat_boosters'])
PRODUCTION_FILLER = 'Supply Cache'
DIVINE_ITEM_NAMES = {row['name'] for row in DIVINE_ITEMS.values()}
RELEASE_ITEMS = [row for row in ALL_ITEMS if row['family'] not in ('equipment', 'resources') or row['code'] in POLICY['equipment_codes'] or row['code'] in POLICY['standalone_seals']]

# Authored player formation slots (including Alear); scripted arrivals do not count.
DEPLOYMENT_CAPACITY = {int(k): v for k, v in
                       json.loads(pkgutil.get_data(__name__, 'deployment_capacity.json')).items()}

RECRUIT_NAMES_BY_CODE = {row['code']: row['name'] for row in RELEASE_ITEMS if row['family'] == 'characters'}
HAIR_PRESETS = {name: (primary, secondary) for name, primary, secondary in
                json.loads(pkgutil.get_data(__name__, 'hair_palettes.json'))}


# Keep registration and generation in the same authored order. Historical
# and option-gated IDs remain registered for Archipelago's lookup tables.
LOCATION_CATALOGUES = (
    (None, CATALOG['locations']),
    (None, FIRENE['locations'] + FIRENE['loot']),
    (None, BRODIA['locations'] + BRODIA['loot']),
    (None, ELUSIA['locations'] + ELUSIA['loot']),
    (None, SOLM['locations'] + SOLM['loot']),
    (None, FIRENE_STAGE2['locations'] + FIRENE_STAGE2['loot']),
    (None, ELUSIA_STAGE2['locations'] + ELUSIA_STAGE2['loot']),
    (None, LYTHOS_RETURN['locations'] + LYTHOS_RETURN['loot']),
    (None, GRADLON['locations'] + GRADLON['loot']),
    (None, RECRUITMENT['locations'] + RECRUITMENT['loot']),
    (None, TRIALS['locations'] + TRIALS['loot']),
    ('shopsanity', SHOPS['locations']),
    ('divine_paralogues', DIVINE_LOCATIONS + DLC_ROUTES['loot']),
    ('fell_xenologue', XENOLOGUE_LOCATIONS),
)
