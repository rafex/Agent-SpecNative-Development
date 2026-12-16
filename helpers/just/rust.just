# Fachada de tareas operativas de ASN en Rust. La lógica vive en helpers/shell/rust.sh.

rust_manifest := env_var_or_default("RUST_MANIFEST", "source/backend/rust/asn/Cargo.toml")
rust_log_file := env_var_or_default("SPECNATIVE_RUST_LOG_FILE", "/var/log/specnative-agent/log-rust-just.log")

_run_rust goal *args:
    bash "helpers/shell/rust.sh" --workspace "{{ workspace }}" --project-name "{{ project_name }}" --manifest "{{ rust_manifest }}" --goal "{{ goal }}" --log-file "{{ rust_log_file }}" -- {{ args }}

rust-build:
    just _run_rust build

rust-test:
    just _run_rust test

rust-lint:
    just _run_rust lint

rust-format:
    just _run_rust format

rust-check:
    just _run_rust check

rust-run *args:
    just _run_rust run {{ args }}

rust-clean:
    just _run_rust clean
