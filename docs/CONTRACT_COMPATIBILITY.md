# Campaign compatibility from v28

Contract 28 establishes the first supported baseline. Use a fresh room and save with the v28 pair. Finish v27 campaigns with their matching release. Future clients must exercise the v28 regression fixture before shipping. A new generator may require a newer client.

The client and APWorld hash the manifest and the named shared JSON inputs in their declared order with LF line endings. These include the ordered class catalogue, item and location identities, mission scope, reward interpretation, starter policy and receipt limits. Side mission eligibility lives in mission_policy.json because both sides use it to determine the checks a room contains.

Implementation sources and generation-only weights remain in build provenance. The APWorld packager includes Python modules and generation data independently of the compatibility manifest. Existing rooms keep their generated placements. Review any change to the wire format, journal, seeded decisions, permissions or reward semantics for compatibility even when the digest stays constant.

The v28 reader checks the exact version, supported scope and digest. For a future incompatible format, retain a tested reader for each supported baseline, including its catalogue order and binding identity. Changing an accepted digest alone cannot establish compatibility. Dropping an existing baseline requires a release decision.

## Upgrade checks

The v28-run.json fixture contains a synthetic partial campaign journal with the actual slot data and two receipts from a generated six-player room. The core test loads the original digest, applies the next receipt twice, adds a check, persists the result and verifies the prior progress. Preserve this fixture across upgrades.

For live qualification, retain the generated room, native save and matching campaign directory together. Reconnect with the next client, verify the party, reclass eligibility and previous checks, then receive one new item and report one new check. Reload and reconnect again to verify both are recorded once. Keep player saves and room credentials private.
