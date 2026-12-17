# Módulo make de ASN en Rust. Sin lógica: delega en helpers/shell/rust.sh (regla 01).
RUST_HELPER ?= helpers/shell/rust.sh
RUST_MANIFEST ?= source/backend/rust/asn/Cargo.toml
RUST_RELEASE ?=
RUST_LOG_FILE ?= /var/log/$(PROJECT_NAME)/log-rust-$(shell date -u +%Y%m%dT%H%M%SZ).log

.PHONY: rust-build rust-test rust-lint rust-format rust-check rust-run rust-clean

define run_rust
	bash "$(RUST_HELPER)" \
		--workspace "$(WORKSPACE)" \
		--project-name "$(PROJECT_NAME)" \
		--manifest "$(RUST_MANIFEST)" \
		$(if $(RUST_RELEASE),--release) \
		--goal "$(1)" \
		--log-file "$(RUST_LOG_FILE)"
endef

rust-build:
	@$(call run_rust,build)

rust-test:
	@$(call run_rust,test)

rust-lint:
	@$(call run_rust,lint)

rust-format:
	@$(call run_rust,format)

rust-check:
	@$(call run_rust,check)

rust-run:
	@$(call run_rust,run)

rust-clean:
	@$(call run_rust,clean)
