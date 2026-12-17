SHELL := /bin/bash

.DEFAULT_GOAL := help

WORKSPACE ?= $(CURDIR)
PROJECT_NAME ?= specnative-agent
LOG_FILE ?= /var/log/$(PROJECT_NAME)/log-make-$(shell date -u +%Y%m%dT%H%M%SZ).log

include helpers/mk/rust.mk
include helpers/mk/asn.mk
include helpers/mk/container.mk
include helpers/mk/docs.mk
