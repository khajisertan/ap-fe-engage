"""Network receipt budget after linking and placement; logic events are excluded."""
import json
import pkgutil

POLICY = json.loads(pkgutil.get_data(__package__, 'receipt_policy.json'))
MAX_RECEIPTS = POLICY['max_receipts']

def receipt_counts(multiworld, players):
    players = set(players)
    counts = {p: {'starting': sum(type(i.code) is int for i in multiworld.precollected_items.get(p, [])),
                  'placed': 0} for p in players}
    recipients = {p: {p} for p in players}
    for group, data in multiworld.groups.items():
        recipients[group] = players.intersection(data['players'])
    for location in multiworld.get_filled_locations():
        item = location.item
        # Match the server multidata export: code-less logic and linked events
        # do not become ReceivedItems. A group-addressed item arrives once/member.
        if type(location.address) is not int or item is None or type(item.code) is not int:
            continue
        for player in recipients.get(item.player, ()):
            counts[player]['placed'] += 1
    return {p: dict(v, total=v['starting'] + v['placed']) for p, v in counts.items()}

def validate_receipt_budget(multiworld, players):
    counts = receipt_counts(multiworld, players)
    for player, row in counts.items():
        if row['total'] > MAX_RECEIPTS:
            name = multiworld.get_player_name(player)
            raise ValueError(f'Fire Emblem Engage receipt budget exceeded for {name}: '
                             f"{row['total']} receipts ({row['starting']} starting + "
                             f"{row['placed']} placed/linked), maximum {MAX_RECEIPTS}. "
                             'Reduce start_inventory/start_inventory_from_pool or linked items/replacements. '
                             'Later manual host sends also consume this budget.')
    return counts
