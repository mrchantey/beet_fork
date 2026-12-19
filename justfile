# Each fork's upstream: the release it is based on, upstream's latest and its pull request.
upstream:
	./upstream.py

# Every fork's suite with every feature, as its upstream's CI runs it, after checking none
# is behind its upstream.
test: upstream
	#!/usr/bin/env bash
	set -euo pipefail
	for manifest in */Cargo.toml; do
		CI=1 cargo test --manifest-path "$manifest" --all-features --all-targets --no-fail-fast
	done
