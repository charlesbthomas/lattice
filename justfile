default: check

build:
    cargo build

run:
    cargo run --bin lattice

test:
    cargo test --workspace

fmt:
    cargo fmt --all

fmt-check:
    cargo fmt --all -- --check

clippy:
    cargo clippy --workspace -- -D warnings

check: fmt-check
    cargo check --workspace
    cargo clippy --workspace -- -D warnings
    cargo test --workspace
