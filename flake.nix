{
  description = "sshrr: SSH client with a host vault and a full terminal";

  # `nix build` builds sshrr and sshrr-cli from this checkout with nixpkgs' Rust;
  # `nix run` starts the app, `nix run .#sshrr-cli -- --version` the command-line client;
  # `nix develop` opens a shell with cargo and the libraries the app loads at run time.
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs = { self, nixpkgs }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" ];
      forAll = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
      cargoToml = builtins.fromTOML (builtins.readFile ./Cargo.toml);
      # winit and wgpu open these with dlopen, so they are not linked; the wrapper puts them on
      # LD_LIBRARY_PATH.
      runtimeLibs = pkgs: with pkgs; [
        libxkbcommon
        wayland
        libx11
        libxcursor
        libxi
        libxrandr
        libxcb
        libGL
        vulkan-loader
      ];
    in
    {
      packages = forAll (pkgs: rec {
        sshrr = pkgs.rustPlatform.buildRustPackage {
          pname = "sshrr";
          version = cargoToml.workspace.package.version;
          src = pkgs.lib.cleanSource ./.;
          cargoLock.lockFile = ./Cargo.lock;
          cargoBuildFlags = [ "-p" "sshrr" "-p" "sshrr-cli" ];
          # The build script would ask git; a flake source has none.
          SSHRR_BUILD_SHA = self.rev or self.dirtyRev or "";
          nativeBuildInputs = [ pkgs.makeWrapper pkgs.pkg-config ];
          # The UI tests need a GPU and the server tests a test sshd; CI runs those.
          doCheck = false;
          postInstall = ''
            install -Dm644 packaging/linux/sshrr.desktop $out/share/applications/sshrr.desktop
            for size in 16 24 32 48 64 128 256 512; do
              install -Dm644 assets/app-icon/png/sshrr-$size.png $out/share/icons/hicolor/''${size}x''${size}/apps/sshrr.png
            done
            wrapProgram $out/bin/sshrr --prefix LD_LIBRARY_PATH : ${pkgs.lib.makeLibraryPath (runtimeLibs pkgs)}
          '';
          meta = {
            description = "SSH client with a host vault and a full terminal";
            homepage = "https://github.com/ZIDAN44/sshrr";
            license = with pkgs.lib.licenses; [ mit asl20 ];
            mainProgram = "sshrr";
            platforms = systems;
          };
        };
        default = sshrr;
      });

      apps = forAll (pkgs:
        let sshrr = self.packages.${pkgs.stdenv.hostPlatform.system}.sshrr; in {
          default = { type = "app"; program = "${sshrr}/bin/sshrr"; };
          sshrr-cli = { type = "app"; program = "${sshrr}/bin/sshrr-cli"; };
        });

      devShells = forAll (pkgs: {
        default = pkgs.mkShell {
          packages = with pkgs; [ cargo rustc clippy rustfmt pkg-config ];
          LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath (runtimeLibs pkgs);
        };
      });
    };
}
