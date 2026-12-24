self:
{
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.programs.ardia;

  overrideArgs = lib.functionArgs (cfg.package.override or (_: { }));

  supportsFeatureOverrides =
    (cfg.package ? override) && ((overrideArgs ? enableContentBlocker) || (overrideArgs ? enableCli));

  basePackage =
    if supportsFeatureOverrides && (!cfg.ublock.enable || !cfg.cli.enable) then
      cfg.package.override (
        lib.optionalAttrs (overrideArgs ? enableContentBlocker) {
          enableContentBlocker = cfg.ublock.enable;
        }
        // lib.optionalAttrs (overrideArgs ? enableCli) {
          enableCli = cfg.cli.enable;
        }
      )
    else
      cfg.package;

  wrappedPackage =
    if cfg.commandLineArgs == [ ] then
      basePackage
    else
      let
        wrappedBin = pkgs.writeScript "ardia" ''
          #!${pkgs.bash}/bin/bash
          command_word='^[abcdefghijklmnopqrstuvwxyz][abcdefghijklmnopqrstuvwxyz0123456789-]*$'
          names_a_command() {
            local argument
            while [ "$#" -gt 0 ]; do
              argument=$1
              shift
              case "$argument" in
                --skill | --version | --help | -h) return 0 ;;
                --port | --ws | --timeout | --data-dir) [ "$#" -gt 0 ] && case "$1" in -*) ;; *) shift ;; esac ;;
                --port=* | --ws=* | --timeout=* | --json | --data-dir=*) ;;
                *) [[ "$argument" =~ $command_word && ! -f "$argument" ]]; return ;;
              esac
            done
            return 1
          }
          if [ "$(id -u)" -ne 0 ] && names_a_command "$@"; then
            exec ${lib.escapeShellArg "${basePackage}/bin/ardia"} "$@"
          fi
          exec ${lib.escapeShellArg "${basePackage}/bin/ardia"} ${lib.escapeShellArgs cfg.commandLineArgs} "$@"
        '';
      in
      pkgs.symlinkJoin {
        name = "ardia-wrapped-${basePackage.version or "0"}";
        paths = [ basePackage ];
        postBuild = ''
          if [ -L "$out/bin" ]; then
            rm "$out/bin"
            mkdir -p "$out/bin"
            for entry in "${basePackage}"/bin/*; do
              name=$(basename "$entry")
              if [ "$name" != "ardia" ]; then
                ln -s "$entry" "$out/bin/$name"
              fi
            done
          else
            rm -f "$out/bin/ardia"
          fi
          ln -s "${wrappedBin}" "$out/bin/ardia"
          if [ -L "$out/share" ]; then
            rm "$out/share"
            mkdir -p "$out/share"
            for entry in "${basePackage}"/share/*; do
              name=$(basename "$entry")
              if [ "$name" != "applications" ]; then
                ln -s "$entry" "$out/share/$name"
              fi
            done
          elif [ -L "$out/share/applications" ]; then
            rm "$out/share/applications"
          fi
          mkdir -p "$out/share/applications"
          for desktop in "${basePackage}"/share/applications/*.desktop; do
            [ -e "$desktop" ] || continue
            name=$(basename "$desktop")
            rm -f "$out/share/applications/$name"
            cp "$desktop" "$out/share/applications/$name"
            chmod u+w "$out/share/applications/$name"
            substituteInPlace "$out/share/applications/$name" \
              --replace-fail "Exec=${basePackage}/bin/ardia " "Exec=$out/bin/ardia "
          done
        '';
        meta = basePackage.meta or { };
      };

  mkConfigFiles =
    prefix: instanceCfg:
    let
      mergedSettings = instanceCfg.settings // instanceCfg.ublock.settings;
      configJson =
        lib.optionalAttrs (instanceCfg.theme != null) { inherit (instanceCfg) theme; }
        // lib.optionalAttrs (mergedSettings != { }) { settings = mergedSettings; };
    in
    lib.optionalAttrs (configJson != { }) {
      "${prefix}/config.json".text = builtins.toJSON configJson;
    }
    // lib.optionalAttrs (instanceCfg.hooks != { }) {
      "${prefix}/hooks.json".text = builtins.toJSON instanceCfg.hooks;
    }
    // lib.mapAttrs' (
      name: themeCfg:
      lib.nameValuePair "${prefix}/themes/${name}.json" {
        text = builtins.toJSON themeCfg;
      }
    ) instanceCfg.themes;

  configOptions = {
    ublock.settings = lib.mkOption {
      type = lib.types.attrsOf lib.types.anything;
      default = { };
      example = {
        blockAutoplayEverywhere = true;
      };
      description = ''
        Content-blocker settings merged into `config/config.json`'s flat
        `settings` object alongside `settings`.
      '';
    };

    theme = lib.mkOption {
      type = lib.types.nullOr lib.types.str;
      default = null;
      example = "nord";
      description = "Theme name written to `config/config.json`.";
    };

    themes = lib.mkOption {
      type = lib.types.attrsOf (lib.types.attrsOf lib.types.anything);
      default = { };
      example = {
        nord = {
          dark = {
            accent = "#88c0d0";
          };
        };
      };
      description = "Custom theme definitions written to `config/themes/<name>.json`.";
    };

    hooks = lib.mkOption {
      type = lib.types.attrsOf lib.types.anything;
      default = { };
      example = {
        hooks = [ ];
      };
      description = "Automation rules written to `config/hooks.json`.";
    };

    settings = lib.mkOption {
      type = lib.types.attrsOf lib.types.anything;
      default = { };
      example = {
        tabLayout = "sidebar";
        autoHideTabs = true;
        blockAutoplayEverywhere = true;
      };
      description = ''
        Declarative settings written to `config/config.json` for allowlisted
        Ardia settings keys.
      '';
    };
  };
in
{
  options.programs.ardia = lib.recursiveUpdate {
    enable = lib.mkEnableOption "Ardia browser";

    channel = lib.mkOption {
      type = lib.types.enum [
        "stable"
        "nightly"
      ];
      default = "stable";
      description = "Release channel to install when `programs.ardia.package` is not set.";
    };

    package = lib.mkOption {
      type = lib.types.package;
      default =
        if cfg.channel == "nightly" then
          self.packages.${pkgs.stdenv.hostPlatform.system}.nightly
        else
          self.packages.${pkgs.stdenv.hostPlatform.system}.ardia;
      defaultText = lib.literalExpression ''
        if config.programs.ardia.channel == "nightly"
        then inputs.ardia.packages.''${pkgs.stdenv.hostPlatform.system}.nightly
        else inputs.ardia.packages.''${pkgs.stdenv.hostPlatform.system}.ardia
      '';
      description = "The Ardia browser package to install.";
    };

    commandLineArgs = lib.mkOption {
      type = lib.types.listOf lib.types.str;
      default = [ ];
      example = [
        "--ozone-platform=x11"
      ];
      description = "Extra command-line flags passed to the ardia binary.";
    };

    defaultBrowser = lib.mkOption {
      type = lib.types.bool;
      default = false;
      description = "Register Ardia as the default web browser via xdg.mimeApps.";
    };

    ublock.enable = lib.mkOption {
      type = lib.types.bool;
      default = true;
      description = ''
        Bundle Ardia's built-in uBlock Origin content blocker extension.
        Disabling this overrides `enableContentBlocker = false` on the package.
      '';
    };

    cli.enable = lib.mkOption {
      type = lib.types.bool;
      default = true;
      description = ''
        Bundle `ardia-cli` on PATH and configure `ARDIA_CLI_HOME`.
        Disabling this overrides `enableCli = false` on the package.
      '';
    };

    instances = lib.mkOption {
      type = lib.types.attrsOf (
        lib.types.submodule (
          { name, ... }:
          {
            options = configOptions // {
              dataDir = lib.mkOption {
                type = lib.types.str;
                default = "ardia-instances/${name}";
                description = ''
                  Directory relative to `$XDG_DATA_HOME` where this instance's
                  `config/` files are written, for use with `ARDIA_DATA_DIR`.
                '';
              };
            };
          }
        )
      );
      default = { };
      description = ''
        Per-instance declarative configs written under `$XDG_DATA_HOME/<dataDir>/config/`
        so custom desktop entries or scripts can launch isolated Ardia instances
        with `ARDIA_DATA_DIR` and `--user-data-dir`.
      '';
    };
  } configOptions;

  config = lib.mkIf cfg.enable {
    home.packages = [ wrappedPackage ];

    xdg.configFile = mkConfigFiles "ardia" cfg;

    xdg.dataFile = lib.mkMerge (
      lib.mapAttrsToList (
        _: instanceCfg: mkConfigFiles "${instanceCfg.dataDir}/config" instanceCfg
      ) cfg.instances
    );

    xdg.mimeApps.defaultApplications = lib.mkIf cfg.defaultBrowser {
      "text/html" = [ "ardia.desktop" ];
      "x-scheme-handler/http" = [ "ardia.desktop" ];
      "x-scheme-handler/https" = [ "ardia.desktop" ];
      "x-scheme-handler/about" = [ "ardia.desktop" ];
      "x-scheme-handler/unknown" = [ "ardia.desktop" ];
    };
  };
}
