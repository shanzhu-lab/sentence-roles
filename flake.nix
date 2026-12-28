{
  description = "Marks the part each word plays in a Chinese sentence, and its measure words, by rules";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    crane.url = "github:ipetkov/crane";
    treefmt-nix = {
      url = "github:numtide/treefmt-nix";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    {
      self,
      nixpkgs,
      rust-overlay,
      crane,
      treefmt-nix,
    }:
    let
      inherit (nixpkgs) lib;
      forAllSystems =
        f:
        lib.genAttrs [ "x86_64-linux" "aarch64-linux" "aarch64-darwin" ] (
          system:
          f (
            import nixpkgs {
              inherit system;
              overlays = [ (import rust-overlay) ];
            }
          )
        );
      project =
        pkgs:
        let
          toolchain = pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml;
          craneLib = (crane.mkLib pkgs).overrideToolchain (_: toolchain);
          cargo = {
            pname = "sentence-roles";
            version = "1.0.0";
            src = lib.fileset.toSource {
              root = ./.;
              fileset = lib.fileset.unions [
                ./Cargo.toml
                ./Cargo.lock
                ./src
                ./web
              ];
            };
            strictDeps = true;
            cargoExtraArgs = "--locked --workspace";
          };
          cargoArtifacts = craneLib.buildDepsOnly cargo;
          web =
            let
              target = "wasm32-unknown-unknown";
              webCraneLib = (crane.mkLib pkgs).overrideToolchain (
                _: toolchain.override { targets = [ target ]; }
              );
              clang = pkgs.llvmPackages.clang-unwrapped;
            in
            webCraneLib.buildPackage (
              cargo
              // {
                pname = "sentence-roles-web";
                cargoExtraArgs = "--locked --package sentence-roles-web";
                doCheck = false;
                env = {
                  CARGO_BUILD_TARGET = target;
                  CC_wasm32_unknown_unknown = lib.getExe' clang "clang";
                  AR_wasm32_unknown_unknown = lib.getExe' pkgs.llvmPackages.bintools-unwrapped "llvm-ar";
                  CFLAGS_wasm32_unknown_unknown = "-isystem ${lib.getLib clang}/lib/clang/${lib.versions.major clang.version}/include";
                };
                installPhaseCommand = ''
                  install -Dm644 target/${target}/release/sentence_roles_web.wasm $out/sentence-roles.wasm
                  install -Dm644 -t $out/LICENSES ${./LICENSES}/*
                  sh ${./web/notice.sh} "$cargoVendorDir" ${./web/notices} > $out/NOTICE.md
                '';
                meta.license = with lib.licenses; [
                  mit
                  asl20
                  bsd3
                  zlib
                ];
              }
            );
          treefmt = treefmt-nix.lib.evalModule pkgs {
            projectRootFile = "flake.nix";
            programs = {
              nixfmt.enable = true;
              taplo.enable = true;
              shfmt.enable = true;
              rustfmt = {
                enable = true;
                package = toolchain;
                edition = "2024";
              };
              dprint = {
                enable = true;
                includes = [
                  "*.md"
                  "*.json"
                  "*.yaml"
                  "*.yml"
                ];
                settings = {
                  markdown.textWrap = "maintain";
                  plugins = pkgs.dprint-plugins.getPluginList (
                    plugins: with plugins; [
                      dprint-plugin-markdown
                      dprint-plugin-json
                      g-plane-pretty_yaml
                    ]
                  );
                };
              };
            };
            settings.formatter.dprint.options = [ "--no-gitignore" ];
            settings.global.excludes = [
              "LICENSES/*"
              "LICENSE-*"
              "web/notices/*"
            ];
          };
        in
        {
          inherit
            toolchain
            craneLib
            cargo
            cargoArtifacts
            web
            treefmt
            ;
        };
    in
    {
      packages = forAllSystems (pkgs: {
        inherit (project pkgs) web;
      });

      checks = forAllSystems (
        pkgs:
        let
          p = project pkgs;
        in
        {
          inherit (p) web;
          tests = p.craneLib.cargoNextest (p.cargo // { inherit (p) cargoArtifacts; });
          doctests = p.craneLib.cargoDocTest (p.cargo // { inherit (p) cargoArtifacts; });
          docs = p.craneLib.cargoDoc (
            p.cargo
            // {
              inherit (p) cargoArtifacts;
              env.RUSTDOCFLAGS = "-D warnings";
            }
          );
          formatting = p.treefmt.config.build.check self;
        }
      );

      devShells = forAllSystems (
        pkgs:
        let
          p = project pkgs;
        in
        {
          default = pkgs.mkShell {
            packages = with pkgs; [
              p.toolchain
              p.treefmt.config.build.wrapper
              prek
              typos
              reuse
              statix
              deadnix
              actionlint
              zizmor
              cargo-deny
              cargo-nextest
              cargo-shear
              shellcheck
            ];
          };
        }
      );

      formatter = forAllSystems (pkgs: (project pkgs).treefmt.config.build.wrapper);
    };
}
