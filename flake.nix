{
  description =
    "Development shell and package for football-model, a zero-dependency Rust library for modelling football tournaments: tables, rankings, qualification places and knockout brackets.";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  };

  outputs =
    { self, nixpkgs }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
        "x86_64-darwin"
        "aarch64-darwin"
      ];

      forEachSystem =
        f:
        nixpkgs.lib.genAttrs systems (
          system: f (import nixpkgs { inherit system; })
        );
    in
    {
      formatter = forEachSystem (pkgs: pkgs.alejandra);

      packages = forEachSystem (pkgs: {
        default = pkgs.rustPlatform.buildRustPackage {
          pname = "football-model";
          version = "0.1.0";
          src = self;

          cargoLock.lockFile = ./Cargo.lock;

          meta = {
            description = "Rust library for modelling football tournaments";
            homepage = "https://github.com/jjvn84/football-model";
            license = with pkgs.lib.licenses; [ mit asl20 ];
          };
        };
      });

      devShells = forEachSystem (pkgs: {
        default = pkgs.mkShell {
          name = "football-model";

          packages = with pkgs; [
            cargo
            rustc
            rustfmt
            clippy
            rust-analyzer
          ];

          # rust-analyzer uses this to find the standard library sources.
          RUST_SRC_PATH = "${pkgs.rustPlatform.rustLibSrc}";
        };
      });
    };
}
