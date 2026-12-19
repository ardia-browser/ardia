self:
{
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.programs.ardia;

  supportsFeatureOverrides =
    (cfg.package ? override)
    && (
      let
        args = lib.functionArgs cfg.package.override;
      in
      (args ? enableContentBlocker) || (args ? enableCli)
    );

  basePackage =
    if supportsFeatureOverrides && (!cfg.ublock.enable || !cfg.cli.enable) then
      cfg.package.override {
        enableContentBlocker = cfg.ublock.enable;
        enableCli = cfg.cli.enable;
      }
    else
      cfg.package;

  wrappedPackage =
    if cfg.commandLineArgs == [ ] then
      basePackage
    else
      pkgs.symlinkJoin {
        name = "ardia-wrapped-${basePackage.version or "0"}";
        paths = [ basePackage ];
        nativeBuildInputs = [ pkgs.makeWrapper ];
        postBuild = ''
          wrapProgram "$out/bin/ardia" \
            --add-flags ${lib.escapeShellArgs cfg.commandLineArgs}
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
      "${prefix}/config/config.json".text = builtins.toJSON configJson;
    }
    // lib.optionalAttrs (instanceCfg.hooks != { }) {
      "${prefix}/config/hooks.json".text = builtins.toJSON instanceCfg.hooks;
    }
    // lib.mapAttrs' (
      name: themeCfg:
      lib.nameValuePair "${prefix}/config/themes/${name}.json" {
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

    # Reserved for future Folder Sync integration (requires an active
    # org.freedesktop.secrets Secret Service and xdg-desktop-portal).
    # folder-sync = {
    #   enable = lib.mkOption {
    #     type = lib.types.bool;
    #     default = true;
    #     description = ''
    #       Enable Folder Sync support on Linux. Requires a running
    #       `org.freedesktop.secrets` Secret Service (e.g. `gnome-keyring` or
    #       `kwallet`) and `xdg-desktop-portal`.
    #     '';
    #   };
    # };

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

    xdg.dataFile = lib.mkMerge (
      [ (mkConfigFiles "ardia-gpui" cfg) ]
      ++ lib.mapAttrsToList (_: instanceCfg: mkConfigFiles instanceCfg.dataDir instanceCfg) cfg.instances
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
