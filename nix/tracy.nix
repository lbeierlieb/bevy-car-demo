# The Tracy profiler (GUI, `tracy-capture`, `tracy-csvexport`) of the version whose
# protocol the game's `profile` feature speaks: Tracy 0.15.0 is `tracy-client-sys` 0.31
# (pinned in Cargo.toml). nixpkgs' Tracy is older, so its package built from 0.15.0's
# source, with the libraries Tracy fetches through CPM given as sources (`cmake/vendor.cmake`
# of that release names them and their versions).
{ pkgs }:
let
  inherit (pkgs) fetchFromGitHub;
  github =
    name: owner: repo: rev: hash:
    fetchFromGitHub {
      inherit
        name
        owner
        repo
        rev
        hash
        ;
    };
  cpmSrcs = [
    (github "ImGui" "ocornut" "imgui" "v1.93.0-docking"
      "sha256-NCD0li4ECPSFhhU0egSWMiYNBKSJDoB80rSOUiRAQ6c="
    )
    (fetchFromGitHub {
      name = "nfd";
      owner = "btzy";
      repo = "nativefiledialog-extended";
      rev = "v1.4.1";
      fetchSubmodules = true;
      hash = "sha256-zyVosxjbW4lHT/SNFr0PbeY5conpn9hTfZkxn2kxDQE=";
    })
    (github "PPQSort" "GabTux" "PPQSort" "v1.0.6" "sha256-HgM+p2QGd9C8A8l/VaEB+cLFDrY2HU6mmXyTNh7xd0A=")
    # Fetched by PPQSort.
    (github "PackageProject.cmake" "TheLartians" "PackageProject.cmake" "v1.11.1"
      "sha256-E7WZSYDlss5bidbiWL1uX41Oh6JxBRtfhYsFU19kzIw="
    )
    (github "capstone" "capstone-engine" "capstone" "6.0.0-Alpha11"
      "sha256-ShiRgCDhzJB3/t/jeiWWa1IQgj254S7/8MGXjD+TUiM="
    )
    (github "md4c" "mity" "md4c" "60e8065cfccd5d7ac561115f9a9bfbdf811f5cc9"
      "sha256-rYZQlk25Gken1Ba2m0l50UEXEdQKIZ93Bb8L2FV4tzU="
    )
    (github "base64" "aklomp" "base64" "v0.5.2" "sha256-dIaNfQ/znpAdg0/vhVNTfoaG7c8eFrdDTI0QDHcghXU=")
    (fetchFromGitHub {
      name = "usearch";
      owner = "unum-cloud";
      repo = "usearch";
      rev = "v2.26.4";
      fetchSubmodules = true;
      hash = "sha256-yKVe/LktTLxRvMHGKHw9Qr2EhYTlw440AT0rehUl9zU=";
    })
  ];
  # The manual built into the GUI wants exactly this pandoc (else it downloads it): the
  # release's static binary.
  pandoc =
    let
      release = pkgs.fetchurl {
        url = "https://github.com/jgm/pandoc/releases/download/3.12.1/pandoc-3.12.1-linux-amd64.tar.gz";
        sha256 = "d0c90410e90204c9ca83b8539fac5c7aed01fd537207e4585849f8abc5df20b8";
      };
    in
    pkgs.runCommand "pandoc-3.12.1" { } ''
      tar xzf ${release}
      install -D -m 0555 pandoc-3.12.1/bin/pandoc -t $out/bin
    '';
in
pkgs.tracy.overrideAttrs (old: {
  version = "0.15.0";
  src = fetchFromGitHub {
    name = "tracy";
    owner = "wolfpld";
    repo = "tracy";
    rev = "v0.15.0";
    hash = "sha256-Jzlw1wXNQ/pYhIK+jN47SGCMPftdH4QoDrmh36++VXE=";
  };
  # nixpkgs' patches are for older releases.
  patches = [ ];
  nativeBuildInputs = old.nativeBuildInputs ++ [
    pkgs.python3
    pandoc
  ];
  # The GUI is installed as `tracy`, and its desktop file says so.
  postInstall =
    builtins.replaceStrings [ "Exec=/usr/bin/tracy " ] [ "Exec=tracy-profiler " ]
      old.postInstall;
  # As nixpkgs' package does for its CPM sources.
  postUnpack =
    pkgs.lib.concatMapStrings (s: ''
      cp -R ${s} ${s.name}
      chmod -R u+w ${s.name}
      appendToVar cmakeFlags -DCPM_${s.name}_SOURCE=$(pwd)/${s.name}
    '') cpmSrcs
    + ''
      cp ./tracy/cmake/CPM.cmake PPQSort/cmake/CPM.cmake
    '';
})
