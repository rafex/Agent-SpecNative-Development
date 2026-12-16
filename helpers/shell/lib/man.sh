#!/usr/bin/env bash
# Muestra docs/man_<tarea>.md (regla 01). Fuente única reutilizada por los helpers.
# Debe llamarse antes de init_log: un manual no es una acción auditable y el pipe
# de tee impediría que el renderer detecte una terminal.

show_man() {
    local target="$1"
    local manual="docs/man_${target}.md"
    if [[ ! -f "$manual" ]]; then
        echo "No existe el manual esperado: $manual" >&2
        exit 1
    fi
    cat "$manual"
}
