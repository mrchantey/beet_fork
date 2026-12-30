#!/usr/bin/env python3
"""Lists each fork against its upstream: the release it is based on, upstream's latest
release on crates.io, and its upstream pull request's state. Exits 1 if any fork is
based on an older release than upstream's latest, so a suite running it fails. A patch is
based on the release beet's lock holds, which beet's own check keeps it to, so one behind
is told and never fails. A fork that `stays` on its base past a release it cannot move
onto is told why, and is behind again at the next."""
import re
import subprocess
import sys
import tomllib
from pathlib import Path

root = Path(__file__).resolve().parent


def version(text):
    return tuple(int(part) for part in re.findall(r"\d+", text.split("-")[0])[:3])


def latest(crate):
    found = subprocess.check_output(["cargo", "search", crate, "--limit", "1"], text=True, stderr=subprocess.DEVNULL)
    match = re.match(rf'^{re.escape(crate)} = "([^"]+)"', found)
    if not match:
        sys.exit(f"upstream: crates.io has no crate named {crate}")
    return match.group(1)


def pr_state(url):
    if not url:
        return "none opened"
    return subprocess.check_output(["gh", "pr", "view", url, "--json", "state", "-q", ".state"], text=True).strip().lower()


behind = False
for manifest in sorted(root.glob("*/Cargo.toml")):
    fork = tomllib.loads(manifest.read_text())["package"]["metadata"]["beet_fork"]
    newest = latest(fork["crate"])
    stale = version(newest) > version(fork["base"])
    stays = fork.get("stays")
    held = stale and stays is not None and version(newest) <= version(stays["past"])
    behind |= stale and not held and not fork.get("patch", False)
    print(
        f"{manifest.parent.name}: based on {fork['base']}, upstream's latest {newest}"
        f"{f' (stays until {stays["until"]})' if held else ' (behind)' if stale else ''}, pull request {pr_state(fork.get('pr'))}"
    )
sys.exit(1 if behind else 0)
