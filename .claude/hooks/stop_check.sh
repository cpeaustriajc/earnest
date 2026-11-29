#!/usr/bin/env bash
set -uo pipefail

resolve_root() {
  local mode="${1:-}"
  if [ "$mode" != "--record" ]; then
    local hook_cwd=""
    if command -v jq >/dev/null 2>&1; then
      hook_cwd=$(jq -r '.cwd // empty' 2>/dev/null || true)
    fi
    if [ -n "$hook_cwd" ] && [ -f "$hook_cwd/justfile" ]; then
      cd "$hook_cwd" || exit 2
    elif [ -n "${CLAUDE_PROJECT_DIR:-}" ] && [ -d "$CLAUDE_PROJECT_DIR" ]; then
      cd "$CLAUDE_PROJECT_DIR" || exit 2
    fi
  fi
  local top
  top=$(git rev-parse --show-toplevel 2>/dev/null) || return 1
  cd "$top" || return 1
}

hash_stream() {
  if command -v shasum >/dev/null 2>&1; then
    shasum | cut -d' ' -f1
  else
    sha256sum | cut -d' ' -f1
  fi
}

hash_file() {
  if command -v shasum >/dev/null 2>&1; then
    shasum -- "$1"
  else
    sha256sum -- "$1"
  fi
}

tree_fingerprint() {
  {
    git rev-parse HEAD 2>/dev/null || true
    git diff HEAD --binary 2>/dev/null || true
    while IFS= read -r -d '' untracked; do
      if [ -L "$untracked" ]; then
        printf 'link:%s:%s\n' "$untracked" "$(readlink "$untracked")"
      elif [ -f "$untracked" ]; then
        hash_file "$untracked" 2>/dev/null || true
      fi
    done < <(git ls-files --others --exclude-standard -z 2>/dev/null)
  } | hash_stream
}

category_fingerprint() {
  if [ "$#" -eq 0 ]; then
    printf 'clean\n'
    return
  fi
  {
    git rev-parse HEAD 2>/dev/null || true
    git diff HEAD --binary -- "$@" 2>/dev/null || true
    while IFS= read -r -d '' untracked; do
      if [ -L "$untracked" ]; then
        printf 'link:%s:%s\n' "$untracked" "$(readlink "$untracked")"
      elif [ -f "$untracked" ]; then
        hash_file "$untracked" 2>/dev/null || true
      fi
    done < <(git ls-files --others --exclude-standard -z -- "$@" 2>/dev/null)
  } | hash_stream
}

collect_changed_categories() {
  rust_files=()
  ts_files=()
  docs_files=()
  local path
  while IFS= read -r -d '' path; do
    [ -n "$path" ] || continue
    case "$path" in
      *.rs|Cargo.toml|*/Cargo.toml|Cargo.lock|clippy.toml|lints/*)
        rust_files+=("$path")
        ;;
    esac
    case "$path" in
      packages/*|package.json|bun.lock|LICENSE|LICENSE.LESSER|tasks/*.ts|tasks/*.tsx|tasks/*.js|tasks/*.mjs|tasks/*.cjs)
        ts_files+=("$path")
        ;;
    esac
    case "$path" in
      apps/docs/*|package.json|bun.lock)
        docs_files+=("$path")
        ;;
    esac
  done < <(
    git diff --name-only --no-renames -z HEAD 2>/dev/null || true
    git ls-files --others --exclude-standard -z 2>/dev/null || true
  )
}

write_stamp() {
  local path="$1" value="$2"
  local dir
  dir=$(dirname "$path")
  [ -d "$dir" ] || mkdir -p "$dir" 2>/dev/null || return 0
  { printf '%s\n' "$value" > "$path"; } 2>/dev/null || true
}

record_all_stamps() {
  local last_pass_file cache_dir
  last_pass_file=$(git rev-parse --git-path earnest-check-passed)
  cache_dir=$(git rev-parse --git-path earnest-stop-cache)
  write_stamp "$last_pass_file" "$(tree_fingerprint)"
  collect_changed_categories
  if [ "${#rust_files[@]}" -gt 0 ]; then
    write_stamp "$cache_dir/rust" "$(category_fingerprint "${rust_files[@]}")"
  else
    write_stamp "$cache_dir/rust" "clean"
  fi
  if [ "${#ts_files[@]}" -gt 0 ]; then
    write_stamp "$cache_dir/ts" "$(category_fingerprint "${ts_files[@]}")"
  else
    write_stamp "$cache_dir/ts" "clean"
  fi
  if [ "${#docs_files[@]}" -gt 0 ]; then
    write_stamp "$cache_dir/docs" "$(category_fingerprint "${docs_files[@]}")"
  else
    write_stamp "$cache_dir/docs" "clean"
  fi
}

run_rust_fast() {
  local tmp_dir="$1"
  local fmt_log="$tmp_dir/fmt.log"
  local machete_log="$tmp_dir/machete.log"
  local clippy_log="$tmp_dir/clippy.log"
  local rc=0

  cargo fmt --check >"$fmt_log" 2>&1 &
  local pid_fmt=$!
  cargo machete >"$machete_log" 2>&1 &
  local pid_machete=$!
  {
    cargo clippy --all-targets --locked -- -D warnings &&
      just lint-library
  } >"$clippy_log" 2>&1 &
  local pid_clippy=$!

  if ! wait "$pid_fmt"; then
    cat "$fmt_log"
    rc=1
  fi
  if ! wait "$pid_machete"; then
    cat "$machete_log"
    rc=1
  fi
  if ! wait "$pid_clippy"; then
    cat "$clippy_log"
    rc=1
  fi
  return "$rc"
}

run_ts_fast() {
  just _typescript-fast
}

run_docs_fast() {
  just _docs-build
}

if [ "${1:-}" = "--record" ]; then
  resolve_root "--record" || exit 0
  record_all_stamps
  exit 0
fi

resolve_root || exit 0

[ -n "$(git status --porcelain)" ] || exit 0

last_pass_file=$(git rev-parse --git-path earnest-check-passed)
full_fp=$(tree_fingerprint)
[ "$(cat "$last_pass_file" 2>/dev/null)" = "$full_fp" ] && exit 0

cache_dir=$(git rev-parse --git-path earnest-stop-cache)
mkdir -p "$cache_dir" 2>/dev/null || true

collect_changed_categories

run_rust=0
run_ts=0
run_docs=0
rust_fp=""
ts_fp=""
docs_fp=""

if [ "${#rust_files[@]}" -gt 0 ]; then
  rust_fp=$(category_fingerprint "${rust_files[@]}")
  if [ "$(cat "$cache_dir/rust" 2>/dev/null)" != "$rust_fp" ]; then
    run_rust=1
  fi
fi

if [ "${#ts_files[@]}" -gt 0 ]; then
  ts_fp=$(category_fingerprint "${ts_files[@]}")
  if [ "$(cat "$cache_dir/ts" 2>/dev/null)" != "$ts_fp" ]; then
    run_ts=1
  fi
fi

if [ "${#docs_files[@]}" -gt 0 ]; then
  docs_fp=$(category_fingerprint "${docs_files[@]}")
  if [ "$(cat "$cache_dir/docs" 2>/dev/null)" != "$docs_fp" ]; then
    run_docs=1
  fi
fi

if [ "$run_rust" -eq 0 ] && [ "$run_ts" -eq 0 ] && [ "$run_docs" -eq 0 ]; then
  exit 0
fi

command -v just >/dev/null 2>&1 || {
  echo "Stop hook: just is not on PATH. Install it, then run just check." >&2
  exit 2
}

if [ "$run_ts" -eq 1 ] || [ "$run_docs" -eq 1 ]; then
  if ! install_out=$(bun install --frozen-lockfile 2>&1); then
    printf '%s\n' "$install_out" | tail -n 80 >&2
    exit 2
  fi
fi

tmp_dir=$(mktemp -d)
trap 'rm -rf "$tmp_dir"' EXIT

pid_rust=""
pid_ts=""
pid_docs=""

if [ "$run_rust" -eq 1 ]; then
  run_rust_fast "$tmp_dir" >"$tmp_dir/rust.log" 2>&1 &
  pid_rust=$!
fi
if [ "$run_ts" -eq 1 ]; then
  run_ts_fast >"$tmp_dir/ts.log" 2>&1 &
  pid_ts=$!
fi
if [ "$run_docs" -eq 1 ]; then
  run_docs_fast >"$tmp_dir/docs.log" 2>&1 &
  pid_docs=$!
fi

failed=0
fail_log="$tmp_dir/fail.log"
: > "$fail_log"

if [ -n "$pid_rust" ]; then
  if wait "$pid_rust"; then
    write_stamp "$cache_dir/rust" "$rust_fp"
  else
    cat "$tmp_dir/rust.log" >> "$fail_log"
    failed=1
  fi
fi

if [ -n "$pid_ts" ]; then
  if wait "$pid_ts"; then
    write_stamp "$cache_dir/ts" "$ts_fp"
  else
    cat "$tmp_dir/ts.log" >> "$fail_log"
    failed=1
  fi
fi

if [ -n "$pid_docs" ]; then
  if wait "$pid_docs"; then
    write_stamp "$cache_dir/docs" "$docs_fp"
  else
    cat "$tmp_dir/docs.log" >> "$fail_log"
    failed=1
  fi
fi

if [ "$failed" -ne 0 ]; then
  tail -n 80 "$fail_log" >&2
  exit 2
fi
