# Módulo make de CI en contenedor (regla 06). Sin lógica: delega en helpers/shell/container.sh.
CONTAINER_HELPER ?= helpers/shell/container.sh
CONTAINER_RUNTIME ?=
CI_IMAGE ?= asn-ci:local
CI_CONTAINERFILE ?= Containerfile.ci
CI_GOALS ?= rust-format rust-lint rust-check
CONTAINER_LOG_FILE ?= /var/log/$(PROJECT_NAME)/log-container-$(shell date -u +%Y%m%dT%H%M%SZ).log

.PHONY: runtime image ci

define run_container
	bash "$(CONTAINER_HELPER)" \
		--action "$(1)" \
		--workspace "$(WORKSPACE)" \
		--project-name "$(PROJECT_NAME)" \
		--container-runtime "$(CONTAINER_RUNTIME)" \
		--ci-image "$(CI_IMAGE)" \
		--containerfile "$(CI_CONTAINERFILE)" \
		--goals "$(CI_GOALS)" \
		--log-file "$(CONTAINER_LOG_FILE)"
endef

runtime:
	@$(call run_container,runtime)

image:
	@$(call run_container,image)

ci:
	@$(call run_container,ci)
