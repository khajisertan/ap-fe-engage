# Testing the Engage APWorld

Use the packaged world for generation tests. The [fuzz-meta YAML](../tests/fuzz-meta/fe_engage.yaml)
is a separate input for the fuzzer. Players and hosts do not need it.

## Build and check the package

From the Engage repository root, build the candidate and run the integration
tests with a local [Archipelago checkout](https://github.com/ArchipelagoMW/Archipelago).
Use a Python environment with that checkout's dependencies installed.

```sh
python tools/package_campaign_world.py --output artifacts/fe_engage.apworld
python tools/validate_item_eligibility.py /path/to/Archipelago
```

The second command builds a temporary APWorld from the same source and checks
catalogue construction, starting inventories, forced placements, linked rewards
and shop access. It also tests that late placements requiring replay gold fail
in solo and two-player rooms.

## Run the index checks in Waimea

1. Open [Waimea](https://aptests.ionium.fyi/) and select `artifacts/fe_engage.apworld`.
2. Under **Fuzz meta (YAML)**, select `tests/fuzz-meta/fe_engage.yaml`.
3. Enable unit tests and all 11 fuzz variants, including Universal Tracker.
   For the full pre-release run, use 5,000 generations each for default and
   no-restrictive-starts, and 500 for each of the nine targeted checks.
4. Save the report ZIP before closing the tab. Record the package revision,
   Archipelago version and run counts alongside the report.

Check ignored runs and timeouts as well as failures. A variant with every run
ignored tested nothing. If most inputs are ignored, check that the report lists
the meta YAML as provided. The index's own CI makes the final determination.

## Run randomized generations locally

For a quick check, use a disposable Archipelago source checkout. The following
commands were tested with Archipelago 0.6.9, Python 3.13 and
[Archipelago-fuzzer 0.7.0](https://github.com/Eijebong/Archipelago-fuzzer/blob/a12623c33ad110818111b36aab47839573aadbbe/fuzz.py).

Copy the linked `fuzz.py` next to Archipelago's `Generate.py`. Put the candidate
`fe_engage.apworld` in that checkout's `custom_worlds/` and copy the fuzz-meta
file next to `fuzz.py` as `fe_engage.yaml`. Run these commands from the
Archipelago checkout with its Python environment active.

**The fuzzer deletes the previous `fuzz_output/` directory at startup.**
Save or rename each run's output before starting the next one.

```sh
python fuzz.py -g fe_engage -m fe_engage.yaml -j 4 -t 60 -n 1 -r 50 --dump-ignored
```

Inspect `fuzz_output/report.json` and save the output. Then test two Engage slots per room.

```sh
python fuzz.py -g fe_engage -m fe_engage.yaml -j 4 -t 60 -n 2 -r 50 --dump-ignored
```

For changes to generation logic, increase `-r` to 10000 for solo rooms and 2000
for pairs. These runs exercise generation and archive creation. Waimea's
targeted hooks check additional properties such as determinism and tracker
agreement. To reproduce a failure, keep the original seed and every player
YAML from that room. Repeating a randomized batch draws new inputs.

## Why the overrides matter

- Both Alear hair colors accept custom text, but arbitrary strings usually fail
  color validation. The meta file selects Engage's supported `random` value
  for each color.
- DLC class rolls require class randomization. The meta file disables them
  only when `randomize_classes` is `off`, leaving both choices available otherwise.

These checks cover the Python generator. Verify native behavior such as item
delivery, saving and reconnecting in game when a change affects those paths.
