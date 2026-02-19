# eisodos Makefile
# Portable build and installation for Linux and macOS

# Installation paths
PREFIX ?= $(HOME)/.local
BINDIR ?= $(PREFIX)/bin
DESTDIR ?=

# Build configuration
CARGO ?= cargo
CARGO_FLAGS ?= --release
BINARY_NAME = eisodos
BINARY_PATH = target/release/$(BINARY_NAME)

# ANSI color codes (use printf for portability)
COLOR_RESET = \033[0m
COLOR_BLUE = \033[34m
COLOR_GREEN = \033[32m
COLOR_YELLOW = \033[33m

# Phony targets
.PHONY: all build install uninstall clean test lint check setup-hooks help

# Default target
all: build

# Build release binary
build:
	@printf "$(COLOR_BLUE)Building release binary...$(COLOR_RESET)\n"
	$(CARGO) build $(CARGO_FLAGS)
	@printf "$(COLOR_GREEN)✓ Build complete: $(BINARY_PATH)$(COLOR_RESET)\n"

# Install binary to PREFIX/bin
install: build
	@printf "$(COLOR_BLUE)Installing $(BINARY_NAME) to $(DESTDIR)$(BINDIR)...$(COLOR_RESET)\n"
	@mkdir -p "$(DESTDIR)$(BINDIR)"
	@install -m 755 "$(BINARY_PATH)" "$(DESTDIR)$(BINDIR)/$(BINARY_NAME)"
	@printf "$(COLOR_GREEN)✓ Installed to $(DESTDIR)$(BINDIR)/$(BINARY_NAME)$(COLOR_RESET)\n"

# Uninstall binary
uninstall:
	@printf "$(COLOR_YELLOW)Removing $(DESTDIR)$(BINDIR)/$(BINARY_NAME)...$(COLOR_RESET)\n"
	@rm -f "$(DESTDIR)$(BINDIR)/$(BINARY_NAME)"
	@printf "$(COLOR_GREEN)✓ Uninstalled$(COLOR_RESET)\n"

# Clean build artifacts
clean:
	@printf "$(COLOR_YELLOW)Cleaning build artifacts...$(COLOR_RESET)\n"
	$(CARGO) clean
	@printf "$(COLOR_GREEN)✓ Clean complete$(COLOR_RESET)\n"

# Run tests
test:
	@printf "$(COLOR_BLUE)Running tests...$(COLOR_RESET)\n"
	$(CARGO) test
	@printf "$(COLOR_GREEN)✓ Tests passed$(COLOR_RESET)\n"

# Run linters
lint:
	@printf "$(COLOR_BLUE)Running clippy...$(COLOR_RESET)\n"
	$(CARGO) clippy -- -D warnings
	@printf "$(COLOR_BLUE)Checking formatting...$(COLOR_RESET)\n"
	$(CARGO) fmt --check
	@printf "$(COLOR_GREEN)✓ Lint checks passed$(COLOR_RESET)\n"

# Run all checks (test + lint)
check: test lint
	@printf "$(COLOR_GREEN)✓ All checks passed$(COLOR_RESET)\n"

# Install git hooks
setup-hooks:
	@cp hooks/* .git/hooks/
	@chmod +x .git/hooks/pre-commit
	@printf "$(COLOR_GREEN)✓ Git hooks installed$(COLOR_RESET)\n"

# Show help
help:
	@printf "eisodos Makefile targets:\n"
	@printf "  make, make build  Build release binary\n"
	@printf "  make install      Install to PREFIX/bin (default: ~/.local/bin)\n"
	@printf "  make uninstall    Remove installed binary\n"
	@printf "  make clean        Clean build artifacts\n"
	@printf "  make test         Run cargo test\n"
	@printf "  make lint         Run clippy and fmt check\n"
	@printf "  make check        Run test + lint\n"
	@printf "  make setup-hooks  Install git pre-commit hooks\n"
	@printf "  make help         Show this help\n"
	@printf "\n"
	@printf "Variables:\n"
	@printf "  PREFIX            Installation prefix (default: $(HOME)/.local)\n"
	@printf "  BINDIR            Binary directory (default: PREFIX/bin)\n"
	@printf "  DESTDIR           Staging directory for package builds\n"
	@printf "  CARGO             Cargo command (default: cargo)\n"
	@printf "  CARGO_FLAGS       Extra cargo flags (default: --release)\n"
	@printf "\n"
	@printf "Examples:\n"
	@printf "  make install PREFIX=/usr/local\n"
	@printf "  make install DESTDIR=/tmp/staging PREFIX=/usr\n"
