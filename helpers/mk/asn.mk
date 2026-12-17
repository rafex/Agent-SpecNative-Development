# Tareas canónicas de ASN (regla 01). Sin lógica: los nombres genéricos delegan en
# helpers/shell/rust.sh, igual que los rust-* de helpers/mk/rust.mk.

.PHONY: help build test check install run clean man

help:
	@$(call run_rust,help)

build:
	@$(call run_rust,build)

test:
	@$(call run_rust,test)

check:
	@$(call run_rust,check)

install:
	@$(call run_rust,install)

run:
	@$(call run_rust,run)

clean:
	@$(call run_rust,clean)

man:
	@bash "$(RUST_HELPER)" --workspace "$(WORKSPACE)" --man "$(TARGET)"
