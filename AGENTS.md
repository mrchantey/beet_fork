# beet_fork

The crates beet depends on that we have changed and upstream has not yet released, most of them published under our own name, `beet_fork_<crate>`, until upstream releases the change. A few are [patches](#patches), carried under the crate's own name and never published.

## When to fork

- **A dependency needs a change and upstream has not released it.** The change is made where its cause lives, in the dependency, never worked around in beet, and the fork is how it reaches beet without waiting on someone else's review and release.
- **Never a git dependency.** Beet publishes to crates.io, and a published crate cannot depend on git.
- **Never pasted into beet.** A fork keeps its upstream's license, ie hakoniwa's LGPL-3.0, which beet's MIT OR Apache-2.0 cannot hold, so it stays a crate of its own.
- **Its fixes become ours to take.** A security fix released upstream reaches beet only by moving the fork onto that release, which is why `just upstream` checks every fork against its upstream.

## The layout

```
beet_fork
├── AGENTS.md            this file, and the list of forks
├── upstream.py          each fork against its upstream, `just upstream`
├── alacritty_terminal   one folder per fork, named as upstream's crate
├── bevy_ecs             a patch
├── erased-serde         a patch
├── hakoniwa
├── littlefs2
├── mermaid-text
├── rquickjs-core
├── shrike
└── vte
```

- **The manifest** renames the package to `beet_fork_<crate>` and keeps upstream's library name (`[lib] name = "<crate>"`), so upstream's tests, docs and examples build unchanged. Its version is `<base>-beet.<n>`, the upstream release it is based on and our nth publish on it. `[package.metadata.beet_fork]` names the `upstream` repository, its `crate` and the `base` release, and the `pr` once one is opened. `exclude` leaves out of the package the large data only the fork's own tests read.
- **Beet depends on it by path and version, renamed back** to upstream's name, so beet's code never names the fork and retiring it is one line:

  ```toml
  hakoniwa = { package = "beet_fork_hakoniwa", version = "1.8.1-beet.1", path = "../beet_fork/hakoniwa" }
  ```

  A clone of beet needs `beet_fork` beside it, as `~/me` holds them.
- **The diff stays the change.** A fork holds upstream's files and our commits on them, nothing reformatted and nothing else fixed, so `git diff` against its first commit is the whole fork.

## Patches

A crate that others beet depends on use too, ie `bevy_ecs`, cannot be renamed: the graph would hold it twice. Its copy keeps upstream's name and version, and `[patch.crates-io]` puts it in the place of the released crate throughout the build:

```toml
[patch.crates-io]
bevy_ecs = { path = "../beet_fork/bevy_ecs" }
```

- **A patch changes speed or size, never an API beet calls.** Cargo reads `[patch]` from the workspace being built alone, so whoever takes beet from crates.io builds with the released crate. Beet must compile and pass against it, which the nightly checks.
- **Each repository whose binary gains declares it**, beet and beet_micro today, the latter in each of its two workspaces.
- **Its version is the one the lock holds**, or Cargo sets the patch aside with a warning and builds the released crate. `just check-patches` in each repository fails on one set aside. Moving beet to a new release of the crate moves the patch with it, as [below](#moving-onto-a-new-upstream-release), keeping upstream's version.
- **Its manifest** changes only to name released siblings where upstream names paths, to hold `[package.metadata.beet_fork]` with `patch = true`, and to allow every warning, which cargo does for a released crate alone and a check of beet's would refuse.

## Making a fork

1. Copy the crate's folder from upstream's repository at the tag of the release beet uses, never crates.io's normalized package, with the `rustfmt.toml` its repository keeps above it, if any, since beet's `just fmt` formats what beet reaches by path. Commit it alone: `fork(<crate>): <crate> <base> as released`.
2. Rename the package per the layout and commit: `fork(<crate>): publish as beet_fork_<crate>`.
3. Make the change with a test in upstream's own style, run the fork's suite (`just test`) and commit it as its own conventional commit.
4. Add its row to the forks below, point beet at it, and push.
5. Offer the change upstream (below).

Commits are the operator's, under his default git identity, never an agent's.

## Moving onto a new upstream release

`just upstream` marks a fork whose upstream has released past its base as behind, and exits 1, so a suite running it fails. Move it: copy the new tag's folder over the fork's, commit it as released, reapply our commits since the last as-released one (most often nothing at all of the change remains to apply once upstream holds it), then set `base` and the version (`<new base>-beet.1`).

A release the fork cannot move onto is named in its manifest, `stays = { past = "<release>", until = "<what would end it>" }` beside `base`, and is not behind until upstream releases past that one.

## Retiring a fork

Once upstream releases the change, beet's dependency returns to upstream's crate at that release, and the fork's folder and row are deleted.

## Publishing

A fork is published to crates.io as part of beet's own release, before the beet crates depending on it, at the version beet names, on the operator's go.

## Offering the change upstream

Every fork's change is offered upstream as a pull request, written and opened by the agent, opened only on the operator's yes. Where upstream takes no text written by an agent, ie [Bevy](https://bevy.org/learn/contribute/policies/ai/), the operator writes it himself.

1. Fork upstream's repository to the operator's GitHub account, `gh repo fork <owner>/<repo> --clone=false`, and clone the fork as scratch into `.agents/tmp/upstream/<crate>`, upstream as its second remote, `upstream`.
2. Branch from upstream's default branch, apply the same change, run upstream's tests the change touches, and commit in upstream's commit style. Push the branch to the operator's fork.
3. Write the pull request as upstream's contributors would: a title in their commit style, a body of a few sentences on what changes and why, following their CONTRIBUTING and pull request template where they have one, and beet named at most once, as the motivation. Save it to `.agents/tmp/upstream/<crate>.pr.md`, its first line the title, then show the operator the whole message and ask yes or no.
4. **Yes**: `gh pr create --repo <owner>/<repo> --head <account>:<branch> --title <title> --body-file <body>`, then record the link in the fork's row and its manifest's `pr`, and commit. **No**: change what he asks and ask again, the branch staying pushed.
5. Never open, comment on or close anything upstream, a pull request, an issue or a discussion, without his yes for that message.

## Forks

| fork | upstream | base | the change | upstream pull request |
| --- | --- | --- | --- | --- |
| `alacritty_terminal` | [alacritty/alacritty](https://github.com/alacritty/alacritty) | 0.26.0 | a `pty` feature, on by default, holds the `tty` and `event_loop` modules and what only they use, so beet takes the terminal alone, which then builds for wasm. Without it `polling` refuses every target with no poll of its own. What a program writes no longer grows without end: a cell holds at most 32 zerowidth characters, a title 1024 characters, copied for each of the 4096 the stack holds, and a link 4096 bytes. A reset reports the title it clears. `Grid::scrolled_lines` counts the lines above the screen, those no longer kept too, through a reflow as well, so beet names a line of history by its place in all a program printed. What a terminal keeps beside what it shows is read by accessors, `inactive_grid`, `tab_stops`, `scroll_region`, `active_charset`, `title` and `title_stack`, so beet writes one out for another process to take up. `CSI ! p`, DECSTR, resets the modes a program set and leaves what it drew, which upstream reads as nothing though `tput init` sends it | not yet offered |
| `bevy_ecs`, a patch | [bevyengine/bevy](https://github.com/bevyengine/bevy) | 0.20.1 | `EntityHasher` mixes in every entity of a key, where upstream keeps the last alone, so a map keyed by a pair sharing its second no longer collides whole. Bevy's queue of UI nodes is one, and took 250 ms a frame for 15,682 nodes of one surface. A lone entity hashes as it did. `EntityWorldMut::take` reads a bundle out through a `dyn` closure, so every type shares one copy of the removal where each compiled its own: 135,883 bytes less on the M5 stick, for 2 to 14 ns more a component taken on x86-64. Its `macros` and compile tests, crates of their own, are left out | not yet offered |
| `erased-serde`, a patch | [dtolnay/erased-serde](https://github.com/dtolnay/erased-serde) | 0.4.12 | an erased visitor has one method taking which of serde's 27 to call, where upstream compiles each for every type erased, called or not. It is 127,744 bytes less of the M5Stick's firmware, for 3 to 8% more instructions a read | [#126](https://github.com/dtolnay/erased-serde/pull/126), declined: upstream prefers its own form. This waits on nothing there, and is carried for as long as beet needs the room |
| `hakoniwa` | [souk4711/hakoniwa](https://github.com/souk4711/hakoniwa) | 1.8.1 | `Container::cgroups_slice` and `cgroups_scope_prefix` name the systemd slice and scope a sandbox's cgroup is made in, which upstream hardcodes as `hakoniwa.slice` and `hakoniwa-<pid>.scope`, so beet holds a sandbox beneath the slice its caller names. A slice given as an absolute path is a cgroup the caller may write itself, and the scope is made there with no systemd asked, its denial of swap written by the fork since libcgroups skips a 0, so a service delegated its own cgroup runs a sandbox where nobody is logged in. `Memory::high`, `Resources::oom_score_adj` and `Resources::oom_group` squeeze a sandbox before its limit and have the kernel kill it early and whole. A sandbox killed as it starts leaves no process behind, where its traced program, forked but not yet tied to its parent's death, stopped for ever. A sandbox starts from a process holding a mapping larger than the machine's memory and swap, ie the stacks of its threads side by side, whose fork Linux refuses: such a mapping is held apart as smaller ones for the fork (`src/fork.rs`). Its suite needs `aria2c` (Arch's `aria2`), as upstream's CI image has it | [#216](https://github.com/souk4711/hakoniwa/pull/216), closed, upstream holding the slice and scope names in its own form since [`d695070`](https://github.com/souk4711/hakoniwa/commit/d6950708), not yet released. The delegated scope, the memory settings, the end of a sandbox killed as it starts and the fork beside a large mapping are not yet offered |
| `littlefs2` | [trussed-dev/littlefs2](https://github.com/trussed-dev/littlefs2) | 0.8.1 | a folder whose path leaves no room for `/..` after it can be listed, where upstream panics, which halts a board. The `.` and `..` entries take the paths they name, and an entry whose own path is too long is an error. `Filesystem::remove_dir` leaves a file as it is, where upstream removes it. `c-stubs` holds every libc function the C calls that no Rust crate brings, `strchr`, `strspn` and `strcspn` beside `strcpy`, which now copies the terminating null. Its core crate, `littlefs2-core`, is the released one. Beet_esp's flash store is built on it | not yet offered |
| `mermaid-text` | [leboiko/markdown-reader](https://github.com/leboiko/markdown-reader) | 0.58.0 | one source draws one picture, where upstream orders what ties for a place by a hash map, so some flowcharts, state and class diagrams come out differently from run to run. It is upstream's own work, not yet released: [#92](https://github.com/leboiko/markdown-reader/pull/92) for its native layout and [#95](https://github.com/leboiko/markdown-reader/pull/95), which moves the default layout onto `ascii-dag` 0.11, applied as merged. Its emphasis in labels and its `gantt` feature, merged beside them, are left out | none to offer: both are merged upstream, and the fork retires at the next release |
| `rquickjs-core` | [DelSkayn/rquickjs](https://github.com/DelSkayn/rquickjs) | 0.14.0 | entering a context measures the stack from there with every feature, where upstream does so with `parallel` alone, which needs `std` and tokio. A runtime made at one depth of the host's stack and entered at another otherwise bounds a script by the distance between them. Beet takes the core as `rquickjs`, a crate that re-exports it and adds macros beet does not use. It stays on 0.14 past 0.15.0, which numbers its failed jobs with an `AtomicU64` the ESP32-S3 does not have, and whose `drain_jobs`, in the place of `execute_pending_job`, never returns from a script that queues jobs without end | not yet offered |
| `shrike` | [jcalabro/shrike](https://github.com/jcalabro/shrike) | 0.10.0 | the browser's clock is built with `syntax`, the feature bringing the `js-sys` it reads, so `mst` and `car` alone build for wasm. With `syntax` they build too, but at the one `wasm-bindgen` upstream pins, which beet's own pin excludes | [#11](https://github.com/jcalabro/shrike/pull/11), open |
| `vte` | [alacritty/vte](https://github.com/alacritty/vte) | 0.15.0 | with `std`, an operating system command longer than 1 MiB is read to its end and never dispatched, which upstream holds without end. `Parser::is_ground` and `Parser::partial_utf8`, and `ansi::Processor::parser`, say whether what was read so far ends mid-sequence or mid-character, so whoever takes a terminal up is told what to read first, and `ansi::Processor::preceding_char` and its setter which character is repeated next. `ansi::Handler::soft_reset` is DECSTR. `MAX_OSC_STD` is public. Beet reads a terminal's input with it and `alacritty_terminal` a program's output | not yet offered |
