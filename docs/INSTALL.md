# Installing Fire Emblem Engage Archipelago

**Already playing a 1.0.0 campaign?** Keep your current client, room, and save. The 1.0.1 update changes the APWorld only. You don’t need to reinstall the client or regenerate your room.

**Starting a new campaign?** The host should use the 1.0.1 `fe_engage.apworld` and the included example YAML. Each player needs Engage 2.0.0, Cobalt 1.31.0, and the Archipelago client in `Cobalt.zip`. The 1.0.0 and 1.0.1 releases include the same client. Start a **New Game** and create a new save for the new room.

**Continuing a beta campaign?** Keep using your original client, room, and save. Beta rooms and saves are incompatible with the 1.0 releases.

## Drop-in player ZIP

With Engage 2.0.0 and Cobalt 1.31.0 installed, close the game and extract the
player ZIP into the Switch SD card root or the emulator SD root. In regular
Windows Eden this is `%APPDATA%\eden\sdmc`. Portable Eden uses `user\sdmc`
beside its executable.
The resulting layout includes `engage/mods/Archipelago/libengage_ap.nro`.
Leave the included `engage/archipelago/campaign/runtime.enabled` in place.
The client applies its patches to the game’s own data as it loads. The same ZIP covers both Alear models.

When updating the drop-in, close the game and keep your save data and the
`engage/archipelago/campaign/` directory. Other mods that override the same
campaign scripts or outfit table may conflict.

## Generate and connect

Install `fe_engage.apworld` on the Archipelago generator or host (version 0.6.7
or later). Use Archipelago 0.6.9 if you want the generator to move a late Time Crystal
to an earlier reachable location when possible.

Copy the [example player YAML](Fire%20Emblem%20Engage.yaml) into your player
configuration directory and set `name` to your room slot name.
The default goal opens Chapter 26 after 20 distinct story clears and ends when you defeat Sombron. For a shorter run, see [the campaign goal options](PLAYER_GUIDE.md#what-is-the-goal-of-this-game-when-randomized).

Start Engage with Cobalt and choose New Game. During character setup,
select **Archipelago** under **Network** and enter your host, slot, and optional password.
Enter a plain `host:port` for automatic TLS detection. Use `ws://` or `wss://` to select the transport explicitly. After connecting, confirm **Start the game** and choose Casual or Classic during New Game setup. Starting without an AP connection begins an ordinary game.

In an AP campaign, **Depart** in the Somniel opens grouped mission selection. Mission rows show remaining checks, and the help text explains lock requirements. DLC groups appear when enabled and available within the campaign’s scope.

Connection settings, including the optional room password, are stored as
plaintext in `engage/archipelago/campaign/menu-settings.json` on the SD root.
Use **AP: Clear password** to remove the saved password. Remembered connection
profiles in `connection-profiles/` can also contain the password. Keep settings
and connection profiles private when sharing logs or backups.

Start a fresh New Game save for each AP run. You can load older checkpoints
from that same run. AP checks stay recorded once per run. First-clear story
gold follows the save, so re-clearing from a checkpoint taken before the
payout earns that gold without sending another AP check.

For new AP shop purchases, loading a checkpoint from before the purchase
reapplies the charge. If the checkpoint has too little gold, you can keep
playing with an outstanding balance. In Somniel, future gold goes toward
that balance before it becomes available for spending.

## Move or restore a campaign

1. Close Engage and the emulator if you are using one. Back up the player profile’s game save data together with the entire `engage/archipelago/campaign/` directory from the SD root. Keep this backup private.
2. On the destination, back up any existing saves and AP data first. Restore the game save and its matching campaign directory to their respective locations while the game is closed. The `network/` directory holds receipt history, completed checks, and the original recruit and cache outcomes. Keep its directory structure and journal files together.
3. Load the restored save. It can use the matching history offline. Use **Connect** if the destination has no remembered connection for this room and slot.

If the client reports that the save's AP journal is missing, close the game and restore the matching `network/` directory from the original SD card or backup. Reconnecting can retrieve the room's items, but only the saved journal records the recruit levels and cache contents chosen when they arrived. If the server reports conflicting receipt history, keep the local save and journal and ask the host to check the room backup before continuing.

## Campaign saves and checks

Battle checks stay pending until victory. Loading a mid-battle save restores that save’s pending checks. Retreating or restarting the attempt discards pending checks from the abandoned attempt. Victory records the checks locally so the client can send them after a disconnect. Checks collected during post-battle exploration, in the hub, or through AP shop purchases are recorded as you collect them. Checks already recorded stay checked when you load an older save.

Loading an AP save selects its campaign and tries to reconnect to the remembered room and slot. If the save has no remembered connection, use **Connect** once. A banner shows the connection result. If the room is offline, you can keep playing with items already received. Completed checks wait for reconnection. Loading an ordinary save disconnects AP.
