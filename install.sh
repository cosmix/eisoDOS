#!/bin/sh
set -eu

# eisodos installer
# Usage: curl -fsSL https://raw.githubusercontent.com/cosmix/eisodos/main/install.sh | sh
#
# Environment variables:
#   EISODOS_INSTALL_DIR  — where to put the binary (default: ~/.local/bin)
#   EISODOS_VERSION      — version tag to install (default: latest)
#   EISODOS_NO_MODIFY_PATH — set to 1 to skip shell profile modification

REPO_OWNER="cosmix"
REPO_NAME="eisodos"
REPO_URL="https://github.com/${REPO_OWNER}/${REPO_NAME}"
INSTALL_DIR="${EISODOS_INSTALL_DIR:-$HOME/.local/bin}"
VERSION="${EISODOS_VERSION:-latest}"

main() {
    detect_platform
    print_banner

    TMPDIR=$(mktemp -d)
    trap 'rm -rf "$TMPDIR"' EXIT

    if try_prebuilt_binary; then
        : # installed from release binary
    else
        build_from_source
    fi

    check_path

    info ""
    ok "eisodos installed successfully! ($(${INSTALL_DIR}/eisodos --version 2>/dev/null || echo "v?"))"
    info ""
    info "Quick start:"
    info "  1. Point eisodos to your eXoDOS collection:"
    info "     eisodos config set source_path /path/to/eXoDOS"
    info "  2. Launch:"
    info "     eisodos"
    info ""
}

# --- Platform detection ---

detect_platform() {
    OS=$(uname -s)
    ARCH=$(uname -m)

    case "$OS" in
        Linux)  OS="linux" ;;
        Darwin) OS="darwin" ;;
        *)
            err "Unsupported operating system: $OS"
            err "eisodos supports Linux and macOS only."
            exit 1
            ;;
    esac

    case "$ARCH" in
        x86_64|amd64)   ARCH="x86_64" ;;
        aarch64|arm64)   ARCH="aarch64" ;;
        *)
            err "Unsupported architecture: $ARCH"
            exit 1
            ;;
    esac

    TARGET="${ARCH}-${OS}"
}

# --- Pre-built binary (GitHub releases) ---

try_prebuilt_binary() {
    if ! command -v curl >/dev/null 2>&1 && ! command -v wget >/dev/null 2>&1; then
        return 1
    fi

    if [ "$VERSION" = "latest" ]; then
        RELEASE_URL="${REPO_URL}/releases/latest/download/eisodos-${TARGET}.tar.gz"
    else
        RELEASE_URL="${REPO_URL}/releases/download/${VERSION}/eisodos-${TARGET}.tar.gz"
    fi

    info "Checking for pre-built binary (${TARGET})..."
    if download "$RELEASE_URL" "$TMPDIR/eisodos.tar.gz" 2>/dev/null; then
        info "Extracting..."
        tar xzf "$TMPDIR/eisodos.tar.gz" -C "$TMPDIR"

        install_binary "$TMPDIR/eisodos"
        return 0
    else
        info "No pre-built binary found — building from source."
        return 1
    fi
}

# --- Build from source ---

build_from_source() {
    check_build_prerequisites

    info "Cloning repository..."
    git clone --depth 1 "${REPO_URL}.git" "$TMPDIR/eisodos" 2>&1 | tail -1 || true

    info "Building eisodos (release mode)... this may take a few minutes."
    (cd "$TMPDIR/eisodos" && cargo build --release 2>&1)

    install_binary "$TMPDIR/eisodos/target/release/eisodos"
}

check_build_prerequisites() {
    if ! command -v cargo >/dev/null 2>&1; then
        err "Rust toolchain not found and no pre-built binary available."
        err ""
        err "Option 1 — Install Rust first, then re-run this installer:"
        err "  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh"
        err ""
        err "Option 2 — Download a release binary manually from:"
        err "  ${REPO_URL}/releases"
        exit 1
    fi

    if ! command -v git >/dev/null 2>&1; then
        err "git is required to build from source."
        err "Install it with your package manager, then re-run this installer."
        exit 1
    fi
}

# --- Installation ---

install_binary() {
    src="$1"

    if [ ! -f "$src" ]; then
        err "Binary not found at $src"
        exit 1
    fi

    info "Installing to ${INSTALL_DIR}/eisodos..."
    mkdir -p "$INSTALL_DIR"
    cp "$src" "$INSTALL_DIR/eisodos"
    chmod 755 "$INSTALL_DIR/eisodos"
}

# --- PATH check ---

check_path() {
    case ":$PATH:" in
        *":$INSTALL_DIR:"*) return ;;
    esac

    if [ "${EISODOS_NO_MODIFY_PATH:-0}" = "1" ]; then
        warn "$INSTALL_DIR is not in your PATH."
        warn "Add it manually to your shell profile."
        return
    fi

    SHELL_NAME=$(basename "${SHELL:-/bin/sh}")
    case "$SHELL_NAME" in
        zsh)  PROFILE="$HOME/.zshrc" ;;
        bash) PROFILE="$HOME/.bashrc" ;;
        fish) PROFILE="$HOME/.config/fish/config.fish" ;;
        *)    PROFILE="" ;;
    esac

    if [ -n "$PROFILE" ] && [ -f "$PROFILE" ]; then
        info ""
        if [ "$SHELL_NAME" = "fish" ]; then
            PATH_LINE="fish_add_path $INSTALL_DIR"
        else
            PATH_LINE="export PATH=\"$INSTALL_DIR:\$PATH\""
        fi

        printf '  %s\n' "$INSTALL_DIR is not in your PATH."
        printf '  Add it? [Y/n] '
        if [ -t 0 ]; then
            read -r answer </dev/tty || answer="y"
        else
            answer="y"
            printf 'y (non-interactive)\n'
        fi
        case "$answer" in
            [Nn]*) warn "Skipped. Add manually: $PATH_LINE" ;;
            *)
                printf '%s\n' "$PATH_LINE" >> "$PROFILE"
                ok "Added to $PROFILE — restart your shell or run: source $PROFILE"
                ;;
        esac
    else
        warn "$INSTALL_DIR is not in your PATH."
        warn "Add it to your shell profile:"
        warn "  export PATH=\"$INSTALL_DIR:\$PATH\""
    fi
}

# --- Utilities ---

download() {
    url="$1"
    dest="$2"

    if command -v curl >/dev/null 2>&1; then
        curl -fsSL "$url" -o "$dest"
    elif command -v wget >/dev/null 2>&1; then
        wget -qO "$dest" "$url"
    else
        return 1
    fi
}

print_banner() {
    if [ -t 1 ]; then
        BOLD='\033[1m'
        RESET='\033[0m'
    else
        BOLD=''
        RESET=''
    fi

    printf '%b\n' ""
    printf '%b\n' "  ${BOLD}eisodos installer${RESET}"
    printf '%b\n' "  Linux-native DOS game launcher"
    printf '%b\n' "  Platform: ${OS}/${ARCH}"
    printf '%b\n' ""
}

info() { printf '  %s\n' "$@"; }
ok()   { printf '  \033[32m%s\033[0m\n' "$@"; }
warn() { printf '  \033[33m[warn]\033[0m %s\n' "$@" >&2; }
err()  { printf '  \033[31m[error]\033[0m %s\n' "$@" >&2; }

main "$@"
