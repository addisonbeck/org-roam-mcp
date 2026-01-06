{
  description = "org-roam-mcp - MCP server for org-roam memory operations";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs = { self, nixpkgs, rust-overlay }:
    let
      supportedSystems = [ "x86_64-linux" "aarch64-linux" "x86_64-darwin" "aarch64-darwin" ];
      forAllSystems = nixpkgs.lib.genAttrs supportedSystems;
      nixpkgsFor = forAllSystems (system: import nixpkgs {
        inherit system;
        overlays = [ (import rust-overlay) ];
      });
    in
    {
      devShells = forAllSystems (system:
        let
          pkgs = nixpkgsFor.${system};
          rustToolchain = pkgs.rust-bin.stable.latest.default.override {
            extensions = [ "rust-src" "rust-analyzer" ];
          };
        in
        {
          default = pkgs.mkShell {
            buildInputs = with pkgs; [
              rustToolchain
              cargo-watch
              cargo-edit
            ];

            # Environment configuration
            ORG_ROAM_DIR = "/Users/me/Library/Mobile Documents/com~apple~CloudDocs/notes/roam";
            RUST_BACKTRACE = "1";
            RUST_LOG = "debug";

            shellHook = ''
              echo "=== Org-Roam MCP Server Development Environment ==="
              echo "Rust version: $(rustc --version)"
              echo "Cargo version: $(cargo --version)"
              echo ""
              echo "ORG_ROAM_DIR: $ORG_ROAM_DIR"
              echo ""
              echo "Available tools:"
              echo "  cargo-watch - Automatic rebuilds on file changes"
              echo "  cargo-edit - Add/remove dependencies via CLI"
              echo "  rustfmt - Code formatting"
              echo "  clippy - Linting"
              echo ""
              echo "Quick commands:"
              echo "  cargo build - Build project"
              echo "  cargo run - Run MCP server"
              echo "  cargo test - Run tests"
              echo "  cargo clippy -- -D warnings - Lint with warnings as errors"
              echo ""
            '';
          };
        });

      packages = forAllSystems (system:
        let
          pkgs = nixpkgsFor.${system};
          rustToolchain = pkgs.rust-bin.stable.latest.default.override {
            extensions = [ "rust-src" "rust-analyzer" ];
          };
        in
        {
          default = pkgs.rustPlatform.buildRustPackage {
            pname = "org-roam-mcp";
            version = "0.1.0";
            src = pkgs.lib.cleanSource ./.;
            cargoLock = {
              lockFile = ./Cargo.lock;
            };
            nativeBuildInputs = with pkgs; [
              rustToolchain
            ];
            meta = with pkgs.lib; {
              description = "MCP server for org-roam memory operations";
              license = licenses.mit;
              platforms = platforms.unix;
              mainProgram = "org-roam-mcp";
            };
          };
        });
    };
}
