{
  release,
  lib,
  stdenvNoCC,
  stdenv,
  fetchurl,
  writeShellScript,
  autoPatchelfHook,
  wrapGAppsHook3,
  desktop-file-utils,
  enableContentBlocker ? true,
  enableCli ? true,
  alsa-lib,
  at-spi2-core,
  cairo,
  coreutils,
  cups,
  dbus,
  expat,
  fontconfig,
  glib,
  gnugrep,
  gsettings-desktop-schemas,
  gtk3,
  gtk4,
  libdrm,
  libgbm,
  libglvnd,
  libpulseaudio,
  libsecret,
  libva,
  libx11,
  libxcb,
  libxcomposite,
  libxdamage,
  libxext,
  libxfixes,
  libxkbcommon,
  libxrandr,
  nspr,
  nss,
  pango,
  pipewire,
  qt6,
  systemdLibs,
  vulkan-loader,
  xdg-utils,
}:
let
  cpu = if stdenvNoCC.hostPlatform.isAarch64 then "arm64" else "x64";
in
stdenvNoCC.mkDerivation (finalAttrs: {
  pname = "ardia";
  inherit (release) version;

  src = fetchurl {
    url = "https://github.com/ardia-browser/ardia/releases/download/v${finalAttrs.version}/Ardia-${finalAttrs.version}-linux-${cpu}.tar.xz";
    inherit (release) hash;
  };

  nativeBuildInputs = [
    autoPatchelfHook
    wrapGAppsHook3
    qt6.wrapQtAppsHook
    desktop-file-utils
  ];

  buildInputs = [
    alsa-lib
    at-spi2-core
    cairo
    cups
    dbus
    expat
    glib
    gsettings-desktop-schemas
    gtk3
    libgbm
    libx11
    libxcb
    libxcomposite
    libxdamage
    libxext
    libxfixes
    libxkbcommon
    libxrandr
    nspr
    nss
    pango
    qt6.qtbase
    qt6.qtwayland
    stdenv.cc.cc.lib
    systemdLibs
  ];

  runtimeDependencies = map lib.getLib [
    fontconfig
    gtk3
    gtk4
    libdrm
    libglvnd
    libpulseaudio
    libsecret
    libva
    pipewire
  ];

  appendRunpaths = [ "${lib.getLib vulkan-loader}/lib" ];

  dontStrip = true;
  dontAutoPatchelf = true;
  dontWrapGApps = true;
  dontWrapQtApps = true;

  installPhase = ''
    runHook preInstall
    mkdir -p "$out/bin" "$out/share" "$out/lib"
    cp -r share/{applications,icons} "$out/share/"
    cp -r lib/ardia "$out/lib/"
    cd "$out/lib/ardia"
    ${lib.optionalString enableCli ''
      mkdir -p "$out/lib/ardia-cli/current"
      tar -xzf cli/ardia-cli-${finalAttrs.version}-linux-${cpu}.tar.gz \
        --strip-components=1 -C "$out/lib/ardia-cli/current"
      ln -s "$out/lib/ardia-cli/current/bin/ardia" "$out/bin/ardia-cli"
    ''}
    ${lib.optionalString (!enableContentBlocker) ''
      rm -rf Resources/Extensions/ublock Resources/Extensions/ublock.fingerprint
    ''}
    rm -r cli chrome-sandbox libqt5_shim.so ardia-update-verify
    ln -sf ${writeShellScript "ardia-update" ''
      [ "$#" -eq 1 ] && [ "$1" = kind ] || exit 1
      echo managed
    ''} ardia-update
    echo nix > package-manager
    ln -sfn ${lib.getLib vulkan-loader}/lib/libvulkan.so.1 libvulkan.so.1
    substituteInPlace "$out"/share/applications/*.desktop \
      --replace-fail "Exec=ardia " "Exec=$out/bin/ardia "
    runHook postInstall
  '';

  postFixup = ''
    ${lib.optionalString enableCli ''
      (
        unset runtimeDependencies appendRunpaths
        autoPatchelf "$out/lib/ardia-cli"
      )
    ''}
    autoPatchelf "$out/lib/ardia"
    wrapperArgs=(
      "''${gappsWrapperArgs[@]}"
      --prefix PATH : "${
        lib.makeBinPath [
          coreutils
          gnugrep
          xdg-utils
        ]
      }"
    )
    ${lib.optionalString enableCli ''
      wrapperArgs+=(--set-default ARDIA_CLI_HOME "$out/lib/ardia-cli")
    ''}
    makeQtWrapper "$out/lib/ardia/ardia-launch" "$out/bin/ardia" "''${wrapperArgs[@]}"
  '';

  doInstallCheck = true;
  installCheckPhase = ''
    runHook preInstallCheck
    "$out/lib/ardia/ardia" --version
    ${
      if enableCli then
        ''
          "$out/bin/ardia" --json --version
          "$out/bin/ardia-cli" --version
        ''
      else
        ''
          test ! -e "$out/bin/ardia-cli"
        ''
    }
    desktop-file-validate "$out"/share/applications/*.desktop
    test "$(cat "$out/lib/ardia/VERSION")" = "${finalAttrs.version}"
    test "$(env -i "$out/lib/ardia/ardia-update" kind)" = managed
    test "$(cat "$out/lib/ardia/package-manager")" = nix
    if "$out/lib/ardia/ardia-update" install "$TMPDIR"; then exit 1; fi
    ${
      if enableContentBlocker then
        ''
          test -s "$out/lib/ardia/Resources/Extensions/ublock/manifest.json"
        ''
      else
        ''
          test ! -e "$out/lib/ardia/Resources/Extensions/ublock"
        ''
    }
    test -s "$out/share/icons/hicolor/256x256/apps/ardia.png"
    runHook postInstallCheck
  '';

  meta = {
    description = "Chromium browser with a native sidebar, spaces and command line tools";
    homepage = "https://ardia.dev";
    license = lib.licenses.gpl3Only;
    mainProgram = "ardia";
    platforms = [
      "x86_64-linux"
      "aarch64-linux"
    ];
    sourceProvenance = [ lib.sourceTypes.binaryNativeCode ];
  };
})
