{
  description = "Ardia browser and CLI for Linux";

  inputs.nixpkgs.url = "github:nixos/nixpkgs/nixos-unstable";

  outputs =
    { self, nixpkgs, ... }:
    let
      eachSystem = nixpkgs.lib.genAttrs [
        "x86_64-linux"
        "aarch64-linux"
      ];
      package =
        system: file:
        let
          pin = builtins.fromJSON (builtins.readFile file);
        in
        nixpkgs.legacyPackages.${system}.callPackage ./nix/package.nix {
          release = if system == "aarch64-linux" then pin.arm64 else pin;
        };
      packages = eachSystem (system: rec {
        ardia = package system ./nix/stable.json;
        nightly = package system ./nix/nightly.json;
        default = ardia;
      });
      app = pkg: {
        type = "app";
        program = nixpkgs.lib.getExe pkg;
        inherit (pkg) meta;
      };
    in
    {
      inherit packages;

      apps = eachSystem (system: {
        default = app packages.${system}.ardia;
        nightly = app packages.${system}.nightly;
      });

      overlays.default = final: _prev: {
        inherit (self.packages.${final.stdenv.hostPlatform.system}) ardia;
        ardia-nightly = self.packages.${final.stdenv.hostPlatform.system}.nightly;
      };

      homeManagerModules = {
        default = import ./nix/hm-module.nix self;
        ardia = import ./nix/hm-module.nix self;
      };

      checks = eachSystem (
        system:
        let
          pkgs = nixpkgs.legacyPackages.${system};
          inherit (packages.${system}) ardia nightly;
          evalHm =
            ardiaCfg:
            pkgs.lib.evalModules {
              modules = [
                self.homeManagerModules.default
                {
                  options.home.packages = pkgs.lib.mkOption {
                    type = pkgs.lib.types.listOf pkgs.lib.types.package;
                    default = [ ];
                  };
                  options.xdg.configFile = pkgs.lib.mkOption {
                    type = pkgs.lib.types.attrsOf pkgs.lib.types.anything;
                    default = { };
                  };
                  options.xdg.dataFile = pkgs.lib.mkOption {
                    type = pkgs.lib.types.attrsOf pkgs.lib.types.anything;
                    default = { };
                  };
                  options.xdg.mimeApps.defaultApplications = pkgs.lib.mkOption {
                    type = pkgs.lib.types.attrsOf (pkgs.lib.types.listOf pkgs.lib.types.str);
                    default = { };
                  };
                  config.programs.ardia = ardiaCfg;
                }
              ];
              specialArgs = { inherit pkgs; };
            };
          fullHm = evalHm {
            enable = true;
            defaultBrowser = true;
            commandLineArgs = [
              "--ozone-platform=x11"
              "--disable-gpu"
            ];
            ublock.settings = {
              blockAutoplayEverywhere = true;
            };
            theme = "nord";
            themes.nord.dark.accent = "#88c0d0";
            hooks.hooks = [ ];
            instances.work = {
              theme = "work";
              settings = {
                tabLayout = "top";
              };
            };
            settings = {
              tabLayout = "sidebar";
            };
          };
          minimalHm = evalHm {
            enable = true;
            ublock.enable = false;
            cli.enable = false;
          };
          nightlyHm = evalHm {
            enable = true;
            channel = "nightly";
          };
          fullPkg = builtins.head fullHm.config.home.packages;
          minimalPkg = builtins.head minimalHm.config.home.packages;
          nightlyPkg = builtins.head nightlyHm.config.home.packages;
          configText = fullHm.config.xdg.configFile."ardia/config.json".text;
          themeText = fullHm.config.xdg.configFile."ardia/themes/nord.json".text;
          hooksText = fullHm.config.xdg.configFile."ardia/hooks.json".text;
          workConfigText = fullHm.config.xdg.dataFile."ardia-instances/work/config/config.json".text;
          mimeHttps = fullHm.config.xdg.mimeApps.defaultApplications."x-scheme-handler/https";
          stubPkg =
            let
              stubBin = pkgs.writeScript "ardia" ''
                #!${pkgs.bash}/bin/bash
                printf '%s\n' "$@"
              '';
            in
            pkgs.runCommandLocal "ardia-stub-0.0.0" { } ''
              mkdir -p "$out/bin" "$out/share/applications"
              ln -s "${stubBin}" "$out/bin/ardia"
              printf '[Desktop Entry]\nName=Ardia\nExec=%s/bin/ardia %%U\n' "$out" > "$out/share/applications/ardia.desktop"
            '';
          stubHm = evalHm {
            enable = true;
            package = stubPkg;
            commandLineArgs = [
              "--ozone-platform=x11"
              "--disable-gpu"
            ];
          };
          stubWrapped = builtins.head stubHm.config.home.packages;
          hm-module = pkgs.runCommandLocal "ardia-hm-module-check" { } ''
            test "${fullPkg.name}" = "ardia-wrapped-${ardia.version}"
            test "${builtins.unsafeDiscardStringContext minimalPkg.drvPath}" != "${builtins.unsafeDiscardStringContext ardia.drvPath}"
            test "${builtins.unsafeDiscardStringContext nightlyPkg.drvPath}" = "${builtins.unsafeDiscardStringContext nightly.drvPath}"
            test '${configText}' = '{"settings":{"blockAutoplayEverywhere":true,"tabLayout":"sidebar"},"theme":"nord"}'
            test '${themeText}' = '{"dark":{"accent":"#88c0d0"}}'
            test '${hooksText}' = '{"hooks":[]}'
            test '${workConfigText}' = '{"settings":{"tabLayout":"top"},"theme":"work"}'
            test "${builtins.head mimeHttps}" = "ardia.desktop"
            test "${builtins.toString (minimalHm.config.xdg.configFile ? "ardia/config.json")}" = ""
            grep -qF "Exec=${fullPkg}/bin/ardia " "${fullPkg}"/share/applications/*.desktop
            grep -qF "Exec=${stubWrapped}/bin/ardia %U" "${stubWrapped}/share/applications/ardia.desktop"
            test "$("${stubWrapped}/bin/ardia" --help)" = "--help"
            test "$("${stubWrapped}/bin/ardia" tabs)" = "tabs"
            test "$("${stubWrapped}/bin/ardia" --json tabs)" = "$(printf '%s\n%s' --json tabs)"
            test "$("${stubWrapped}/bin/ardia" https://example.com)" = "$(printf '%s\n%s\n%s' --ozone-platform=x11 --disable-gpu https://example.com)"
            touch "$out"
          '';
        in
        {
          inherit ardia nightly hm-module;
        }
      );
      formatter = eachSystem (system: nixpkgs.legacyPackages.${system}.nixfmt);
    };
}
