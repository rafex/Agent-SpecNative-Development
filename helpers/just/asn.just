# Tareas canónicas de ASN. La lógica vive en helpers/shell/rust.sh, como en el Makefile.

workspace := env_var_or_default("SPECNATIVE_WORKSPACE", ".")
project_name := env_var_or_default("SPECNATIVE_PROJECT_NAME", "specnative-agent")
log_file := env_var_or_default("SPECNATIVE_LOG_FILE", "/var/log/specnative-agent/log-just.log")

@default:
    just --list

help:
    just _run_rust help

build:
    just _run_rust build

test:
    just _run_rust test

check:
    just _run_rust check

install:
    just _run_rust install

run *args:
    just _run_rust run {{ args }}

batch *args:
    just _run_rust run --repo . --question-mode batch {{ args }}

clean:
    just _run_rust clean

man target:
    bash "helpers/shell/rust.sh" --workspace "{{ workspace }}" --man "{{ target }}"
