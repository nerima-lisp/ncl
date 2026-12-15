{
  description = "Reproducible development environment for NCL";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    rust-overlay.url = "github:oxalica/rust-overlay";
    cl-nix-forge = {
      url = "github:nerima-lisp/cl-nix-forge/v0.8.0";
      inputs.nixpkgs.follows = "nixpkgs";
      inputs.orgsite.follows = "orgsite";
    };
    orgsite = {
      url = "github:nerima-lisp/orgsite/v0.1.0";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    {
      self,
      nixpkgs,
      rust-overlay,
      cl-nix-forge,
      orgsite,
      ...
    }:
    let
      systems = [
        "aarch64-darwin"
        "aarch64-linux"
        "x86_64-linux"
      ];
      forAllSystems =
        f:
        nixpkgs.lib.genAttrs systems (
          system:
          let
            pkgs = import nixpkgs {
              inherit system;
              overlays = [ (import rust-overlay) ];
            };
            rust = pkgs.rust-bin.stable."1.98.0".default;
          in
          f { inherit pkgs rust system; }
        );
    in
    {
      formatter = forAllSystems ({ pkgs, ... }: pkgs.nixfmt);
      packages = forAllSystems (
        { pkgs, rust, system }:
        {
          default =
            let
              rustPlatform = pkgs.makeRustPlatform {
                cargo = rust;
                rustc = rust;
              };
            in
            rustPlatform.buildRustPackage {
              pname = "ncl";
              version = "0.1.0";
              src = builtins.path {
                path = ./.;
                name = "ncl-source";
                filter = path: type: !pkgs.lib.hasInfix "/target/" (toString path);
              };
              cargoLock.lockFile = ./Cargo.lock;
              cargoBuildFlags = [ "--workspace" ];
              doCheck = false;
              meta.description = "A Rust-native Common Lisp runtime";
              meta.mainProgram = "ncl";
            };
        }
        # orgsite does not publish an aarch64-linux package.
        // pkgs.lib.optionalAttrs (builtins.hasAttr system orgsite.packages) {
          docs = cl-nix-forge.lib.${system}.mkOrgsiteDocs {
            root = ./docs;
            orgsite = orgsite.packages.${system}.default;
            pname = "ncl-docs";
            version = "0.1.0";
            meta = {
              description = "Documentation for NCL";
              homepage = "https://github.com/nerima-lisp/ncl";
              license = pkgs.lib.licenses.mit;
            };
          };
        }
      );
      apps = forAllSystems (
        { pkgs, rust, system }:
        {
          rust-coverage = {
            type = "app";
            program = "${
              pkgs.writeShellApplication {
                name = "ncl-rust-coverage";
                runtimeInputs = [
                  rust
                  pkgs.cargo-llvm-cov
                  pkgs.llvmPackages_20.llvm
                ];
                text = ''
                  export LLVM_COV="${pkgs.llvmPackages_20.llvm}/bin/llvm-cov"
                  export LLVM_PROFDATA="${pkgs.llvmPackages_20.llvm}/bin/llvm-profdata"
                  export NIX_LDFLAGS="-L${pkgs.libiconv}/lib ''${NIX_LDFLAGS:-}"
                  export RUSTFLAGS="-C link-arg=-L${pkgs.libiconv}/lib ''${RUSTFLAGS:-}"
                  exec cargo llvm-cov --locked --workspace --all-features --all-targets "$@"
                '';
              }
            }/bin/ncl-rust-coverage";
          };
        }
      );
      devShells = forAllSystems (
        { pkgs, rust, system }:
        {
          default =
            assert rust.version == "1.98.0";
            pkgs.mkShell {
              packages = with pkgs; [
                rust
                cargo
                rustfmt
                clippy
                cargo-llvm-cov
                llvmPackages_20.llvm
                libiconv
              ] ++ pkgs.lib.optional (builtins.hasAttr system orgsite.packages) orgsite.packages.${system}.default;
              shellHook = ''
                export CARGO_TERM_COLOR=always
                export RUST_BACKTRACE=1
                export LLVM_COV=${pkgs.llvmPackages_20.llvm}/bin/llvm-cov
                export LLVM_PROFDATA=${pkgs.llvmPackages_20.llvm}/bin/llvm-profdata
              ''
              + pkgs.lib.optionalString pkgs.stdenv.hostPlatform.isDarwin ''
                export NIX_LDFLAGS="-L${pkgs.libiconv}/lib $NIX_LDFLAGS"
                export RUSTFLAGS="-C link-arg=-L${pkgs.libiconv}/lib ''${RUSTFLAGS:-}"
              '';
            };
        }
      );
      checks = forAllSystems (
        { pkgs, rust, system }:
        {
          default =
            let
              ncl = self.packages.${pkgs.stdenv.hostPlatform.system}.default;
            in
            pkgs.runCommand "ncl-release-smoke" { } ''
              eval_literal="$(${ncl}/bin/ncl --eval '42')"
              test "$eval_literal" = 42
              eval_add="$(${ncl}/bin/ncl --eval '(+ 1 2)')"
              test "$eval_add" = 3
              mkdir -p "$out"
            '';
          cargo-test =
            let
              rustPlatform = pkgs.makeRustPlatform {
                cargo = rust;
                rustc = rust;
              };
            in
            rustPlatform.buildRustPackage {
              pname = "ncl-cargo-test";
              version = "0.1.0";
              src = builtins.path {
                path = ./.;
                name = "ncl-cargo-test-source";
                filter = path: type: !pkgs.lib.hasInfix "/target/" (toString path);
              };
              cargoLock.lockFile = ./Cargo.lock;
              buildType = "debug";
              cargoBuildFlags = [ "--workspace" ];
              cargoTestFlags = [
                "--workspace"
                "--locked"
              ];
              nativeCheckInputs = pkgs.lib.optionals pkgs.stdenv.hostPlatform.isDarwin [ pkgs.getconf ];
              doCheck = true;
              installPhase = ''
                mkdir -p "$out"
              '';
            };
        }
        // pkgs.lib.optionalAttrs (builtins.hasAttr system orgsite.packages) {
          docs = self.packages.${system}.docs;
        }
      );
    };
}
