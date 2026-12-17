#!/usr/bin/env bash
# Helper de Rust para ASN (reglas 01 y 08 de ether-rules).
# Capa única de ejecución: Makefile y Justfile sólo delegan aquí.
#
# Contrato de flags:
#   --goal build|test|lint|format|check|install|run|clean|help   Operación (obligatorio)
#   --manifest ruta/Cargo.toml                            Crate (por defecto source/backend/rust/asn)
#   --release                                             Compila en modo release
#   --workspace ruta                                      Raíz del repositorio
#   --project-name nombre                                 Nombre para el log de auditoría
#   --log-file ruta                                       Log de auditoría
#   --man tarea                                           Muestra docs/man_<tarea>.md y termina
#   -- args...                                            Argumentos para `cargo run`
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
source "$SCRIPT_DIR/lib/logs.sh"
source "$SCRIPT_DIR/lib/man.sh"

goal=""
workspace="$(pwd)"
project_name="specnative-agent"
manifest="source/backend/rust/asn/Cargo.toml"
release="false"
log_file=""
man_target=""
run_args=()

while [[ $# -gt 0 ]]; do
    case "$1" in
        --goal)         goal="${2:-}"; shift 2 ;;
        --workspace)    workspace="${2:-}"; shift 2 ;;
        --project-name) project_name="${2:-}"; shift 2 ;;
        --manifest)     manifest="${2:-}"; shift 2 ;;
        --release)      release="true"; shift ;;
        --log-file)     log_file="${2:-}"; shift 2 ;;
        --man)          man_target="${2:-}"; shift 2 ;;
        --)             shift; run_args=("$@"); break ;;
        *)
            echo "Flag desconocido: $1" >&2
            exit 1
            ;;
    esac
done

# --man se resuelve antes de init_log (regla 01).
if [[ -n "$man_target" ]]; then
    show_man "$man_target"
    exit 0
fi

if [[ -z "$goal" ]]; then
    echo "Falta la bandera requerida --goal" >&2
    exit 1
fi

workspace="$(cd "$workspace" && pwd)"
log_file="$(resolve_log_file "$log_file" "$project_name" "rust")"
init_log "$log_file"
echo "Audit log: $log_file"
echo "Goal: $goal"
echo "Workspace: $workspace"

cd "$workspace"

command -v cargo >/dev/null 2>&1 || { echo "No se encontró cargo. Instala Rust estable (https://rustup.rs)." >&2; exit 1; }
[[ -f "$manifest" ]] || { echo "No existe el manifiesto: $manifest" >&2; exit 1; }

cargo_args=(--manifest-path "$manifest")
profile_args=()
if [[ "$release" == "true" ]]; then
    profile_args=(--release)
fi

# clippy y rustfmt son componentes opcionales de la toolchain: si faltan, falla explícito.
require_component() {
    local subcommand="$1"
    cargo "$subcommand" --version >/dev/null 2>&1 || {
        echo "Falta el componente de Rust '$subcommand'. Instálalo con: rustup component add $subcommand" >&2
        exit 1
    }
}

case "$goal" in
    help)
        echo "ASN (source/backend/rust/asn). Cada tarea existe también como rust-<tarea>."
        echo "  build        Compilar los binarios (RUST_RELEASE=1 para release)"
        echo "  test         Ejecutar las pruebas con Cargo.lock fijo"
        echo "  check        Pruebas, compilación bloqueada y git diff --check"
        echo "  install      Instalar asn, specnative-agent, asn-mcp y asn-agent-mcp en ~/.cargo/bin"
        echo "  run          Ejecutar asn (argumentos tras --)"
        echo "  clean        Limpiar target/"
        echo "  rust-lint    cargo clippy con advertencias como errores"
        echo "  rust-format  Verificar el formato con cargo fmt --check"
        echo "  image / ci   Imagen de CI y CI en contenedor (formato, lint y pruebas)"
        echo "  docs / serve Sitio de documentación"
        echo "  man          Manual de una tarea: make man TARGET=<tarea>"
        echo ""
        echo "Alias rust-*:"
        echo "  rust-build   Compilar el binario asn (--release opcional)"
        echo "  rust-test    Ejecutar las pruebas con Cargo.lock fijo"
        echo "  rust-lint    cargo clippy con advertencias como errores"
        echo "  rust-format  Verificar el formato con cargo fmt --check"
        echo "  rust-check   Pruebas, compilación bloqueada y git diff --check"
        echo "  rust-run     Ejecutar asn (argumentos tras --)"
        echo "  rust-clean   Limpiar target/"
        ;;
    build)
        cargo build "${cargo_args[@]}" --locked "${profile_args[@]}"
        ;;
    test)
        cargo test "${cargo_args[@]}" --locked
        ;;
    lint)
        require_component clippy
        cargo clippy "${cargo_args[@]}" --locked --all-targets -- -D warnings
        ;;
    format)
        require_component fmt
        cargo fmt --manifest-path "$manifest" -- --check
        ;;
    check)
        cargo test "${cargo_args[@]}" --locked
        cargo build "${cargo_args[@]}" --locked
        git diff --check
        ;;
    install)
        cargo install --path "$(dirname "$manifest")" --locked
        ;;
    run)
        if (( ${#run_args[@]} > 0 )); then
            exec cargo run "${cargo_args[@]}" --locked "${profile_args[@]}" -- "${run_args[@]}"
        fi
        exec cargo run "${cargo_args[@]}" --locked "${profile_args[@]}"
        ;;
    clean)
        cargo clean "${cargo_args[@]}"
        ;;
    *)
        echo "Goal desconocido: $goal" >&2
        exit 1
        ;;
esac
