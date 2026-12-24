"""Exercise final balancing with one transferable prerequisite and two worlds."""
import importlib.util
from enum import IntFlag
from pathlib import Path
from types import SimpleNamespace
import sys
import unittest
from unittest.mock import patch


class Classification(IntFlag):
    filler = 0
    progression = 1
    useful = 2


class State:
    def __init__(self, world):
        self.items = set()

    def collect(self, item, event, location):
        self.items.add(item.name)


class Location:
    def __init__(self, address, player, name, classification, owner=1):
        self.address = address
        self.player = player
        self.name = str(address)
        self.item = SimpleNamespace(name=name, game='Fire Emblem Engage', player=owner,
                                    code=address, classification=classification,
                                    advancement=classification == Classification.progression)
        self.locked = False
        self.requires = None
        self.allowed = True

    def __lt__(self, other):
        return self.address < other.address

    def can_reach(self, state):
        return self.requires is None or self.requires in state.items

    def can_fill(self, state, item, check_access):
        return self.allowed


def swap(a, b, check_locked=True):
    if check_locked and (a.locked or b.locked):
        raise AssertionError("unexpected locked swap")
    a.item, b.item = b.item, a.item


def load_pacing():
    path = Path(__file__).resolve().parents[1] / 'worlds/fe_engage/key_pacing.py'
    spec = importlib.util.spec_from_file_location('test_world.key_pacing', path)
    module = importlib.util.module_from_spec(spec)
    with patch.dict(sys.modules, {
        'BaseClasses': SimpleNamespace(CollectionState=State, ItemClassification=Classification),
        'Fill': SimpleNamespace(FillError=ValueError, swap_location_item=swap),
        'test_world.catalogue': SimpleNamespace(POLICY={'side_clear_floors': {}}),
    }):
        spec.loader.exec_module(module)
    return module


pacing = load_pacing()


class CrystalTests(unittest.TestCase):
    def setUp(self):
        self.crystal = Location(1, 2, 'Draconic Time Crystal', Classification.useful)
        self.crystal.requires = 'Scissors'
        self.key = Location(2, 1, 'Scissors', Classification.progression, owner=2)
        self.foreign = Location(3, 2, 'Other filler', Classification.filler, owner=2)
        self.local = Location(4, 1, 'Local filler', Classification.filler)
        locations = [self.crystal, self.key, self.foreign, self.local]
        self.chapters = {'2': 5, '4': 4}
        slot = SimpleNamespace(check_chapters=self.chapters, shop_budgets={})
        self.world = SimpleNamespace(worlds={1: slot}, get_filled_locations=lambda: locations,
                                     can_beat_game=lambda: True, fulfills_accessibility=lambda: True)
        self.crystal.locked = True
        self.world._engage_paced_crystals = {self.crystal: self.crystal.item}

    def test_moved_prerequisite_prefers_same_slot_and_preserves_on_time_placement(self):
        original = self.crystal.item
        pacing.finalize_early_items(self.world, [1])
        self.assertIs(self.crystal.item, original)
        self.chapters['2'] = 13
        pacing.finalize_early_items(self.world, [1])
        self.assertIs(self.local.item, original)
        self.assertTrue(self.local.locked)
        self.assertFalse(self.crystal.locked)

    def test_two_late_crystals_share_one_preferred_target(self):
        self.chapters['2'] = 13
        second = Location(5, 2, 'Draconic Time Crystal', Classification.useful, owner=2)
        second.requires = 'Scissors'
        second.locked = True
        self.world.get_filled_locations().append(second)
        self.world._engage_paced_crystals[second] = second.item
        self.foreign.can_fill = lambda state, item, check_access: item.player == 1
        first_item, second_item = self.crystal.item, second.item
        local_item, foreign_item = self.local.item, self.foreign.item

        # Both need the same filler when the other target is locked.
        self.foreign.locked = True
        with patch.object(pacing, 'swap_location_item', wraps=swap) as swaps:
            with self.assertRaises(ValueError):
                pacing.finalize_early_items(self.world, [1])
            swaps.assert_not_called()
        self.foreign.locked = False
        pacing.finalize_early_items(self.world, [1])
        self.assertIs(self.foreign.item, first_item)
        self.assertIs(self.local.item, second_item)
        self.assertIs(self.crystal.item, foreign_item)
        self.assertIs(second.item, local_item)
        self.assertTrue(self.local.locked and self.foreign.locked)
        self.assertFalse(self.crystal.locked or second.locked)

    def test_plando_is_preserved(self):
        self.chapters['2'] = 13
        self.world._engage_paced_crystals.clear()
        with self.assertRaises(ValueError):
            pacing.finalize_early_items(self.world, [1])
        self.assertTrue(self.crystal.locked)

    def test_no_legal_swap_or_failed_validation_restores_original(self):
        self.chapters['2'] = 13
        original = self.crystal.item
        self.foreign.locked = True
        self.local.allowed = False
        with self.assertRaises(ValueError):
            pacing.finalize_early_items(self.world, [1])
        self.local.allowed = True
        self.world.fulfills_accessibility = lambda: False
        with self.assertRaises(ValueError):
            pacing.finalize_early_items(self.world, [1])
        self.assertIs(self.crystal.item, original)
        self.assertTrue(self.crystal.locked)
        self.assertFalse(self.local.locked)
