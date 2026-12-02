set shell := ["bash", "-euo", "pipefail", "-c"]

book := "book/2.5e"

# Serve the rendered book (book/2.5e/_book/) at http://localhost:PORT and open it
preview port="8000":
    @echo "Serving {{book}}/_book/ at http://localhost:{{port}} (Ctrl-C to stop)"
    @(sleep 1 && open "http://localhost:{{port}}") &
    python3 -m http.server {{port}} --bind 127.0.0.1 --directory {{book}}/_book

# Read the book in the terminal, built from reader/ (arguments go to dsatcl)
reader *args:
    cd reader && cargo run --release --quiet -p dsatcl -- {{args}}

# Read any Quarto book with tomes, built from reader/ (arguments go to tomes)
tomes *args:
    cd reader && cargo run --release --quiet -p tomes -- {{args}}

# Test the reader
reader-test:
    cd reader && cargo test

# Build the tomes and dsatcl wheels (in reader/target/wheels)
reader-wheel:
    cd reader && uvx maturin build --release && uvx maturin build --release -m dsatcl/Cargo.toml
