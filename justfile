# Everyday commands. Run `just` to list them.

# The folder `just shop` loads the cookbook's SQLite shop and settings into. Exported, so the
# cookbook's data sources, whose SQLite file is `${DBROVER_COOKBOOK}/shop.db`, connect from
# `just run`.
export DBROVER_COOKBOOK := justfile_directory() / "target" / "cookbook"

# List the recipes.
default:
    @just --list

# Check formatting and run clippy, as CI does.
lint:
    cargo fmt --all --check
    cargo clippy --workspace --all-targets --all-features -- -D warnings

# Format every crate.
format:
    cargo fmt --all

# Run the app; arguments go to DbRover, e.g. `just run --version`.
run *args:
    cargo run -p dbrover-app -- {{ args }}

# Tests that need a database server are skipped unless its DBROVER_TEST_*_URL is set; after
# `docker compose up -d --wait`, `set -a; . ./test-servers.env; set +a` sets them all (see the
# README). Not loaded here, so `just test` still works with no server running.
# Arguments replace `--workspace` rather than add to it, because cargo ignores `-p` when
# `--workspace` is also given.

# Run every test, or pass cargo test arguments, e.g. `just test -p dbrover-sql`.
test *args:
    cargo test {{ if args == "" { "--workspace" } else { args } }}

# Needs cargo-llvm-cov (`cargo install cargo-llvm-cov`). The test servers work as for `just test`.
# The instrumented build has a target directory of its own (target/llvm-cov-target), so the first
# run rebuilds everything, DuckDB included.

# Measure the tests' coverage into target/llvm-cov/html; `just coverage --open` opens it.
coverage *args:
    cargo llvm-cov --workspace --html {{ args }}

# The cookbook's sample data (docs/cookbook.md): the bike shop on the PostgreSQL, MongoDB and
# MinIO test servers and in a SQLite file, and a settings folder with a data source for each.
# Running it again starts over. The SQLite file needs the sqlite3 program, which macOS and most
# Linux systems have; on Windows, run it from Git Bash with sqlite3 on its PATH.

# Load the cookbook's sample shop onto the test servers, and write a settings folder for it.
shop:
    #!/usr/bin/env sh
    set -eu
    if ! command -v sqlite3 >/dev/null 2>&1; then
        echo "just shop needs the sqlite3 program: install it (apt install sqlite3, brew install sqlite)." >&2
        exit 1
    fi
    docker compose up -d --wait postgres mongo minio ssh
    docker compose exec -T -e PGOPTIONS='-c client_min_messages=warning' postgres \
        psql -q -v ON_ERROR_STOP=1 -U dbrover -d dbrover < examples/cookbook/shop-postgres.sql
    docker compose exec -T mongo mongosh --quiet -u dbrover -p dbrover \
        --authenticationDatabase admin dbrover < examples/reports/shop-customers.js > /dev/null
    # The bucket is copied from docker/minio/dbrover when the service starts; copied again here
    # in case the service was already running when the archive's files changed.
    docker compose exec -T minio mc mirror --quiet --overwrite /fixtures local/dbrover > /dev/null
    mkdir -p "$DBROVER_COOKBOOK/settings/reports"
    rm -f "$DBROVER_COOKBOOK/shop.db"
    sqlite3 "$DBROVER_COOKBOOK/shop.db" < examples/reports/shop.sql
    cp examples/cookbook/data_sources.toml "$DBROVER_COOKBOOK/settings/data_sources.toml"
    # The example reports that run on the shop; the battery examples read other data sources.
    rm -f "$DBROVER_COOKBOOK/settings/reports/"*.toml
    for report in sales-by-category sales-by-week order-history net-by-category; do
        cp "examples/reports/$report.toml" "$DBROVER_COOKBOOK/settings/reports/"
    done
    cp examples/cookbook/reports/*.toml "$DBROVER_COOKBOOK/settings/reports/"
    echo "The shop is loaded. Open DbRover on it with:"
    echo "  just run --config-dir \"$DBROVER_COOKBOOK/settings\""
