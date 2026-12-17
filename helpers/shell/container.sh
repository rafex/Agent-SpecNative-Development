#!/usr/bin/env bash
# Helper de contenedores para la CI de ASN (reglas 06 y 08 de ether-rules).
# Capa única de ejecución: Makefile, Justfile y GitHub Actions sólo delegan aquí.
#
# Contrato de flags:
#   --action runtime|image|ci          Operación (obligatorio)
#   --workspace ruta                   Raíz del repositorio
#   --project-name nombre              Nombre para el log de auditoría
#   --container-runtime podman|docker  Sobrescribe la detección (podman primero, docker con aviso)
#   --ci-image nombre:tag              Imagen de CI
#   --containerfile ruta               Definición de la imagen
#   --goals "rust-check ..."           Targets de make que ejecuta `ci` dentro del contenedor
#   --log-file ruta                    Log de auditoría
#   --man tarea                        Muestra docs/man_<tarea>.md y termina
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
source "$SCRIPT_DIR/lib/logs.sh"
source "$SCRIPT_DIR/lib/man.sh"

action=""
workspace="$(pwd)"
project_name="specnative-agent"
container_runtime=""
ci_image="asn-ci:local"
containerfile="Containerfile.ci"
goals="rust-format rust-lint rust-check"
log_file=""
man_target=""

while [[ $# -gt 0 ]]; do
    case "$1" in
        --action)            action="${2:-}"; shift 2 ;;
        --workspace)         workspace="${2:-}"; shift 2 ;;
        --project-name)      project_name="${2:-}"; shift 2 ;;
        --container-runtime) container_runtime="${2:-}"; shift 2 ;;
        --ci-image)          ci_image="${2:-}"; shift 2 ;;
        --containerfile)     containerfile="${2:-}"; shift 2 ;;
        --goals)             goals="${2:-}"; shift 2 ;;
        --log-file)          log_file="${2:-}"; shift 2 ;;
        --man)               man_target="${2:-}"; shift 2 ;;
        *)
            echo "Flag desconocido: $1" >&2
            exit 1
            ;;
    esac
done

if [[ -n "$man_target" ]]; then
    show_man "$man_target"
    exit 0
fi

if [[ -z "$action" ]]; then
    echo "Falta la bandera requerida --action" >&2
    exit 1
fi

workspace="$(cd "$workspace" && pwd)"
log_file="$(resolve_log_file "$log_file" "$project_name" "container")"
init_log "$log_file"
echo "Audit log: $log_file"

resolve_runtime() {
    if [[ -n "$container_runtime" ]]; then
        echo "$container_runtime"
    elif command -v podman >/dev/null 2>&1; then
        echo "podman"
    elif command -v docker >/dev/null 2>&1; then
        echo "AVISO: Docker detectado. Podman es la opción recomendada según la regla 08-stack." >&2
        echo "docker"
    else
        echo "No hay runtime de contenedores. Instala podman (recomendado) o docker." >&2
        return 1
    fi
}

runtime="$(resolve_runtime)"
echo "Runtime: $runtime"

build_image() {
    [[ -f "$workspace/$containerfile" ]] || { echo "No existe $containerfile" >&2; exit 1; }
    echo "Construyendo $ci_image con $containerfile..."
    "$runtime" build -f "$workspace/$containerfile" -t "$ci_image" "$workspace"
}

case "$action" in
    runtime)
        ;;
    image)
        build_image
        ;;
    ci)
        build_image
        echo "CI en contenedor: make $goals"
        # El registro de cargo vive en un volumen para no descargar las dependencias en cada ejecución.
        "$runtime" run --rm \
            -v "$workspace":/workspace:Z \
            -v asn-ci-cargo-registry:/usr/local/cargo/registry \
            -w /workspace \
            "$ci_image" \
            bash -c 'for goal in "$@"; do make "$goal" RUST_LOG_FILE=/tmp/asn-ci/log-rust.log || exit $?; done' ci $goals
        ;;
    *)
        echo "Acción desconocida: $action" >&2
        exit 1
        ;;
esac
