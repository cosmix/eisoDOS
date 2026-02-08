#!/bin/sh
set -eu

REPO="https://github.com/cosmix/eisodos.git"
INSTALL_DIR="${EISODOS_INSTALL_DIR:-$HOME/.local/bin}"

main() {
    info "Installing eisodos..."
    info ""

    check_prerequisites

    TMPDIR=$(mktemp -d)
    trap 'rm -rf "$TMPDIR"' EXIT

    info "Cloning eisodos..."
    git clone --depth 1 "$REPO" "$TMPDIR/eisodos"

    info "Building eisodos (release mode)..."
    cd "$TMPDIR/eisodos"
    cargo build --release

    info "Installing to $INSTALL_DIR..."
    mkdir -p "$INSTALL_DIR"
    cp target/release/eisodos "$INSTALL_DIR/eisodos"
    chmod 755 "$INSTALL_DIR/eisodos"

    check_path

    info ""
    info "eisodos installed successfully!"
    info ""
    info "Quick start:"
    info "  1. Set source_path in ~/.config/eisodos/config.toml to your eXoDOS directory"
    info "  2. Run: eisodos"
    info ""
}

check_prerequisites() {
    if ! command -v cargo >/dev/null 2>&1; then
        err "Rust toolchain (cargo) is required but not found."
        err "Install Rust: curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh"
        exit 1
    fi

    if ! command -v git >/dev/null 2>&1; then
        err "git is required but not found."
        err "Please install git using your package manager."
        exit 1
    fi
}

check_path() {
    case ":$PATH:" in
        *":$INSTALL_DIR:"*) ;;
        *)
            warn "$INSTALL_DIR is not in your PATH."
            warn "Add it to your shell profile:"
            warn "  echo 'export PATH=\"\$HOME/.local/bin:\$PATH\"' >> ~/.bashrc"
            warn ""
            ;;
    esac
}

info()  { printf '  %s\n' "$@"; }
warn()  { printf '  [warn] %s\n' "$@" >&2; }
err()   { printf '  [error] %s\n' "$@" >&2; }

main "$@"
