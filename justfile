# Each fork's upstream: the release it is based on, upstream's latest and its pull request.
upstream:
	./upstream.py

# Every fork's suite with every feature, as its upstream's CI runs it, after checking none
# is behind its upstream. `bevy_ecs` takes the features its upstream tests it with, some of
# the rest naming a backend it does not have, and skips a test of how stable Rust alone
# spells a backtrace.
test: upstream
	#!/usr/bin/env bash
	set -euo pipefail
	for manifest in */Cargo.toml; do
		features=--all-features
		filter=
		if [[ $manifest == bevy_ecs/* ]]; then
			features="--features track_location"
			filter="-- --skip filtered_backtrace_test"
		fi
		# as its upstream's CI: the rest need a nightly's docs, or tokio's threads
		if [[ $manifest == rquickjs-core/* ]]; then features="--features full-async,rust-alloc"; fi
		CI=1 cargo test --manifest-path "$manifest" $features --all-targets --no-fail-fast $filter
	done
