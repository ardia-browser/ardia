{
  description = "Ardia browser and CLI for Linux";

  inputs.nixpkgs.url = "github:nixos/nixpkgs/nixos-unstable";

  outputs =
    { nixpkgs, ... }:
    let
      system = "x86_64-linux";
      pkgs = nixpkgs.legacyPackages.${system};
      ardia = pkgs.callPackage ./nix/package.nix { };
    in
    {
      packages.${system} = {
        inherit ardia;
        default = ardia;
      };

      apps.${system}.default = {
        type = "app";
        program = nixpkgs.lib.getExe ardia;
        inherit (ardia) meta;
      };

      checks.${system}.ardia = ardia;
      formatter.${system} = pkgs.nixfmt;
    };
}
