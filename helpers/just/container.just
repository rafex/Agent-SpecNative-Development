# Fachada de CI en contenedor (regla 06). La lógica vive en helpers/shell/container.sh.

ci_image := env_var_or_default("CI_IMAGE", "asn-ci:local")
ci_goals := env_var_or_default("CI_GOALS", "rust-format rust-lint rust-check")
container_log_file := env_var_or_default("SPECNATIVE_CONTAINER_LOG_FILE", "/var/log/specnative-agent/log-container-just.log")

_run_container action:
    bash "helpers/shell/container.sh" --workspace "{{ workspace }}" --project-name "{{ project_name }}" --action "{{ action }}" --ci-image "{{ ci_image }}" --goals "{{ ci_goals }}" --log-file "{{ container_log_file }}"

runtime:
    just _run_container runtime

image:
    just _run_container image

ci:
    just _run_container ci
