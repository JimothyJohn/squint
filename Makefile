# squint: thin wrapper over ./scripts and cargo. `make help` lists targets.
.DEFAULT_GOAL := help
PORT ?= 8080
DEVICE ?= 0
ESP_PORT ?= /dev/cu.usbmodem83201
ESP_TOOLS ?= scratch/tools
OUT ?= scratch/esp/frame.jpg
ESP_VIEW_PORT ?= 8091

.PHONY: help build lint test report esp-check esp-flash esp-frame esp-view site site-check serve agent-start agent-stop agent-status agent-logs

help: ## List targets
	@grep -E '^[a-z-]+:.*## ' $(MAKEFILE_LIST) | awk -F':.*## ' '{printf "  %-14s %s\n", $$1, $$2}'

build: ## Release build of the CLI
	cargo build --release

lint: site-check ## cargo fmt --check, clippy -D warnings, docs pages up to date
	cargo fmt --all -- --check
	cargo clippy --all-targets -- -D warnings

test: ## cargo test (runs decode over fixtures/)
	cargo test

report: build ## Hit rates and timing over fixtures/images
	./scripts/report.sh

esp-check: ## Check that squint-core builds for the ESP32-S3 (needs the esp toolchain)
	./scripts/esp-check.sh

esp-flash: ## Build and flash the XIAO ESP32-S3 capture firmware (needs ldproxy, see README)
	@PATH="$$PATH:$(abspath $(ESP_TOOLS))/bin"; command -v ldproxy >/dev/null || { echo "ldproxy missing: cargo install --locked --version 0.3.5 --root $(ESP_TOOLS) ldproxy" >&2; exit 1; }; \
	. $$HOME/export-esp.sh; cd firmware/xiao-s3 && cargo build --release && espflash flash --port $(ESP_PORT) target/xtensa-esp32s3-espidf/release/xiao-s3

esp-frame: ## Pull one JPEG from the board over USB serial into OUT (default scratch/esp/frame.jpg)
	@mkdir -p $(dir $(OUT))
	./scripts/esp-frame.py $(ESP_PORT) $(OUT)

esp-view: ## Serve the board's camera on the LAN from its USB serial frames (ESP_VIEW_PORT=8091; Ctrl-C stops)
	./scripts/esp-view.py $(ESP_PORT) $(ESP_VIEW_PORT)

site: ## Assemble docs/*.html from docs/src (the pages squint serve carries at /docs/)
	./scripts/site.sh

site-check: ## Fail if docs/*.html is out of date
	./scripts/site.sh --check

serve: build ## Web UI in the foreground (run from the Mac's own Terminal, not SSH)
	./target/release/squint serve --device $(DEVICE) --port $(PORT) --out scans/scans.jsonl

agent-start: build ## Run the web UI as a LaunchAgent in the desktop session
	./scripts/serve-agent.sh start $(DEVICE) $(PORT)

agent-stop: ## Stop and remove the LaunchAgent
	./scripts/serve-agent.sh stop

agent-status: ## Is the LaunchAgent running?
	./scripts/serve-agent.sh status

agent-logs: ## Tail the LaunchAgent's log
	./scripts/serve-agent.sh logs
