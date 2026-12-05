"""Run host hardware suites with their required feature sets and panic strategy."""
import argparse
import json
import os
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
CAMPAIGN_TESTS = {
    "tracker", "autoconnect_network", "connection_status_routes", "fresh_start", "general_delivery",
    "general_linked_network", "general_mission", "general_network", "general_sessions",
    "general_store", "policy_delivery", "production_start_network", "shop_network", "queued_journal_recovery", "pending_delivery",
}

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=ROOT / "artifacts/host-matrix")
    out = parser.parse_args().output
    out.mkdir(parents=True, exist_ok=True)
    env = os.environ.copy()
    env["CARGO_HOME"] = str(ROOT / ".tools/cargo")
    tests = {path.stem for path in (ROOT / "ap-runtime/tests").glob("*.rs")}
    missing = CAMPAIGN_TESTS - tests
    if missing:
        raise ValueError(f"Host matrix references absent test suites: {sorted(missing)}")
    results = []
    groups = [("desktop", sorted(tests - CAMPAIGN_TESTS)),
              ("desktop,campaign", sorted(CAMPAIGN_TESTS)),
              ("desktop,campaign,death-link", [])]
    for features, suites in groups:
        command = ["cargo", "test", "--lib", "--no-fail-fast", "--offline", "--locked", "--manifest-path",
                   "ap-runtime/Cargo.toml", "--no-default-features", "--features",
                   features, "--config", 'profile.dev.panic="unwind"']
        for suite in suites:
            command.extend(["--test", suite])
        log = out / f"{features.replace(',', '-')}.log"
        with log.open("w", encoding="utf-8") as stream:
            result = subprocess.run(command, cwd=ROOT, env=env, stdout=stream, stderr=subprocess.STDOUT)
        results.append(dict(features=features, suites=suites, exit_code=result.returncode, command=command, log=log.name))
        print(f"{features}: {result.returncode}", flush=True)
    command = ["cargo", "check", "--offline", "--locked", "--manifest-path",
               "ap-runtime/Cargo.toml", "--no-default-features", "--features",
               "desktop,campaign,death-link", "--bins"]
    with (out / "death-link-binaries.log").open("w", encoding="utf-8") as stream:
        result = subprocess.run(command, cwd=ROOT, env=env, stdout=stream, stderr=subprocess.STDOUT)
    results.append(dict(features="desktop,campaign,death-link", exit_code=result.returncode, command=command, log="death-link-binaries.log"))
    (out / "results.json").write_text(json.dumps(results, indent=2) + "\n", encoding="utf-8")
    raise SystemExit(any(row["exit_code"] for row in results))

if __name__ == "__main__":
    main()
