"""Fire Emblem Engage campaign generation and Archipelago slot data."""
import hashlib
from BaseClasses import Item, ItemClassification, Location, Region
from .contract_digest import VERSION as CURRENT_CONTRACT_VERSION, current as current_contract_digest
from .key_pacing import shop_access, validate_shop_route
from .key_pacing import pace_keys, pace_opening_recruits, pace_early_items, pace_equipment, pace_second_emblems, finalize_early_items, validate_early_items, shop_rules, SIDE_CLEAR_FLOORS
from .reward_pool import build_pool
from .receipt_budget import validate_receipt_budget
from .start_policy import generate as generate_starters, avatar_starts
from worlds.AutoWorld import World, WebWorld
from .catalogue import (
    ALL_ITEMS, CACHE_ITEMS, DELIVERY, DEPLOYMENT_CAPACITY, DIVINE_ITEM_NAMES, DIVINE_ITEMS,
    DLC_ROUTES, FEL_ITEMS, FEL_NAMES, GAME, GOAL_EMBLEMS, LOCATION_CATALOGUES,
    POLICY, PRODUCTION_FILLER, RECRUITMENT, RECRUIT_NAMES_BY_CODE, RELEASE_ITEMS, SHOPS, START_POLICY,
    TRIALS, UNIQUE_CLASSES,
)
from .options import ClassChangeEligibility, EngageOptions, RandomizeAlearClass, RandomizeClasses
from .slot_data import build_slot_data


class EngageItem(Item):
    game = GAME

class EngageLocation(Location):
    game = GAME

class EngageWorld(World):
    """Fire Emblem Engage campaign checks and native rewards."""
    game = GAME
    web = WebWorld()
    options_dataclass = EngageOptions
    required_client_version = (0, 6, 0)
    ut_can_gen_without_yaml = True
    item_name_to_id = {item['name']: item['code'] for item in RELEASE_ITEMS}
    location_name_to_id = {
        row['name']: row['code']
        for _, rows in LOCATION_CATALOGUES for row in rows
    }

    def goal_emblems(self):
        return GOAL_EMBLEMS | DIVINE_ITEMS if self.options.divine_paralogues.value else GOAL_EMBLEMS

    @staticmethod
    def interpret_slot_data(slot_data):
        if (slot_data.get('contract_version') != CURRENT_CONTRACT_VERSION
                or slot_data.get('catalogue_sha256') != current_contract_digest()):
            raise ValueError('Universal Tracker needs the Fire Emblem Engage APWorld used to generate this room')
        return slot_data

    def restore_tracker_slot(self, slot_data):
        scope = slot_data['scope']
        for option, suffix in (('fell_xenologue', '-xenologue'), ('divine_paralogues', '-divine'),
                               ('shopsanity', '-shopsanity')):
            getattr(self.options, option).value = int(suffix in scope)
        self.delivery_class_seed = slot_data['class_seed']
        self.class_options = slot_data['class_options']
        self.final_goal = slot_data['goal']
        self.victory_chapter = self.final_goal.get('chapter')
        self.production_start = {
            'characters': [{'pid': pid} for pid in slot_data['starting_characters']],
            'emblems': slot_data['starting_emblems'],
        }

    def generate_early(self):
        self.tracker_slot = getattr(self.multiworld, 're_gen_passthrough', {}).get(GAME)
        if self.tracker_slot is not None:
            self.restore_tracker_slot(self.tracker_slot)
        else:
            self.resolve_generated_slot()

        # AP precollects both options before it tries to remove pool copies.
        for option in ('start_inventory', 'start_inventory_from_pool'):
            for name, count in getattr(self.options, option).value.items():
                if count > 0:
                    self.validate_reward(name, option)

        candidates = {}
        for row in RECRUITMENT['loot'] + TRIALS['loot'] + DLC_ROUTES['loot']:
            if row.get('sampled'):
                candidates.setdefault(row['mission'], []).append(row['code'])
        def carrier_rank(code):
            return hashlib.sha256(f'{self.delivery_class_seed}:{code}'.encode()).digest(), code
        self.selected_carriers = {code for group in candidates.values()
                                  for code in sorted(group, key=carrier_rank)[:3]}
        starting_ids = {r['pid'] for r in self.production_start['characters']}
        eligible = DELIVERY['characters'] + (DELIVERY['dlc_characters'] if self.options.fell_xenologue.value else [])
        self.roster_receipts = tuple(RECRUIT_NAMES_BY_CODE[r['code']] for r in eligible
                                     if r['id'] not in starting_ids and r['code'] is not None)
        self.starting_size = len(starting_ids)

    def resolve_generated_slot(self):
        mixed = self.options.randomize_classes.value == RandomizeClasses.option_generic_plus_uniques
        self.class_options = {'randomize_characters': bool(self.options.randomize_classes.value), 'randomize_alear': bool(self.options.randomize_alear_class.value), **({'include_uniques': True} if mixed else {})}
        kind = self.options.final_goal.current_key
        if kind == 'story_clears':
            required = self.options.final_goal_threshold.for_goal(20, 25, self.random)
            self.final_goal = {'type': kind, 'required': required}
            self.victory_chapter = None
        else:
            self.victory_chapter = self.options.victory_chapter.value
            self.final_goal = {'type': kind, 'chapter': self.victory_chapter}
        if self.options.randomize_dlc_classes.value and (not self.options.randomize_classes.value):
            raise ValueError('DLC class rolls require production delivery and Randomize Character Classes')
        self.delivery_class_seed = f'{self.random.getrandbits(128):032x}'
        self.production_start = generate_starters(self.delivery_class_seed, self.class_options, DELIVERY, START_POLICY, unique_classes=UNIQUE_CLASSES)

        self.avatar_starts = {}
        if self.options.randomize_alear_class.value == RandomizeAlearClass.option_generic_plus_uniques:
            self.avatar_starts = avatar_starts(self.delivery_class_seed, self.production_start,
                                              self.class_options, DELIVERY, START_POLICY, UNIQUE_CLASSES)

    def roster_rule(self, mission):
        extra = DEPLOYMENT_CAPACITY[mission] - 2 - self.starting_size
        if extra <= 0:
            return lambda state: True
        return lambda state: state.has_from_list_unique(self.roster_receipts, self.player, extra)

    def mission_in_scope(self, mission):
        cutoff = self.victory_chapter
        if cutoff is None:
            return True
        if mission < 100:
            return mission <= cutoff
        return SIDE_CLEAR_FLOORS[mission] < cutoff

    def location_in_scope(self, location):
        cutoff = self.victory_chapter
        if cutoff is None:
            return True
        if location['key'] == DLC_ROUTES['divine_intro']['acquisition_key']:
            return cutoff > 6
        if location['mission'] == 0:
            return location['story_clears'] < cutoff
        return self.mission_in_scope(location['mission'])

    def campaign_locations(self):
        return [
            row for option, rows in LOCATION_CATALOGUES
            if option is None or getattr(self.options, option).value
            for row in rows
            if self.location_in_scope(row)
            and (not row.get('sampled') or row['code'] in self.selected_carriers)
        ]

    def create_regions(self):
        menu = Region('Menu', self.player, self.multiworld)
        self.multiworld.regions.append(menu)
        from BaseClasses import Entrance
        opening = Region('Lythos Opening', self.player, self.multiworld)
        self.multiworld.regions.append(opening)
        menu.connect(opening, 'Start in Lythos')
        regions = {mission: opening for mission in range(1, 4) if self.mission_in_scope(mission)}
        for key in DELIVERY['regional_keys']:
            for copies, chapters in enumerate(key['groups'], 1):
                chapters = [mission for mission in chapters if self.mission_in_scope(mission)]
                if not chapters:
                    continue
                first, last = chapters[0], chapters[-1]
                label = key['id'].title()
                region = Region(f'{label} {first}' + (f'-{last}' if first != last else ''), self.player, self.multiworld)
                self.multiworld.regions.append(region)
                entrance_name = (f"{label} Key Stage {copies}" if len(key['groups']) > 1
                                 else f'{label} Key')
                menu.connect(region, entrance_name, rule=lambda state, name=key['name'], count=copies, clears=first-1:
                             state.has(name, self.player, count) and state.has('Story chapter cleared', self.player, clears))
                regions.update(dict.fromkeys(chapters, region))
        side_routes = RECRUITMENT['paralogues']
        side_routes = side_routes + TRIALS['paralogues']
        for row in side_routes:
            if not self.mission_in_scope(row['mission']):
                continue
            side_map = Region(row['name'], self.player, self.multiworld)
            self.multiworld.regions.append(side_map)
            gate = Entrance(self.player, f"Enter {row['name']}", menu)
            menu.exits.append(gate)
            gate.connect(side_map)
            gate.access_rule = lambda state, route=row: self.paralogue_access(state, route)
            regions[row['mission']] = side_map
        if self.options.divine_paralogues.value:
            for row in DLC_ROUTES['divine']:
                if not self.mission_in_scope(row['mission']):
                    continue
                side_map = Region(f"Divine Paralogue - {row['name']}", self.player, self.multiworld)
                self.multiworld.regions.append(side_map)
                gate = Entrance(self.player, f'Enter {side_map.name}', menu)
                menu.exits.append(gate)
                gate.connect(side_map)
                gate.access_rule = lambda state, route=row: state.has('Story chapter cleared', self.player, max(route['story_clears'], SIDE_CLEAR_FLOORS[route['mission']]))
                regions[row['mission']] = side_map
        xenologue_routes = DLC_ROUTES['xenologue'] if self.options.fell_xenologue.value else []
        for row in xenologue_routes:
            if not self.mission_in_scope(row['mission']):
                continue
            side_map = Region(row['name'], self.player, self.multiworld)
            self.multiworld.regions.append(side_map)
            gate = Entrance(self.player, f'Enter {side_map.name}', menu)
            menu.exits.append(gate)
            gate.connect(side_map)
            gate.access_rule = lambda state, route=row: state.has('Story chapter cleared', self.player, max(route['story_clears'], SIDE_CLEAR_FLOORS[route['mission']]))
            regions[row['mission']] = side_map
        for mission, region in regions.copy().items():
            if DEPLOYMENT_CAPACITY[mission] <= self.starting_size + 2:
                continue
            battle = Region(f'Engage deployment {mission}', self.player, self.multiworld)
            self.multiworld.regions.append(battle)
            region.connect(battle, rule=self.roster_rule(mission))
            regions[mission] = battle
        stock = [row for row in SHOPS['locations'] if self.location_in_scope(row)]
        budgets = shop_rules(self.player, self.random, stock, self.victory_chapter) if self.options.shopsanity.value and self.tracker_slot is None else {}
        self.check_chapters = {}
        self.shop_budgets = budgets
        self.shop_fill_complete = False
        for loc in self.campaign_locations():
            mission = loc['mission']
            chapter = SIDE_CLEAR_FLOORS[mission] + 1 if mission in SIDE_CLEAR_FLOORS else mission
            if loc['key'] == DLC_ROUTES['divine_intro']['acquisition_key']:
                chapter = 6
            if self.victory_chapter is not None and 'shop' in loc:
                chapter = loc['story_clears'] + 1
            self.check_chapters[loc['name']] = chapter
            parent = menu if loc['mission'] == 0 else regions[loc['mission']]
            location = EngageLocation(self.player, loc['name'], loc['code'], parent)
            if loc['key'] == DLC_ROUTES['divine_intro']['acquisition_key']:
                location.access_rule = lambda state: state.can_reach_location('Chapter 6 - Clear', self.player)
            if 'shop' in loc:
                location.access_rule = shop_access(self, loc)
            parent.locations.append(location)
            if 1 <= loc['mission'] <= 25 and loc['key'].endswith('.clear'):
                self.check_chapters[f"{loc['name']} (logic)"] = chapter
                self.place_goal_event(parent, f"{loc['name']} (logic)", 'Story chapter cleared')
        if self.victory_chapter is not None:
            return
        final = Region('Chapter 26', self.player, self.multiworld)
        self.multiworld.regions.append(final)
        gate = Entrance(self.player, 'Final battle', menu)
        menu.exits.append(gate)
        gate.connect(final)
        final_roster = self.roster_rule(26)
        gate.access_rule = lambda state: self.final_battle_access(state) and final_roster(state)
        self.place_goal_event(final, 'Defeat Sombron', 'Sombron defeated')

    def place_goal_event(self, region, location, item):
        event = EngageLocation(self.player, location, None, region)
        event.place_locked_item(EngageItem(item, ItemClassification.progression, None, self.player))
        region.locations.append(event)

    def paralogue_access(self, state, route):
        region = route.get('region', 'Firene')
        emblem = route.get('emblem')
        return state.has(f'Progressive {region} Key', self.player, route.get('key_copies', 1)) and state.has('Story chapter cleared', self.player, max(route['story_clears'], SIDE_CLEAR_FLOORS[route['mission']])) and (emblem is None or emblem in self.production_start['emblems'] or state.has(GOAL_EMBLEMS[emblem]['name'], self.player))

    def final_battle_access(self, state):
        return state.has('Story chapter cleared', self.player, self.final_goal['required'])

    def validate_reward(self, name, source):
        reason = None
        if name in FEL_NAMES and not self.options.fell_xenologue.value:
            reason = 'requires Fell Xenologue'
        elif name in DIVINE_ITEM_NAMES and not self.options.divine_paralogues.value:
            reason = 'requires Divine Paralogues'
        elif name == 'EngageLink Ring' and not self.has_link_partner():
            reason = 'requires EngageLink enabled and another Engage player'
        if reason:
            player = self.multiworld.get_player_name(self.player)
            raise ValueError(f'{player}: {name!r} in {source} {reason}')

    @classmethod
    def validate_deliveries(cls, multiworld, *, include_pool=False):
        # Plando and item-link replacements can bypass the normal pool.
        # Check the recipients, regardless of which game owns the location.
        def check(item, source):
            if item.game != cls.game or item.code is None:
                return
            group = multiworld.groups.get(item.player)
            recipients = sorted(group['players']) if group else (item.player,)
            for player in recipients:
                multiworld.worlds[player].validate_reward(item.name, source)

        if include_pool:
            for item in multiworld.itempool:
                check(item, 'item pool')
        for items in multiworld.precollected_items.values():
            for item in items:
                check(item, 'precollected items')
        for location in multiworld.get_filled_locations():
            if isinstance(location.address, int):
                check(location.item, location.name)

    def create_item(self, name):
        # AP also constructs every advertised item for catalogue inspection.
        code = self.item_name_to_id.get(name)
        if code is None:
            raise ValueError(f'Engage item {name!r} is unavailable in this APWorld')
        classification = ItemClassification.progression if name in ('Progressive Gradlon Key', 'Progressive Lythos Key', 'Progressive Firene Key', 'Progressive Brodia Key', 'Progressive Elusia Key', 'Progressive Solm Key') else ItemClassification.filler if name in {r['name'] for r in CACHE_ITEMS} else ItemClassification.useful
        if code in RECRUIT_NAMES_BY_CODE:
            classification = ItemClassification.progression_skip_balancing
        if name in {GOAL_EMBLEMS[row['emblem']]['name'] for row in TRIALS['paralogues'] if row['emblem'] is not None}:
            classification = ItemClassification.progression
        return EngageItem(name, classification, code, self.player)

    def link_partners(self):
        if not self.options.engage_link.value:
            return []
        return [slot for slot in self.multiworld.get_game_players(GAME) if slot != self.player]

    def has_link_partner(self):
        if self.tracker_slot is not None:
            return bool(self.tracker_slot.get('engagelink_partners'))
        return bool(self.link_partners())

    def hair_colors(self):
        primary = self.options.alear_hair_primary.color(0)
        secondary = self.options.alear_hair_secondary.color(1)
        return {name: color for name, color in (('primary', primary), ('secondary', secondary))
                if color is not None}

    def partner_start(self, slot):
        world = self.multiworld.worlds[slot]
        start = world.avatar_starts.get(1 + slot % 2, world.production_start['characters'][0])
        eligible = set(DELIVERY['starter_items'].values())
        hair = world.hair_colors()
        return dict(slot=slot, name=self.multiworld.player_name[slot], job=start['class'],
                    weapons=[iid for iid in start['kit'] if iid in eligible],
                    **({'hair': hair} if hair else {}))

    def shortened_pool(self, locations):
        missions = {row['mission'] for row in locations}
        required = [6305001]
        if self.link_partners():
            required.append(self.item_name_to_id['EngageLink Ring'])
        required.extend(key['code'] for key in DELIVERY['regional_keys']
                        for chapters in key['groups'] if any(chapter in missions for chapter in chapters))
        trial_emblems = {row['emblem'] for row in TRIALS['paralogues'] if row['mission'] in missions}
        starting_emblems = set(self.production_start['emblems'])
        required.extend(row['code'] for gid, row in GOAL_EMBLEMS.items()
                        if gid in trial_emblems - starting_emblems)
        largest_formation = max(DEPLOYMENT_CAPACITY[mission] for mission in missions if mission)
        roster_floor = max(0, largest_formation - 2 - self.starting_size)
        starters = {row['pid'] for row in self.production_start['characters']}
        recruits = [row['code'] for row in DELIVERY['characters'] if row['code'] is not None
                    and row['id'] not in starters]
        self.random.shuffle(recruits)
        required.extend(recruits[:roster_floor])
        optional_emblems = [row['code'] for gid, row in GOAL_EMBLEMS.items()
                            if gid not in starting_emblems | trial_emblems]
        optional_emblems.extend(row['item_code'] for row in DLC_ROUTES['divine']
                                if row['mission'] in missions)
        intro = DLC_ROUTES['divine_intro']
        if any(row['key'] == intro['acquisition_key'] for row in locations):
            optional_emblems.append(intro['item_code'])
        self.random.shuffle(optional_emblems)
        # Reserve space for equipment, caches, and swaps during early-item pacing.
        discretionary = max(0, (len(locations) - len(required)) // 2)
        optional = recruits[roster_floor:roster_floor + self.victory_chapter]
        optional.extend(optional_emblems[:max(1, self.victory_chapter // 2)])
        if any(row['mission'] in missions for row in DLC_ROUTES['xenologue']):
            optional.extend(row['code'] for row in FEL_ITEMS)
        self.random.shuffle(optional)
        return required + optional[:discretionary]

    def create_items(self):
        if self.tracker_slot is not None:
            # Universal Tracker collects the room's real ReceivedItems, including precollected items.
            return
        by_code = {item['code']: item['name'] for item in ALL_ITEMS}
        locations = self.campaign_locations()
        required = [6305001] + [row['code'] for row in DELIVERY['regional_keys'] for _ in range(row['copies'])]
        required += [row['code'] for pid, row in self.goal_emblems().items() if pid not in self.production_start['emblems']]
        starters = {row['pid'] for row in self.production_start['characters']}
        required += [row['code'] for row in DELIVERY['characters'] if row['code'] is not None and row['id'] not in starters]
        if self.options.fell_xenologue.value:
            required.extend(row['code'] for row in FEL_ITEMS)
        if self.victory_chapter is not None:
            required = self.shortened_pool(locations)
        codes = build_pool(len(locations), required, self.random, DELIVERY, POLICY)
        if self.victory_chapter is None and self.link_partners():
            codes[codes.index(self.item_name_to_id[PRODUCTION_FILLER])] = self.item_name_to_id['EngageLink Ring']
        if self.options.start_with_time_crystal.value:
            codes.remove(6305001)
            codes.append(self.item_name_to_id[PRODUCTION_FILLER])
            self.multiworld.push_precollected(self.create_item('Draconic Time Crystal'))
        self.multiworld.itempool.extend((self.create_item(by_code[code]) for code in codes))

    def set_rules(self):
        if self.victory_chapter is None:
            self.multiworld.completion_condition[self.player] = lambda state: state.has('Sombron defeated', self.player)
        else:
            self.multiworld.completion_condition[self.player] = lambda state: state.has(
                'Story chapter cleared', self.player, self.victory_chapter)

    @classmethod
    def stage_pre_fill(cls, multiworld):
        # AP has applied item links and plando. Reject illegal rewards before fill.
        cls.validate_deliveries(multiworld, include_pool=True)

    @classmethod
    def stage_post_fill(cls, multiworld):
        # Runs after all per-world post_fill hooks and after AP item linking.
        pace_keys(multiworld, multiworld.get_game_players(cls.game), DELIVERY['regional_keys'])
        pace_opening_recruits(multiworld, multiworld.get_game_players(cls.game))
        pace_early_items(multiworld, multiworld.get_game_players(cls.game))
        pace_equipment(multiworld, multiworld.get_game_players(cls.game), DELIVERY, POLICY['equipment_codes'])
        pace_second_emblems(multiworld, multiworld.get_game_players(cls.game), SHOPS['locations'])
        validate_receipt_budget(multiworld, multiworld.get_game_players(cls.game))

    @classmethod
    def stage_finalize_multiworld(cls, multiworld):
        players = multiworld.get_game_players(cls.game)
        finalize_early_items(multiworld, players)
        validate_shop_route(multiworld, players)
        # This is AP's last stage for increasing accessibility. Replay gold
        # makes every unlocked purchase possible, as in tracker reconstruction.
        for player in players:
            multiworld.worlds[player].shop_fill_complete = True

    @classmethod
    def stage_pre_output(cls, multiworld):
        # Other games may have finalized placements after our own stage.
        validate_shop_route(multiworld, multiworld.get_game_players(cls.game))

    def fill_slot_data(self):
        # Recheck the final placement after balancing/other worlds' stage hooks,
        # before a usable seed archive is exported (also on AP 0.6.7).
        if not getattr(self.multiworld, "_engage_early_items_verified", False):
            self.validate_deliveries(self.multiworld)
            validate_early_items(self.multiworld, self.multiworld.get_game_players(self.game))
            self.multiworld._engage_early_items_verified = True
        validate_receipt_budget(self.multiworld, [self.player])
        return build_slot_data(self)

    def get_filler_item_name(self):
        return PRODUCTION_FILLER
