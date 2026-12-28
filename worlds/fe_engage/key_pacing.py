"""Generation-only campaign pacing. Native mission access and receipt delivery stay immediate."""
from collections import deque
from contextvars import ContextVar

from BaseClasses import CollectionState, ItemClassification
from Fill import FillError, swap_location_item
from .catalogue import POLICY

# First story section at or above the native recommended level (hold level in FX).
# These floors supplement the existing access rules when evaluating a fair route.
SIDE_CLEAR_FLOORS = {int(mission): clears for mission, clears in POLICY['side_clear_floors'].items()}
FIRST_CLEAR_GOLD = {4: 10000, 5: 10000, 8: 30000, 14: 40000, 20: 50000}

# Keep the final audit local to its own sweep, including any copied AP states.
# Other consumers (spoilers, tracker and output threads) only see unlocked stock.
_budget_audit = ContextVar('engage_budget_audit', default=None)


def shop_access(slot, row):
    budget = slot.shop_budgets.get(row['name'])
    unlock = row['story_clears'] if slot.victory_chapter is not None else 0

    def available(state):
        if budget and (not slot.shop_fill_complete or _budget_audit.get() is slot.multiworld):
            return budget(state)
        return not unlock or state.has('Story chapter cleared', slot.player, unlock)

    return available


def validate_shop_route(world, players):
    """Prove the final room still works using only first-clear income."""
    if not any(world.worlds[p].shop_budgets for p in players):
        return
    token = _budget_audit.set(world)
    try:
        # AP's accessibility sweep requires every player's goal as well as
        # their requested accessibility. Include remote items and linked events.
        if not world.fulfills_accessibility():
            raise FillError('Accessibility check failed')
    except FillError as exc:
        raise FillError('Engage shop budget cannot prove a route without replay gold') from exc
    finally:
        _budget_audit.reset(token)


def shop_rules(player, rng, stock, cutoff=None):
    """Reserve each price once in a seeded purchase order shared by both shops."""
    order = list(stock)
    if not order:
        return {}
    rng.shuffle(order)
    # Make the opening purse useful even when the first shuffled price exceeds it.
    first = next(i for i, row in enumerate(order) if row['price'] <= 2000)
    order[0], order[first] = order[first], order[0]
    budget = 0
    rules = {}
    for row in order:
        budget += row['price']
        def affordable(state, chapter_limit=26, *, cost=budget, unlock=row['story_clears']):
            if cutoff is not None:
                if not state.has('Story chapter cleared', player, unlock):
                    return False
                chapter_limit = min(chapter_limit, cutoff - 1)
            if cost <= 2000:
                return True
            gold = 2000
            for chapter, payout in FIRST_CLEAR_GOLD.items():
                if chapter <= chapter_limit and state.can_reach_location(f'Chapter {chapter} - Clear', player):
                    gold += payout
                    if gold >= cost:
                        return True
            return False
        rules[row['name']] = affordable
    return rules


def can_swap(state, source, target):
    if target.locked or not isinstance(target.address, int):
        return False
    if target is source:
        return True
    return (target.item.classification == ItemClassification.filler
            and isinstance(target.item.code, int)
            and source.can_fill(state, target.item, False)
            and target.can_fill(state, source.item, False))


def stalled_key_swap(world, state, seen_at, blocked):
    """Recover one key, then let normal progression and filler placement resume."""
    # Exhaust equipment across all blocked keys before considering any seal.
    for codes in (POLICY['equipment_codes'], POLICY['standalone_seals']):
        for item, owners, copies, earliest in blocked:
            source = item.location
            candidates = [
                loc for loc, opened in seen_at.items()
                if opened >= earliest and not loc.locked and isinstance(loc.address, int)
                and loc.item.game == item.game and loc.item.player == item.player
                and loc.item.classification == ItemClassification.useful
                and loc.item.code in codes
                and source.can_fill(state, loc.item, False)
                and loc.can_fill(state, item, False)
            ]
            if candidates:
                return item, owners, copies, world.worlds[owners[0]].random.choice(candidates)
    return None


def pace_keys(world, players, catalogue):
    """Build a forward placement witness through the actual filled multiworld.

    Hold movable keys out of the simulation until their section approaches. Place
    each into a legally fillable check that first opened within its window. Moving
    filler back preserves receipt counts. Only a complete stall permits trading
    the same recipient's equipment or, as a last resort, a seal.
    """
    bands = sorted((chapters[0], row['name'], copy)
                   for row in catalogue for copy, chapters in enumerate(row['groups'], 1))
    starts = [1] + [first for first, _, _ in bands]
    windows = {(name, copy): (starts[max(0, i-1)]-1, starts[i]-1)
               for i, (_, name, copy) in enumerate(bands)}
    names = {row['name'] for row in catalogue}
    locations = sorted(world.get_filled_locations())
    pending = []
    for loc in locations:
        item = loc.item
        if item.name not in names or item.game != 'Fire Emblem Engage' or loc.locked:
            continue
        owners = sorted(world.groups[item.player]['players']) if item.player in world.groups else [item.player]
        if any(p not in players for p in owners):
            continue
        pending.append((item, owners))
    if not pending:
        return
    state = CollectionState(world)
    unseen = set(locations)
    seen_at = {}
    # One roll per band/recipient, independent of how many checks open in a sphere.
    thresholds = {}
    for player in sorted(players):
        rng = world.worlds[player].random
        for key, (stretch, expected) in windows.items():
            thresholds[player, key] = stretch if rng.randrange(4) == 0 else expected
    first_round = {}
    step = 0
    held = {id(item) for item, _ in pending}
    assigned = {}
    while pending:
        clears = {p: state.count('Story chapter cleared', p) for p in players}
        for p, count in clears.items():
            for threshold in starts:
                if count >= threshold-1:
                    first_round.setdefault((p, threshold-1), step)
        new = sorted(loc for loc in unseen if loc.can_reach(state))
        unseen.difference_update(new)
        seen_at.update((loc, step) for loc in new)
        dealt = []
        blocked = []
        reserved = set()
        for item, owners in pending:
            name = item.name
            # AP item links unlock the member's copy through its own logic event.
            if any((p, name) in reserved for p in owners):
                continue
            # Explicit start inventory may already supply every authored copy.
            copies = [max(state.count(name, p), assigned.get((p, name), 0)) + 1 for p in owners]
            needed = [thresholds.get((p, (name, copy)), 0) for p, copy in zip(owners, copies)]
            if any(clears[p] < n for p, n in zip(owners, needed)):
                continue
            earliest = max(first_round[p, n] for p, n in zip(owners, needed))
            source = item.location
            candidates = [loc for loc, opened in seen_at.items()
                          if opened >= earliest and can_swap(state, source, loc)]
            if not candidates:
                if not new and not dealt:
                    blocked.append((item, owners, copies, earliest))
                continue
            target = world.worlds[owners[0]].random.choice(candidates)
            if target != source:
                swap_location_item(source, target)
            target.locked = True
            dealt.append((item, owners))
            reserved.update((p, name) for p in owners)
            assigned.update(((p, name), copy) for p, copy in zip(owners, copies))
        if not new and not dealt:
            recovery = stalled_key_swap(world, state, seen_at, blocked)
            if recovery is None:
                raise FillError(f'No fair reachable placement for regional keys: {[(i.name, ps) for i, ps in pending]}')
            item, owners, copies, target = recovery
            swap_location_item(item.location, target)
            target.locked = True
            dealt.append((item, owners))
            assigned.update(((p, item.name), copy) for p, copy in zip(owners, copies))
        # Track by identity; equal progressive copies compare equal in AP.
        placed = {id(item) for item, _ in dealt}
        pending = [(item, owners) for item, owners in pending if id(item) not in placed]
        for loc in new:
            if loc.item.advancement and id(loc.item) not in held:
                state.collect(loc.item, True, loc)
        for item, _ in dealt:
            state.collect(item, True, item.location)
        step += 1

def capped_checks(world, players, locations, cap):
    eligible = []
    for loc in locations:
        budget = None
        if loc.player in players:
            slot = world.worlds[loc.player]
            if slot.check_chapters.get(loc.name, 26) > cap:
                continue
            budget = slot.shop_budgets.get(loc.name)
        eligible.append((loc, budget))
    return eligible


def pace_opening_recruits(world, players):
    """Prove all Engage players can field eight before anyone enters Chapter 5."""
    players = sorted(players)
    locations = sorted(world.get_filled_locations())
    eligible = capped_checks(world, players, locations, 4)
    state = CollectionState(world)
    seen = set()
    while True:
        new = [loc for loc, budget in eligible if loc not in seen and loc.can_reach(state)
               and (budget is None or budget(state, chapter_limit=4))]
        for loc in new:
            seen.add(loc)
            if loc.item.advancement:
                state.collect(loc.item, True, loc)
        missing = [p for p in players if world.worlds[p].mission_in_scope(5)
                   and not world.worlds[p].roster_rule(5)(state)]
        if not missing:
            return
        if new:
            continue
        # Advance one randomly chosen missing identity, then sweep again so
        # shared receipts and checks opened by that recruit are counted first.
        player = missing[0]
        slot = world.worlds[player]
        sources = [loc for loc in locations if loc not in seen and not loc.locked
                   and isinstance(loc.address, int) and loc.item.name in slot.roster_receipts
                   and (loc.item.player == player or
                        player in world.groups.get(loc.item.player, {}).get('players', ()))
                   and not state.has(loc.item.name, player)]
        slot.random.shuffle(sources)
        for source in sources:
            targets = [loc for loc, _ in eligible if loc in seen and can_swap(state, source, loc)]
            if targets:
                target = slot.random.choice(targets)
                swap_location_item(source, target)
                target.locked = True
                state.collect(target.item, True, target)
                break
        else:
            raise FillError(f'Cannot place eight permanent units before Chapter 5 for player {player}')


# The first reachable band determines timing, including prerequisites in other slots.
EARLY_ITEM_WEIGHTS = {
    'EngageLink Ring': {3: 15, 6: 65, 9: 15, 10: 5},
    'Draconic Time Crystal': {3: 15, 6: 70, 9: 15},
}


def early_item_sources(locations):
    # Linked groups deliver from a single network check. Member copies are
    # addressless events, and starting items have no source location.
    return [loc for loc in locations if isinstance(loc.address, int)
            and loc.item.game == 'Fire Emblem Engage' and loc.item.name in EARLY_ITEM_WEIGHTS]


def reachable_by_band(world, players, locations, caps, withheld=()):
    state = CollectionState(world)
    reached = {}
    for cap in caps:
        remaining = [(loc, rule) for loc, rule in capped_checks(world, players, locations, cap)
                     if loc not in reached]
        while remaining:
            new = [loc for loc, budget in remaining if loc.can_reach(state)
                   and (budget is None or budget(state, chapter_limit=cap))]
            if not new:
                break
            for loc in new:
                reached[loc] = cap
                if loc.item.advancement and loc not in withheld:
                    state.collect(loc.item, True, loc)
            remaining = [(loc, rule) for loc, rule in remaining if loc not in reached]
    return state, reached


def validate_early_items(world, players):
    locations = sorted(world.get_filled_locations())
    sources = early_item_sources(locations)
    if sources:
        ceilings = sorted({max(EARLY_ITEM_WEIGHTS[loc.item.name]) for loc in sources})
        _, reached = reachable_by_band(world, players, locations, ceilings)
        for loc in sources:
            ceiling = max(EARLY_ITEM_WEIGHTS[loc.item.name])
            if loc not in reached or reached[loc] > ceiling:
                raise FillError(f'{loc.item.name} at {loc} is unreachable through Chapter {ceiling}')


def pace_early_items(world, players):
    locations = sorted(world.get_filled_locations())
    sources = early_item_sources(locations)
    if not sources:
        return
    caps = sorted({cap for loc in sources for cap in EARLY_ITEM_WEIGHTS[loc.item.name]})
    state, reached = reachable_by_band(world, players, locations, caps)
    # Only placements locked by this pass may move after balancing.
    world._engage_paced_crystals = {}
    # Keep Ring draws first to preserve their established seeded placements.
    for name, weights in EARLY_ITEM_WEIGHTS.items():
        ceiling = max(weights)
        for source in sources:
            if source.item.name != name:
                continue
            if source.locked:
                if source not in reached or reached[source] > ceiling:
                    raise FillError(f'Locked {name} at {source} is unreachable through Chapter {ceiling}')
                continue
            rng = world.worlds[source.item.player].random
            bands = {}
            for loc, band in reached.items():
                if band in weights and can_swap(state, source, loc):
                    bands.setdefault(band, []).append(loc)
            if not bands:
                raise FillError(f'No legal reachable check for {source.item} through Chapter {ceiling}')
            available = [band for band in weights if band in bands]
            band = rng.choices(available, weights=[weights[b] for b in available])[0]
            target = rng.choice(bands[band])
            if source != target:
                swap_location_item(source, target)
            target.locked = True
            if name == 'Draconic Time Crystal':
                world._engage_paced_crystals[target] = target.item


def match_crystal_targets(state, sources, reached, deadline):
    """Find distinct filler targets without changing the world during the search."""
    assignments = {}
    occupants = {}
    for source in sources:
        # Try free targets first, preserving the original same-owner preference.
        # If necessary, follow occupied targets to reroute earlier assignments.
        queue = deque([source])
        parent = {}
        while queue:
            current = queue.popleft()
            candidates = (loc for loc in reached if loc not in parent and can_swap(state, current, loc))
            for target in sorted(candidates, key=lambda loc: loc.item.player != current.item.player):
                parent[target] = current
                if target not in occupants:
                    break
                queue.append(occupants[target])
            else:
                continue
            # Flip the alternating path from the free target back to this source.
            while target is not None:
                current = parent[target]
                occupants[target] = current
                assignments[current], target = target, assignments.get(current)
            break
        else:
            raise FillError(f'No legal filler swap for {source.item} at {source} through Chapter {deadline}')
    return assignments


def finalize_early_items(world, players):
    paced = getattr(world, '_engage_paced_crystals', {})
    swaps = []
    try:
        if paced:
            locations = sorted(world.get_filled_locations())
            deadline = max(EARLY_ITEM_WEIGHTS['Draconic Time Crystal'])
            state, reached = reachable_by_band(world, players, locations, [deadline])
            late = [source for source, crystal in paced.items()
                    if source not in reached and source.item is crystal and source.locked
                    and crystal.classification == ItemClassification.useful]
            for source, target in match_crystal_targets(state, late, reached, deadline).items():
                swap_location_item(source, target, check_locked=False)
                source.locked, target.locked = False, True
                swaps.append((source, target))
        validate_early_items(world, players)
        if swaps and (not world.can_beat_game() or not world.fulfills_accessibility()):
            raise FillError('Time Crystal repair failed beatability or accessibility validation')
    except Exception:
        for source, target in reversed(swaps):
            swap_location_item(source, target, check_locked=False)
            source.locked, target.locked = True, False
        raise


WEAPON_RANKS = "DCBAS"
PERSONAL_WEAPON_OWNERS = {
    "MIID_Liberation": "Alear", "MIID_WilleGlanz": "Alear",
    "MIID_Misericorde": "Veyle", "MIID_Obscurite": "Veyle",
}


def starter_gear(plans, catalogue, equipment):
    jobs = {job['id']: job for job in catalogue['classes']}
    people = {person['id']: person['name'] for person in catalogue['characters']}
    usable = set()
    for plan in plans:
        job = jobs[plan['class']]
        for code, item in equipment.items():
            kind = item['kind']
            if not plan['selected_weapon_mask'] & (1 << kind):
                continue
            if item['equip_condition'] and PERSONAL_WEAPON_OWNERS.get(item['name_key']) != people[plan['pid']]:
                continue
            # All eligible starting jobs have plain ranks. Plus ranks occur on promotions.
            if WEAPON_RANKS.index(item['rank']) <= WEAPON_RANKS.index(job['weapon_ranks'][str(kind)]):
                usable.add(code)
    return usable


def pace_equipment(world, players, catalogue, allowed_codes):
    equipment = {item['code']: item for item in catalogue['equipment'] if item['code'] in allowed_codes}
    usable = {p: starter_gear(world.worlds[p].production_start['characters'], catalogue, equipment)
              for p in players}
    locations = sorted(world.get_filled_locations())
    by_owner = {}
    for loc in locations:
        item = loc.item
        if (not loc.locked and isinstance(loc.address, int) and not item.advancement
                and item.game == 'Fire Emblem Engage' and item.code in equipment):
            by_owner.setdefault(item.player, []).append(loc)
    state, bands = reachable_by_band(world, players, locations, (3, 9, 16, 26))
    for owner, slots in by_owner.items():
        rng = world.worlds[owner].random
        recipients = world.groups[owner]['players'] if owner in world.groups else (owner,)
        rng.shuffle(slots)
        # Draw the opening first while the whole kit is available. Other checks
        # draw in random order so late checks also have a chance at low ranks.
        slots.sort(key=lambda loc: bands.get(loc) != 3)
        for i, target in enumerate(slots):
            cap = bands.get(target, 26)
            candidates = []
            weights = []
            for source in slots[i:]:
                if source != target and not (source.can_fill(state, target.item, False)
                                             and target.can_fill(state, source.item, False)):
                    continue
                code = source.item.code
                rank = WEAPON_RANKS.index(equipment[code]['rank'])
                direction = -1 if cap <= 9 else 1 if cap > 16 else 0
                weight = 10 + direction * (rank - 2)
                if cap == 3:
                    # A shared item gets proportional credit for its member parties.
                    weight *= 1 + 2 * sum(code in usable[p] for p in recipients) / len(recipients)
                candidates.append(source)
                weights.append(weight)
            chosen = rng.choices(candidates, weights=weights)[0]
            if chosen != target:
                swap_location_item(chosen, target)


def pace_second_emblems(world, players, stock):
    """Aim the first additional distinct Emblem at a band, respecting existing dependencies."""
    locations = sorted(world.get_filled_locations())
    sources = {p: [] for p in players}
    starts = {}
    for p in players:
        slot = world.worlds[p]
        starters = set(slot.production_start['emblems'])
        starts[p] = {r['name'] for gid, r in slot.goal_emblems().items() if gid not in starters}
    for loc in locations:
        item = loc.item
        if not isinstance(loc.address, int) or item.game != 'Fire Emblem Engage':
            continue
        owners = world.groups[item.player]['players'] if item.player in world.groups else (item.player,)
        for p in owners:
            if p in starts and item.name in starts[p]:
                sources[p].append(loc)

    # Only move a reward later when every check through Chapter 10 opens at
    # the same stage without the movable Emblems. This also protects other
    # games' access rules and the Chapter 4 permanent-roster witness.
    movable = {loc for rows in sources.values() for loc in rows if not loc.locked}
    caps = tuple(range(1, 11))
    _, original = reachable_by_band(world, players, locations, caps)
    state, reached = reachable_by_band(world, players, locations, caps, movable)
    can_delay = original == reached
    # A player can buy any single stock entry first. Its sticker price
    # bounds how early it could be bought; the reserved budget still proves
    # it affordable by the end of the window.
    earliest = original.copy()
    prices = {row['name']: row['price'] for row in stock}
    for loc in locations:
        if loc.player in players and loc.name in prices:
            gold = 2000
            chapter = 1
            for clear, payout in FIRST_CLEAR_GOLD.items():
                if gold >= prices[loc.name]:
                    break
                gold += payout
                chapter = clear
            earliest[loc] = chapter
    for p, rows in sources.items():
        if any(i.game == 'Fire Emblem Engage' and i.name in starts[p] for i in world.precollected_items[p]):
            continue
        rng = world.worlds[p].random
        lower, upper = rng.choices(((1, 3), (4, 6), (7, 9)), weights=(15, 70, 15))[0]
        early = [loc for loc in rows if earliest.get(loc, 11) < lower]
        # Shared and fixed rewards already reachable by any member stay put.
        if early and (not can_delay or any(loc.locked or loc.item.player != p for loc in early)):
            continue
        present = any(earliest.get(loc, 11) >= lower and original.get(loc, 11) <= upper for loc in rows)
        candidates = early or ([] if present else [loc for loc in rows if not loc.locked])
        rng.shuffle(candidates)
        for source in candidates:
            # One reward supplies the preferred window. Any other displaced
            # opening rewards may also land in Brodia.
            last = 9 if early and present else upper
            targets = [loc for loc, cap in reached.items()
                       if earliest.get(loc, 11) >= lower and lower <= cap <= last and can_swap(state, source, loc)]
            if not targets:
                continue
            target = rng.choice(targets)
            swap_location_item(source, target)
            target.locked = True
            # Member views of a linked reward must follow its new location.
            for member in world.groups.get(target.item.player, {}).get('players', ()):
                if source in sources[member]:
                    sources[member][sources[member].index(source)] = target
            present = True
            if not early:
                break
