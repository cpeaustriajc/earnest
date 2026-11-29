default: check

check:
    #!/usr/bin/env bash
    set -uo pipefail
    tmp_dir=$(mktemp -d)
    trap 'rm -rf "$tmp_dir"' EXIT

    just format >"$tmp_dir/format.log" 2>&1 &
    pid_format=$!
    just unused-dependencies >"$tmp_dir/machete.log" 2>&1 &
    pid_machete=$!
    just dependencies >"$tmp_dir/deny.log" 2>&1 &
    pid_deny=$!
    bun install --frozen-lockfile >"$tmp_dir/bun.log" 2>&1 &
    pid_bun=$!

    fast_failed=0
    for entry in \
      "format|$pid_format|$tmp_dir/format.log" \
      "unused-dependencies|$pid_machete|$tmp_dir/machete.log" \
      "dependencies|$pid_deny|$tmp_dir/deny.log" \
      "bun install|$pid_bun|$tmp_dir/bun.log"
    do
      IFS='|' read -r name pid log <<< "$entry"
      if ! wait "$pid"; then
        printf '\n=== %s failed ===\n' "$name" >&2
        cat "$log" >&2
        fast_failed=1
      fi
    done
    [ "$fast_failed" -eq 0 ] || exit 1

    just _typescript-non-cli >"$tmp_dir/ts.log" 2>&1 &
    pid_ts=$!
    just _docs-build >"$tmp_dir/docs.log" 2>&1 &
    pid_docs=$!

    cargo_rc=0
    for step in lint lint-library test verify models _cli-test; do
      just "$step" || { cargo_rc=1; break; }
    done

    failed=$cargo_rc
    for entry in \
      "typescript|$pid_ts|$tmp_dir/ts.log" \
      "docs|$pid_docs|$tmp_dir/docs.log"
    do
      IFS='|' read -r name pid log <<< "$entry"
      if ! wait "$pid"; then
        printf '\n=== %s failed ===\n' "$name" >&2
        cat "$log" >&2
        failed=1
      fi
    done

    [ "$failed" -eq 0 ] || exit 1
    [ ! -f .claude/hooks/stop_check.sh ] || bash .claude/hooks/stop_check.sh --record

format:
    cargo fmt --check

lint:
    cargo clippy --all-targets --locked -- -D warnings

lint-library:
    CLIPPY_CONF_DIR=lints/threads cargo clippy --workspace --exclude earnest_threads --exclude earnest_check --exclude earnest_ir --lib --bins --no-deps --locked -- -D warnings
    CLIPPY_CONF_DIR=lints/search cargo clippy -p earnest_check -p earnest_ir --lib --no-deps --locked -- -D warnings

dependencies:
    cargo deny check

unused-dependencies:
    cargo machete

_typescript-fast:
    #!/usr/bin/env bash
    set -uo pipefail
    cmp LICENSE packages/cli/LICENSE &&
      cmp LICENSE packages/model/LICENSE &&
      cmp LICENSE.LESSER packages/model/LICENSE.LESSER &&
      cmp LICENSE packages/xstate/LICENSE &&
      cmp LICENSE.LESSER packages/xstate/LICENSE.LESSER || exit 1
    tmp_dir=$(mktemp -d)
    trap 'rm -rf "$tmp_dir"' EXIT
    pids=()
    logs=()
    cmds=(
      "bunx oxlint packages tasks/conformance tasks/benchmark tasks/models"
      "bun run --cwd packages/model typecheck"
      "bun run --cwd packages/model format"
      "bun run --cwd packages/cli typecheck"
      "bun run --cwd packages/cli format"
      "bun run --cwd packages/xstate typecheck"
      "bun run --cwd packages/xstate format"
    )
    i=0
    for cmd in "${cmds[@]}"; do
      log="$tmp_dir/ts_$i.log"
      eval "$cmd" >"$log" 2>&1 &
      pids+=($!)
      logs+=("$log")
      i=$((i + 1))
    done
    rc=0
    idx=0
    while [ "$idx" -lt "${#pids[@]}" ]; do
      if ! wait "${pids[$idx]}"; then
        cat "${logs[$idx]}" >&2
        rc=1
      fi
      idx=$((idx + 1))
    done
    exit "$rc"

_typescript-non-cli: _typescript-fast
    bun run --cwd packages/model test
    bun run --cwd packages/xstate test

_cli-test:
    bun run --cwd packages/cli test

typescript:
    bun install --frozen-lockfile
    just _typescript-non-cli
    just _cli-test

_docs-build:
    ASTRO_TELEMETRY_DISABLED=1 bun run --cwd apps/docs build

docs:
    bun install --frozen-lockfile
    just _docs-build

test:
    cargo test --locked

tlc:
    cargo build --release --locked -p earnest-cli
    for model in tasks/conformance/models/*.model.ts tasks/conformance/models/*.rs tasks/conformance/twins/*.model.ts tasks/conformance/twins/*.rs tasks/conformance/agreement/*.model.ts tasks/conformance/agreement/*.rs tasks/models/src/pool.rs tasks/models/src/cache.rs tasks/models/src/outcome.rs packages/xstate/test/models/*.model.ts; do target/release/earnest confirm --tlc target/tools/tla2tools.jar "$model" || exit 1; done
    cargo clippy --locked -p earnest_break_it --features tlc --test tlc -- -D warnings
    cargo test --locked -p earnest_break_it --features tlc --test tlc

tla-rs:
    cargo install tla-tools --locked --version 0.3.0 --root target/tools
    cargo build --release --locked -p earnest-cli
    for model in tasks/conformance/models/*.model.ts tasks/conformance/models/*.rs tasks/conformance/twins/*.model.ts tasks/conformance/twins/*.rs; do target/release/earnest confirm --tla-rs target/tools/bin/tla-rs "$model" || exit 1; done
    cargo clippy --locked -p earnest_break_it --features tla_rs --test tla_rs -- -D warnings
    cargo test --locked -p earnest_break_it --features tla_rs --test tla_rs

benchmark:
    cargo build --release --locked -p earnest-cli
    cargo run --release --locked -p earnest_benchmark -- --runs 5

counts:
    cargo build --release --locked -p earnest-cli
    cargo run --release --locked -p earnest_benchmark -- --counts

record-counts:
    cargo build --release --locked -p earnest-cli
    cargo run --release --locked -p earnest_benchmark -- --counts --record

same-answers commit:
    python3 -I tasks/answers/same.py {{ commit }}

changelog *args:
    python3 -I .github/scripts/changelog.py {{ args }}

verify:
    cargo verus focus

models:
    cargo build --release --locked -p earnest-cli
    target/release/earnest verify --no-cache tasks/models

mutants:
    cargo mutants --jobs {{ num_cpus() }} --timeout 30 --build-timeout 300

fix:
    cargo fmt
    cargo clippy --all-targets --locked --fix --allow-dirty --allow-staged
