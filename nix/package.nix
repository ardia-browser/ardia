{
  lib,
  stdenvNoCC,
  stdenv,
  fetchurl,
  autoPatchelfHook,
  wrapGAppsHook3,
  desktop-file-utils,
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
stdenvNoCC.mkDerivation (finalAttrs: {
  pname = "ardia";
  version = "0.2.51";

  src = fetchurl {
    url = "https://github.com/ardia-browser/ardia/releases/download/v${finalAttrs.version}/Ardia-${finalAttrs.version}-linux-x64.tar.xz";
    hash = "sha256-+mrvpR/2urPtmVXJZDXZU2diLowMl0ZnX54V+/dlikg=";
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
  dontWrapGApps = true;
  dontWrapQtApps = true;

  installPhase = ''
    runHook preInstall
    mkdir -p "$out/bin" "$out/share" "$out/lib/ardia-cli/current"
    cp -r share/{applications,icons} "$out/share/"
    cp -r lib/ardia "$out/lib/"
    cd "$out/lib/ardia"
    tar -xzf cli/ardia-cli-${finalAttrs.version}-linux-x64.tar.gz \
      --strip-components=1 -C "$out/lib/ardia-cli/current"
    ln -s "$out/lib/ardia-cli/current/bin/ardia" "$out/bin/ardia-cli"
    rm -r cli chrome-sandbox libqt5_shim.so ardia-update ardia-update-verify
    ln -sfn ${lib.getLib vulkan-loader}/lib/libvulkan.so.1 libvulkan.so.1
    substituteInPlace "$out"/share/applications/*.desktop \
      --replace-fail "Exec=ardia " "Exec=$out/bin/ardia "
    runHook postInstall
  '';

  postFixup = ''
    makeQtWrapper "$out/lib/ardia/ardia-launch" "$out/bin/ardia" \
      "''${gappsWrapperArgs[@]}" \
      --set-default ARDIA_CLI_HOME "$out/lib/ardia-cli" \
      --prefix PATH : "${
        lib.makeBinPath [
          coreutils
          gnugrep
          xdg-utils
        ]
      }"
  '';

  doInstallCheck = true;
  installCheckPhase = ''
    runHook preInstallCheck
    "$out/bin/ardia" --version
    "$out/bin/ardia-cli" --version
    desktop-file-validate "$out"/share/applications/*.desktop
    test "$(cat "$out/lib/ardia/VERSION")" = "${finalAttrs.version}"
    test -s "$out/lib/ardia/Resources/Extensions/ublock/manifest.json"
    test -s "$out/share/icons/hicolor/256x256/apps/ardia.png"
    runHook postInstallCheck
  '';

  meta = {
    description = "Chromium browser with a native sidebar, spaces and command line tools";
    homepage = "https://ardia.dev";
    license = lib.licenses.gpl3Only;
    mainProgram = "ardia";
    platforms = [ "x86_64-linux" ];
    sourceProvenance = [ lib.sourceTypes.binaryNativeCode ];
  };
})
