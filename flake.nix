{
  description = "Car Sim: a multiplayer car simulation on a real-world map (Bevy)";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    crane.url = "github:ipetkov/crane";
  };

  outputs =
    {
      self,
      nixpkgs,
      rust-overlay,
      crane,
      ...
    }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
        "x86_64-darwin"
        "aarch64-darwin"
      ];
      forAllSystems = nixpkgs.lib.genAttrs systems;

      # Everything this flake provides, as { <system> = { packages, apps, checks, devShells }; }.
      # Evaluated once per system and shared by all outputs, so nixpkgs is imported only once.
      bySystem = forAllSystems (
        system:
        let
          pkgs = import nixpkgs {
            inherit system;
            overlays = [ (import rust-overlay) ];
          };
          lib = pkgs.lib;

          toolchain = pkgs.rust-bin.stable.latest.default.override {
            extensions = [
              "rust-src"
              "rust-analyzer"
            ];
            targets = [ "wasm32-unknown-unknown" ];
          };
          craneLib = (crane.mkLib pkgs).overrideToolchain (_: toolchain);

          cargoToml = lib.importTOML ./Cargo.toml;
          pname = cargoToml.package.name;
          version = cargoToml.package.version;

          # Must match the `wasm-bindgen` version pinned in Cargo.lock.
          wasm-bindgen-cli = pkgs.wasm-bindgen-cli_0_2_130;

          src = lib.fileset.toSource {
            root = ./.;
            fileset = lib.fileset.unions [
              ./Cargo.toml
              ./Cargo.lock
              ./assets
              ./src
              ./vendor
              ./web
              ./build.rs
            ];
          };
          # What the tests need beyond it (all targets' lints too).
          checkSrc = lib.fileset.toSource {
            root = ./.;
            fileset = lib.fileset.unions [
              (lib.fileset.fromSource src)
              ./catalogue
              ./map/gerach.chunks
              ./tools/dev/wheel-config
            ];
          };
          # The dependencies' builds (`buildDepsOnly`) get crane's dummy sources, but the
          # vendored crates (`vendor/`, a `[patch]` in `Cargo.toml`) are dependencies:
          # their real sources. Copied from a source of `vendor/` alone: from `src` the
          # dependencies would be built again for any change to the game's code or assets.
          vendorSrc = lib.fileset.toSource {
            root = ./.;
            fileset = ./vendor;
          };
          dummySrc = craneLib.mkDummySrc {
            inherit src;
            extraDummyScript = ''
              rm -rf $out/vendor
              cp -r --no-preserve=mode ${vendorSrc}/vendor $out/vendor
            '';
          };

          # Libraries Bevy loads at runtime on Linux (windowing + GPU).
          runtimeLibs = lib.optionals pkgs.stdenv.hostPlatform.isLinux (
            with pkgs;
            [
              vulkan-loader
              libGL
              libxkbcommon
              wayland
              libx11
              libxcursor
              libxi
              libxrandr
            ]
          );
          buildLibs = lib.optionals pkgs.stdenv.hostPlatform.isLinux (
            with pkgs;
            [
              udev
              alsa-lib
            ]
          );

          # Dependencies are built once per profile and features (`*Deps`) and reused by
          # what builds with the same (`nativeDeps`, the dev shell's: the clippy checks),
          # so Bevy isn't compiled again for every derivation.
          nativeArgs = {
            inherit
              pname
              version
              src
              dummySrc
              ;
            strictDeps = true;
            doCheck = false;
            nativeBuildInputs = [ pkgs.pkg-config ];
            buildInputs = buildLibs ++ runtimeLibs;
          };
          nativeDeps = craneLib.buildDepsOnly nativeArgs;

          # The tests as `check.sh` runs them, in the Nix build (on the host, for a sandbox
          # short of memory): the dev shell's profile, our crate whole each time.
          testArgs = nativeArgs // {
            src = checkSrc;
            CARGO_PROFILE = "release-dev";
            CARGO_INCREMENTAL = "0";
          };
          webTestArgs = wasmArgs // {
            src = checkSrc;
            CARGO_PROFILE = "release-dev";
            CARGO_INCREMENTAL = "0";
          };
          testDeps = craneLib.buildDepsOnly (testArgs // { cargoExtraArgs = "--locked"; });

          # The packages' profile (`Cargo.toml`): our crate in 16 codegen units, quick to
          # rebuild on deploys. "release" (one unit) runs a few percent faster but builds
          # much slower: switch back to it once deploys are rare (user's decision).
          packageProfile = "deploy";
          # The packages' features: the game without the server's side (it only joins
          # servers), the server with its side only.
          gameFeatures = "--locked --no-default-features";
          serverFeatures = "--locked --no-default-features --features server";
          # Their dependencies, built with the same profile and features as each package,
          # so the package doesn't build any of them again.
          gameArgs = nativeArgs // {
            CARGO_PROFILE = packageProfile;
            cargoExtraArgs = gameFeatures;
          };
          gameDeps = craneLib.buildDepsOnly gameArgs;
          # The server's sources: the catalogue's files besides, which it's packaged with.
          serverSrc = lib.fileset.toSource {
            root = ./.;
            fileset = lib.fileset.unions [
              (lib.fileset.fromSource src)
              ./catalogue
            ];
          };
          serverArgs = nativeArgs // {
            CARGO_PROFILE = packageProfile;
            cargoExtraArgs = serverFeatures;
          };
          serverDeps = craneLib.buildDepsOnly serverArgs;

          wasmArgs = {
            pname = "${pname}-wasm";
            inherit version src dummySrc;
            strictDeps = true;
            doCheck = false;
            CARGO_BUILD_TARGET = "wasm32-unknown-unknown";
            CARGO_PROFILE = "wasm-release";
          };
          wasmDeps = craneLib.buildDepsOnly wasmArgs;

          # The game alone (`nix run`): the editors are for the dev shell, the server is a
          # package of its own. Each binary is a full LTO link of Bevy, so building them all
          # took about four times as long.
          native = craneLib.buildPackage (
            gameArgs
            // {
              cargoArtifacts = gameDeps;
              cargoExtraArgs = "${gameFeatures} --bin ${pname}";
              nativeBuildInputs =
                nativeArgs.nativeBuildInputs ++ lib.optionals pkgs.stdenv.hostPlatform.isLinux [ pkgs.makeWrapper ];
              postFixup = lib.optionalString pkgs.stdenv.hostPlatform.isLinux ''
                wrapProgram $out/bin/${pname} \
                  --prefix LD_LIBRARY_PATH : ${lib.makeLibraryPath runtimeLibs}
              '';
              meta.mainProgram = pname;
            }
          );

          # The dedicated multiplayer server, headless.
          server = craneLib.buildPackage (
            serverArgs
            // {
              pname = "${pname}-server";
              src = serverSrc;
              cargoArtifacts = serverDeps;
              cargoExtraArgs = "${serverFeatures} --bin server";
              # Where the server looks for it first (`catalogue::load`).
              postInstall = ''
                mkdir -p $out/share/car-sim
                cp -r catalogue $out/share/car-sim/
              '';
              meta = {
                description = "Car Sim multiplayer server";
                mainProgram = "server";
              };
            }
          );

          # The web package; `named` keeps the functions' names (`web-named`: the same
          # functions in the same order, so a profile of the deployed build reads with it).
          wasmBuild =
            named:
            let
              keep = if named then " --keep-debug" else "";
              g = if named then " -g" else "";
            in
            craneLib.mkCargoDerivation (
              wasmArgs
              // lib.optionalAttrs named { pname = "${pname}-wasm-named"; }
              // {
                cargoArtifacts = wasmDeps;
                doInstallCargoArtifacts = false;
                nativeBuildInputs = [
                  wasm-bindgen-cli
                  pkgs.binaryen
                  pkgs.removeReferencesTo
                ];
                buildPhaseCargoCommand = "cargoWithProfile build --locked";
                installPhaseCommand = ''
                  mkdir -p $out
                  wasm-bindgen --target web --no-typescript${keep} \
                    --out-dir $out --out-name ${pname} \
                    target/wasm32-unknown-unknown/wasm-release/${pname}.wasm
                  wasm-opt -O3${g} --enable-bulk-memory --enable-nontrapping-float-to-int \
                    -o $out/${pname}_bg.wasm $out/${pname}_bg.wasm
                  cp web/index.html web/worker.js web/audio.js web/audio-text.js $out/
                  # Panic messages name source files of the toolchain and the crates: as
                  # store paths they'd make all of those part of the web build's closure
                  # (and of a server serving it).
                  remove-references-to -t ${toolchain} -t "$cargoVendorDir" $out/*
                  # The wasm gzipped beside it: the page fetches that and unpacks it itself
                  # (`DecompressionStream`), so any static server will do (user's decision:
                  # gzip only, no brotli for now).
                  gzip -9 -k $out/${pname}_bg.wasm
                '';
                dontFixup = true;
              }
            );
          wasm = wasmBuild false;

          # The game for Windows (x86_64), cross-compiled with mingw: `car-sim.exe` stands
          # alone (the fonts and the stock engine maps are compiled in; no DLLs), and
          # `car-sim-windows.zip` holds it with a README and the font's licence. A toolchain
          # of its own, so the other packages' dependencies aren't built again for it.
          mingw = pkgs.pkgsCross.mingwW64;
          mingwBin = "${mingw.stdenv.cc}/bin/${mingw.stdenv.cc.targetPrefix}";
          windowsCraneLib = (crane.mkLib pkgs).overrideToolchain (
            p: p.rust-bin.stable.latest.minimal.override { targets = [ "x86_64-pc-windows-gnu" ]; }
          );
          windowsArgs = {
            pname = "${pname}-windows";
            inherit version src dummySrc;
            strictDeps = true;
            doCheck = false;
            depsBuildBuild = [ mingw.stdenv.cc ];
            CARGO_BUILD_TARGET = "x86_64-pc-windows-gnu";
            CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = "${mingwBin}cc";
            # Rust links `libpthread.a` statically (no libwinpthread DLL to ship).
            CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS = "-L native=${mingw.windows.pthreads}/lib";
            # For the C in ring, and the icon (`build.rs`).
            CC_x86_64_pc_windows_gnu = "${mingwBin}cc";
            AR_x86_64_pc_windows_gnu = "${mingwBin}ar";
            WINDRES = "${mingwBin}windres";
            # As the native game's (see `packageProfile`).
            CARGO_PROFILE = packageProfile;
            cargoExtraArgs = gameFeatures;
          };
          windowsDeps = windowsCraneLib.buildDepsOnly windowsArgs;
          windowsReadme = pkgs.writeText "README.txt" ''
            Car Sim for Windows (64-bit)

            Start car-sim.exe. It isn't signed, so Windows may warn the first time: "More
            info", then "Run anyway".

            It needs a graphics card with DirectX 12 or Vulkan. Steering wheels, pedals and
            gamepads work as controls (Esc, Settings, Controls); force feedback is only on
            Linux for now.

            It plays on a server: give your name and the server's address.

            Settings are kept in %APPDATA%\car-sim, what servers sent (car models, engine
            maps) in %LOCALAPPDATA%\car-sim (can be deleted).

            The menus' font is Ubuntu, under the Ubuntu Font Licence
            (UBUNTU-FONT-LICENCE.txt).
          '';
          windows = windowsCraneLib.buildPackage (
            windowsArgs
            // {
              cargoArtifacts = windowsDeps;
              cargoExtraArgs = "${gameFeatures} --bin ${pname}";
              nativeBuildInputs = [ pkgs.zip ];
              # The host's strip doesn't know Windows executables.
              dontStrip = true;
              postInstall = ''
                ${mingwBin}strip $out/bin/${pname}.exe
                mkdir -p zip/${pname}
                cp $out/bin/${pname}.exe zip/${pname}/
                cp ${windowsReadme} zip/${pname}/README.txt
                cp ${./assets/fonts/LICENCE.txt} zip/${pname}/UBUNTU-FONT-LICENCE.txt
                find zip -exec touch -h -d "@$SOURCE_DATE_EPOCH" {} +
                (cd zip && zip -9 -X -r $out/${pname}-windows.zip ${pname})
              '';
              meta.description = "Car Sim for Windows (x86_64), cross-compiled";
            }
          );

          # Dev shell only: `cargo run` becomes an optimized build with quick incremental
          # rebuilds (the `release-dev` profile). Other cargo commands pass through.
          cargo-dev = pkgs.writeShellScriptBin "cargo" ''
            if [ "''${1:-}" = "run" ]; then
              shift
              exec ${toolchain}/bin/cargo run --profile release-dev "$@"
            fi
            exec ${toolchain}/bin/cargo "$@"
          '';

          # `cargo clippy` for one target and extra flags (targets, features), failing on any
          # warning. Keeps no build results: every change to the code would leave some in the store.
          clippy =
            args: deps: flags:
            craneLib.cargoClippy (
              args
              // {
                src = checkSrc;
                cargoArtifacts = deps;
                doInstallCargoArtifacts = false;
                cargoClippyExtraArgs = "${flags} -- --deny warnings";
              }
            );

          # Clippy with features `nativeDeps` isn't built with, on dependencies of its own:
          # bevy and what stands on it would be checked again each time otherwise. Checked
          # only, not built: clippy needs no more.
          clippyApart =
            flags:
            clippy nativeArgs (craneLib.buildDepsOnly (
              nativeArgs // { buildPhaseCargoCommand = "cargoWithProfile check --locked ${flags}"; }
            )) flags;

          # Lint the Nix files with a tool that exits non-zero on problems.
          nixLint =
            name: tool: command:
            pkgs.runCommand name { nativeBuildInputs = [ tool ]; } ''
              ${command} ${./flake.nix} ${./nix/module.nix} ${./nix/tracy.nix}
              touch $out
            '';

          # The server's NixOS module evaluated with and without the web version: what the
          # service runs and how the certificate is got.
          moduleCheck =
            let
              evaluate =
                web:
                (nixpkgs.lib.nixosSystem {
                  inherit system;
                  modules = [
                    self.nixosModules.server
                    {
                      boot.isContainer = true;
                      system.stateVersion = "25.11";
                      security.acme = {
                        acceptTerms = true;
                        defaults.email = "admin@example.org";
                      };
                      services.car-sim = {
                        enable = true;
                        domain = "cars.example.org";
                        openFirewall = true;
                        web.enable = web;
                        # Tried along with the web version.
                        shops = lib.mkIf web ./assets/shops.cfg;
                        # Tried along with the web version.
                        map = lib.mkIf web ./assets/gerach.terrain;
                        # Tried along with the web version.
                        catalogue = lib.mkIf web ./catalogue;
                        # Tried along with the web version.
                        spawn = lib.mkIf web {
                          x = -1476;
                          z = -1213.5;
                          heading = 90;
                        };
                        # Tried along with the web version.
                        guests = web;
                        # Tried along with the web version.
                        telegram = lib.mkIf web {
                          tokenFile = "/run/secrets/car-sim-telegram";
                          chatIdFile = "/run/secrets/car-sim-telegram-chat";
                        };
                      };
                    }
                  ];
                }).config;
              summary = config: {
                user = config.systemd.services.car-sim.serviceConfig.User;
                dynamicUser = config.systemd.services.car-sim.serviceConfig.DynamicUser or false;
                exec = config.systemd.services.car-sim.serviceConfig.ExecStart;
                credentials = config.systemd.services.car-sim.serviceConfig.LoadCredential;
                state = config.systemd.services.car-sim.serviceConfig.StateDirectory;
                packages = map (p: p.name) (
                  builtins.filter (p: lib.hasPrefix "car-sim-user" p.name) config.environment.systemPackages
                );
                groups = config.systemd.services.car-sim.serviceConfig.SupplementaryGroups;
                certGroup = config.security.acme.certs."cars.example.org".group;
                tcp = config.networking.firewall.allowedTCPPorts;
                udp = config.networking.firewall.allowedUDPPorts;
                # Whether the Windows zip is offered (its path would build it).
                windowsZip =
                  (config.services.nginx.virtualHosts."cars.example.org".locations or { }) ? "= /car-sim-windows.zip";
                # Whether the map's split files are served (their path would build them).
                mapFiles = (config.services.nginx.virtualHosts."cars.example.org".locations or { }) ? "/map/";
              };
            in
            pkgs.writeText "nixos-module.json" (
              builtins.toJSON {
                alone = summary (evaluate false);
                web = summary (evaluate true);
              }
            );

          # The Tracy profiler matching the `profile` feature's client (see "Profiling" in
          # CLAUDE.md).
          tracy = import ./nix/tracy.nix { inherit pkgs; };

          # `nix run .#serve-wasm` serves the wasm build on http://localhost:8080
          serve-wasm = pkgs.writeShellApplication {
            name = "serve-wasm";
            runtimeInputs = [ pkgs.python3 ];
            text = ''
              echo "Serving on http://localhost:8080"
              python3 -m http.server 8080 --directory ${wasm}
            '';
          };
        in
        {
          packages = {
            default = native;
            web = wasm;
            web-named = wasmBuild true;
            inherit
              native
              wasm
              server
              serve-wasm
              ;
          }
          // lib.optionalAttrs (system == "x86_64-linux") {
            inherit windows tracy;
          };

          apps = {
            default = {
              type = "app";
              program = lib.getExe native;
              meta.description = "Run the game";
            };
            serve-wasm = {
              type = "app";
              program = lib.getExe serve-wasm;
              meta.description = "Serve the web build on http://localhost:8080";
            };
          }
          // lib.optionalAttrs (system == "x86_64-linux") {
            tracy = {
              type = "app";
              program = lib.getExe tracy;
              meta.description = "The Tracy profiler for builds with the profile feature";
            };
          };

          checks = {
            # Packaging steps clippy doesn't exercise: linking, wasm-bindgen, wasm-opt.
            inherit native wasm;
            fmt = craneLib.cargoFmt { inherit pname version src; };
            clippy-native = clippy nativeArgs nativeDeps "--all-targets";
            # The screenshot hook (`src/shot.rs`) and Tracy's spans, native only, so they
            # can't rot unseen.
            clippy-shot-profile = clippyApart "--all-targets --features shot,profile";
            clippy-wasm = clippy wasmArgs wasmDeps "--all-targets";
            # The game as packaged: no server's side.
            clippy-game = clippyApart "--no-default-features --bin car-sim";
            inherit server;
            tests = craneLib.cargoTest (
              testArgs
              // {
                cargoArtifacts = testDeps;
                doCheck = true;
                doInstallCargoArtifacts = false;
                RUST_TEST_THREADS = "8";
              }
            );
            # The physics' bits on the web, under node.
            same-bits-web = craneLib.cargoTest (
              webTestArgs
              // {
                cargoArtifacts = craneLib.buildDepsOnly (webTestArgs // { cargoExtraArgs = "--locked"; });
                doCheck = true;
                doInstallCargoArtifacts = false;
                cargoTestExtraArgs = "--lib same_bits";
                CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER = "wasm-bindgen-test-runner";
                nativeBuildInputs = [
                  wasm-bindgen-cli
                  pkgs.nodejs-slim
                ];
              }
            );
          }
          // lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux {
            nixos-module = moduleCheck;
          }
          // {
            nixfmt = nixLint "nixfmt" pkgs.nixfmt "nixfmt --check";
            deadnix = nixLint "deadnix" pkgs.deadnix "deadnix --fail";
          };

          devShells.default = pkgs.mkShell {
            packages = [
              toolchain
              wasm-bindgen-cli
              pkgs.binaryen
              # Runs the web build's same-bits test (`sim/same_bits.rs`, `check.sh`).
              pkgs.nodejs-slim
              pkgs.pkg-config
              pkgs.python3
              pkgs.nixfmt
              pkgs.deadnix
            ]
            ++ buildLibs
            ++ runtimeLibs;
            LD_LIBRARY_PATH = lib.makeLibraryPath runtimeLibs;
            shellHook = ''
              export PATH=${cargo-dev}/bin:$PATH
            '';
          };
        }
      );
    in
    {
      packages = forAllSystems (system: bySystem.${system}.packages);
      apps = forAllSystems (system: bySystem.${system}.apps);
      checks = forAllSystems (system: bySystem.${system}.checks);
      devShells = forAllSystems (system: bySystem.${system}.devShells);

      # The multiplayer server as a NixOS service (see nix/module.nix).
      nixosModules.server = import ./nix/module.nix self;
    };
}
