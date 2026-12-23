#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Joystery Ltd
#
# scripts/package.sh build <X.Y.Z> <folder>   makes the file that `cargo publish` uploads, from the last commit, and builds a
#                                             program with it as a user would
# scripts/package.sh check <X.Y.Z> <folder>   passes when crates.io offers this version and it is the file in the folder
#
# `check` builds nothing, so no build script of a dependency runs.
set -euo pipefail

fail() { echo "package: $1" >&2; exit 1; }

# A new program that takes the crate from the place in $1, and the fake for its tests.
new_user() {
  mkdir -p "$work/user/src"
  cat > "$work/user/Cargo.toml" <<MANIFEST
[package]
name = "user"
version = "0.0.0"
edition = "2024"

[dependencies]
beepy = { version = "=$version"$1 }

[dev-dependencies]
beepy = { version = "=$version"$1, features = ["testing"] }
MANIFEST
  cat > "$work/user/src/main.rs" <<'PROGRAM'
fn main() {
    let client = beepy::Beepy::new("bpy_test_made_up").expect("a client");
    println!("{client:?}");
}

#[test]
fn the_package_has_the_fake() {
    let fake = beepy::testing::FakeBeepy::new();
    fake.approve();
    assert!(format!("{:?}", fake.client()).contains("beepy.invalid") && fake.sent().is_empty());
}
PROGRAM
}

build() {
  local folder="$1" crate="beepy-$version.crate" files other
  # .cargo/config.toml opens the hooks of the tests in this repository. An empty RUSTFLAGS takes its place: a user has none.
  export RUSTFLAGS=
  cargo package --quiet --locked --no-verify --target-dir "$work/target"
  [ -f "$work/target/package/$crate" ] || fail "Cargo.toml has another version than $version"
  files="$(tar -tzf "$work/target/package/$crate" | sed "s|^beepy-$version/||" | sort)"
  echo "$files"
  other="$(grep -vE '^(Cargo\.toml|Cargo\.toml\.orig|Cargo\.lock|\.cargo_vcs_info\.json|README\.md|CHANGELOG\.md|LICENSE|build\.rs|src/.+\.rs)$' <<< "$files" || true)"
  [ -z "$other" ] || fail "does not belong in the package: $other"
  if grep -qx 'src/kit\.rs' <<< "$files"; then fail "the hooks of the tests are in the package"; fi
  tar -xzf "$work/target/package/$crate" -C "$work"
  new_user ", path = \"../beepy-$version\""
  (cd "$work/user" && cargo run --quiet --target-dir "$work/target" && cargo test --quiet --target-dir "$work/target")
  mkdir -p "$folder"
  cp "$work/target/package/$crate" "$folder/"
  echo "$crate can be used"
}

check() {
  local file="$1/beepy-$version.crate" ours theirs
  [ -f "$file" ] || fail "$file is missing"
  ours="$({ sha256sum "$file" 2> /dev/null || shasum -a 256 "$file"; } | cut -d ' ' -f 1)"
  new_user ""
  cd "$work/user"
  cargo fetch --quiet || fail "crates.io does not offer beepy $version"
  theirs="$(grep -A 3 '^name = "beepy"$' Cargo.lock | sed -n 's/^checksum = "\(.*\)"$/\1/p')"
  [ "$ours" = "$theirs" ] || fail "crates.io has another beepy $version than this one: $theirs, not $ours"
  echo "crates.io offers beepy $version, and it is this file"
}

command="${1:-}" version="${2:-}"
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || fail "\"$version\" is not X.Y.Z"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
case "$command" in
  build) build "${3:?the folder is missing}" ;;
  check) check "${3:?the folder is missing}" ;;
  *) fail "say build or check" ;;
esac
