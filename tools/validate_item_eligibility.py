"""Test the packaged APWorld using an Archipelago checkout and its Python dependencies.

Run python tools/validate_item_eligibility.py /path/to/Archipelago
"""
import os
from pathlib import Path
import sys
import tempfile
import unittest

from package_campaign_world import world_bytes

GAME = 'Fire Emblem Engage'
RING = 'EngageLink Ring'


def generate(*slots):
    with tempfile.TemporaryDirectory() as folder:
        players = Path(folder) / 'Players'
        players.mkdir()
        for i, options in enumerate(slots, 1):
            data = {'name': f'Player{i}', 'game': GAME, GAME: options}
            (players / f'P{i}.yaml').write_text(yaml.safe_dump(data), encoding='utf-8')
        args = Generate.mystery_argparse(['--player_files_path', str(players),
            '--outputpath', folder, '--seed', '12345', '--multi', str(len(slots)),
            '--plando', 'items'])
        options, seed = Generate.main(args)
        return Main.main(options, seed)


class EligibilityTests(unittest.TestCase):
    def test_catalogue(self):
        world = generate({}).worlds[1]
        for name, code in world.item_name_to_id.items():
            with self.subTest(name=name):
                item = world.create_item(name)
                self.assertEqual((item.name, item.code, item.player), (name, code, 1))
        with self.assertRaises(ValueError):
            world.create_item('Unknown Engage reward')

    def test_disabled_starts(self):
        for option in ('start_inventory', 'start_inventory_from_pool'):
            for name in ('Nel', 'Tiki', RING):
                with self.subTest(option=option, name=name):
                    with self.assertRaisesRegex(ValueError, f"Player1: '{name}' in {option} requires"):
                        generate({option: {name: 1}})

    def test_enabled_starts(self):
        for option in ('start_inventory', 'start_inventory_from_pool'):
            items = {'Nel': 1, 'Tiki': 1, RING: 1}
            room = generate({option: items, 'fell_xenologue': True,
                             'divine_paralogues': True, 'engage_link': True}, {})
            self.assertTrue(items.keys() <= {i.name for i in room.precollected_items[1]})

    def test_forced_plando(self):
        with self.assertRaisesRegex(ValueError, "'Nel'.*requires Fell Xenologue"):
            generate({'plando_items': [dict(item='Nel', location='Chapter 1 - Clear',
                                             from_pool=False, force=True)]})

    def test_link_replacement_checks_every_recipient(self):
        link = dict(name='Shared', item_pool=['Draconic Time Crystal'],
                    replacement_item='Nel', link_replacement=True)
        base = dict(item_links=[link], start_with_time_crystal=False)
        enabled = dict(base, fell_xenologue=True)
        with self.assertRaisesRegex(ValueError, "Player2: 'Nel'.*requires Fell Xenologue"):
            generate(enabled, base)
        room = generate(enabled, enabled)
        self.assertTrue(any(loc.item.name == 'Nel' and loc.item.player in room.groups
                            for loc in room.get_filled_locations()))

    def test_late_precollection(self):
        room = generate({})
        world = room.worlds[1]
        room.push_precollected(world.create_item('Nel'))
        # Simulate a late hook before the first slot-data export.
        room._engage_early_items_verified = False
        with self.assertRaisesRegex(ValueError, "'Nel' in precollected items"):
            world.fill_slot_data()


if __name__ == '__main__':
    if len(sys.argv) < 2 or not (Path(sys.argv[1]) / 'Generate.py').is_file():
        sys.exit('Usage: python tools/validate_item_eligibility.py /path/to/Archipelago')
    ap = Path(sys.argv.pop(1)).resolve()
    sys.path.insert(0, str(ap))
    os.environ['SKIP_REQUIREMENTS_UPDATE'] = '1'
    import Utils
    with tempfile.TemporaryDirectory() as user:
        worlds = Path(user) / 'worlds'
        worlds.mkdir()
        (worlds / 'fe_engage.apworld').write_bytes(world_bytes())
        Utils.local_path.cached_path = str(ap)
        Utils.user_path.cached_path = user
        Utils.cache_path.cached_path = str(Path(user) / 'cache')
        import Generate
        import Main
        import settings
        import yaml
        settings.no_gui = True
        settings.skip_autosave = True
        unittest.main()
