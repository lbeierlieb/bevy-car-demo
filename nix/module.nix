# The Car Sim multiplayer server as a NixOS service, with its certificate from Let's
# Encrypt (security.acme) and, if wanted, the web version served at the same domain:
#
#   imports = [ car-sim.nixosModules.server ];
#   security.acme = { acceptTerms = true; defaults.email = "you@example.org"; };
#   services.car-sim = {
#     enable = true;
#     domain = "cars.example.org";
#     openFirewall = true;
#     web.enable = true;
#   };
#
# To hear who joins and leaves through a Telegram bot (the token and the chat id each in
# a file, e.g. from sops-nix: `telegram.tokenFile = config.sops.secrets.….path;`):
#
#   services.car-sim.telegram = { tokenFile = "/run/secrets/…"; chatIdFile = "/run/secrets/…"; };
#
# Players log in to accounts, kept with their cars in an SQLite file under
# /var/lib/car-sim (or `database` / `databaseFile`: MySQL or PostgreSQL). The admin makes
# accounts with `sudo car-sim-user add NAME` (also `password NAME`, `remove NAME`, `list`);
# `guests = true` lets in players without one.
#
# The server takes up a renewed certificate by itself (it looks for changed files every
# minute), so renewals don't drop anyone.
#
# With the web version, nginx also serves the map's split files (`server split`, made from
# `map` at build time) under https://<domain>/map/, where the games fetch them (`mapUrl`).
self:
{
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.services.car-sim;
  inherit (lib)
    mkEnableOption
    mkIf
    mkMerge
    mkOption
    types
    ;
  packages = self.packages.${pkgs.stdenv.hostPlatform.system};
  cert = config.security.acme.certs.${cfg.domain};
  # How the server is told its database, if it has one.
  databaseArgs =
    if cfg.databaseFile != null then
      [
        "--database-file"
        "%d/database"
      ]
    else
      lib.optionals (cfg.database != null) [
        "--database"
        cfg.database
      ];
  # The admin's account command: as the service's user with a database URL (an SQLite file
  # stays the service's), as root with a URL file (it may be root's alone).
  userCommand = pkgs.writeShellScriptBin "car-sim-user" (
    if cfg.databaseFile != null then
      ''
        exec ${lib.getExe cfg.package} --database-file ${lib.escapeShellArg cfg.databaseFile} user "$@"
      ''
    else
      ''
        exec ${pkgs.util-linux}/bin/runuser -u car-sim -- ${lib.getExe cfg.package} --database ${lib.escapeShellArg (toString cfg.database)} user "$@"
      ''
  );
  hasDatabase = cfg.database != null || cfg.databaseFile != null;
  # The map's files for streaming: the server's map split (`server [--map …] split`), in a
  # folder named by its fingerprint.
  mapFiles = pkgs.runCommand "car-sim-map-files" { } ''
    ${lib.getExe cfg.package} --map ${lib.escapeShellArg "${cfg.map}"} split $out
  '';
in
{
  options.services.car-sim = {
    enable = mkEnableOption "the Car Sim multiplayer server";

    package = mkOption {
      type = types.package;
      default = packages.server;
      defaultText = lib.literalExpression "car-sim.packages.\${system}.server";
      description = "The server package.";
    };

    domain = mkOption {
      type = types.str;
      example = "cars.example.org";
      description = ''
        The server's domain: players join it by this name, and its certificate is for it.
        It needs a DNS record pointing at this machine.
      '';
    };

    port = mkOption {
      type = types.port;
      default = 4433;
      description = "The UDP port players join on (WebTransport).";
    };

    openFirewall = mkOption {
      type = types.bool;
      default = false;
      description = ''
        Open the UDP port for players, and TCP 80 for getting the certificate (and 443
        with the web version).
      '';
    };

    traffic = mkOption {
      type = types.ints.between 0 60;
      default = 30;
      description = "The most traffic cars around each player (fewer where the roads around are quiet or at night).";
    };

    maxPlayers = mkOption {
      type = types.ints.positive;
      default = 32;
      description = "The most players at once.";
    };

    mapPlayers = mkOption {
      type = types.enum [
        "self"
        "near"
        "all"
      ];
      default = "near";
      description = ''
        Who a player sees of the others on their map: nobody (`self`), the ones within
        {option}`services.car-sim.mapNear` metres (`near`) or everyone (`all`).
      '';
    };

    mapNear = mkOption {
      type = types.ints.unsigned;
      default = 200;
      description = "How near other players are shown on the map with `mapPlayers = \"near\"` (m).";
    };

    chat = mkOption {
      type = types.bool;
      default = true;
      description = "Whether players can chat (T in the game).";
    };

    nameTags = mkOption {
      type = types.bool;
      default = true;
      description = "Whether the players' cars show their names.";
    };

    aiCars = mkOption {
      type = types.ints.unsigned;
      default = 24;
      description = ''
        The most AI drivers racing at once in all race lobbies (0: none). Each car costs
        the server about 2 % of a core.
      '';
    };

    dayMinutes = mkOption {
      type = types.ints.between 1 1440;
      default = 120;
      description = ''
        How many real minutes a day of the game's clock takes (the sky, and what goes by
        the time of day). 1440: real time.
      '';
    };

    dayStart = mkOption {
      type = types.strMatching "[0-9]{1,2}(:[0-5][0-9])?";
      default = "9:00";
      description = "The time of day the game's clock starts at as the server starts (h or h:mm).";
    };

    weather = mkOption {
      type = types.enum [
        "cycle"
        "clear"
        "cloudy"
        "overcast"
        "fog"
        "drizzle"
        "rain"
        "heavy-rain"
      ];
      default = "cycle";
      description = ''
        The weather: "cycle" changes it over the game's hours (a new course each start),
        anything else holds that state.
      '';
    };

    map = mkOption {
      type = types.path;
      default = ../assets/gerach.terrain;
      defaultText = lib.literalExpression ''"''${car-sim}/assets/gerach.terrain"'';
      example = lib.literalExpression "./my-map.terrain";
      description = ''
        The baked map the server runs (e.g. a re-baked assets/gerach.terrain); by default
        Gerach, the repo's (the server package has no map of its own). The shops, events and spawn are points on this map; the games
        fetch it from {option}`services.car-sim.mapUrl` (made of it at build time:
        {option}`services.car-sim.mapFiles`); without one they can't join.
      '';
    };

    catalogue = mkOption {
      type = types.nullOr types.path;
      default = null;
      example = lib.literalExpression "./my-catalogue";
      description = ''
        The folder of the files of the cars, the parts and the kinds of shop that work on
        them the server runs with (as the repo's
        `catalogue/`). Null: the server package's own. The server won't start if a file is
        wrong, saying which.
      '';
    };

    mapUrl = mkOption {
      type = types.nullOr types.str;
      default = if cfg.web.enable then "/map" else null;
      defaultText = lib.literalExpression ''if web.enable then "/map" else null'';
      example = "https://cdn.example.org/car-sim-map";
      description = ''
        Where the games fetch the map's split files from over HTTP (the server's
        `--map-url`): a path on this domain (the web version's nginx serves
        {option}`services.car-sim.mapFiles` under `/map/`), or a whole URL serving that
        folder elsewhere. Null: no game can join (every game starts without a map and is
        refused).
      '';
    };

    mapFiles = mkOption {
      type = types.package;
      default = mapFiles;
      defaultText = lib.literalExpression "server split of `map` (or the package's Gerach), at build time";
      description = ''
        The map's split files (`server split DIR`'s folder:
        `<fingerprint>-<version>/layer.bin` and a file per group of chunks), served under
        `/map/` with the web version. Their folder is named by the map's fingerprint and
        the files' version, so they're cached for good (`immutable`).
      '';
    };

    shops = mkOption {
      type = types.nullOr types.path;
      default = null;
      example = lib.literalExpression ''"''${car-sim}/assets/shops.cfg"'';
      description = ''
        A file saying where the shops on the map are (lines of kind, the marker's x, z
        and heading, and name, as in the repo's assets/shops.cfg; the markers are exactly
        there; the kinds that work on parts are the files in the catalogue's `shops/`).
        Null: no shops.
      '';
    };

    events = mkOption {
      type = types.nullOr types.path;
      default = null;
      example = lib.literalExpression ''"''${car-sim}/assets/events.cfg"'';
      description = ''
        A file saying where the events on the map are (lines of kind, the marker's x, z
        and heading, and name, as in
        the repo's assets/events.cfg: a car hunt, races with their routes under them, a
        drag strip with its start line; their markers go exactly there). Null: no events. The server checks the races' routes
        against the map when it starts, and won't start if one is wrong.
      '';
    };

    travel = mkOption {
      type = types.nullOr types.path;
      default = null;
      example = lib.literalExpression ''"''${car-sim}/assets/travel.cfg"'';
      description = ''
        A file saying where quick travel goes (lines of the point's x, z and heading, and
        name, as in the repo's assets/travel.cfg: the rescue helicopter flies a player's
        car there and sets it down exactly at the point). Null: no quick travel.
      '';
    };

    spawn = mkOption {
      type = types.nullOr (
        types.submodule {
          options = {
            x = mkOption {
              type = types.number;
              description = "East (m on the map, as the gizmos (1) and the map (M) show it).";
            };
            z = mkOption {
              type = types.number;
              description = "South (m on the map).";
            };
            heading = mkOption {
              type = types.nullOr types.number;
              default = null;
              description = ''
                Compass degrees (0 north, 90 east) to face along the road there. Null: the
                way with more road behind.
              '';
            };
          };
        }
      );
      default = null;
      example = {
        x = -2984.5;
        z = -2007.2;
        heading = 180;
      };
      description = ''
        Where players start: each on a spot of their own in the lanes or on a parking lot,
        whichever are nearest that map point, clear of the shops' and events' markers. Null:
        the game's default in Gerach, or on another map the paved road nearest its centre.
      '';
    };

    database = mkOption {
      type = types.nullOr types.str;
      default = "sqlite:///var/lib/car-sim/car-sim.db";
      example = "postgres://car-sim@localhost/car-sim";
      description = ''
        Where accounts and what players own are kept: an SQLite file (under
        /var/lib/car-sim, the service's state directory), or a MySQL/MariaDB
        (`mysql://user:password@host/db`) or PostgreSQL (`postgres://…`) database, which
        several servers may share (a player plays on one at a time). Null: no accounts,
        everyone plays by the name they give and nothing is kept. Make accounts with
        `sudo car-sim-user add NAME`.
      '';
    };

    databaseFile = mkOption {
      type = types.nullOr types.str;
      default = null;
      example = "/run/secrets/car-sim-database";
      description = ''
        A file holding the database's URL instead of {option}`services.car-sim.database`
        (when it has a password: kept out of the Nix store, read as a systemd credential).
      '';
    };

    guests = mkOption {
      type = types.bool;
      default = false;
      description = ''
        Whether players without an account may play too, by a name that isn't an
        account's and without a password (nothing of theirs is kept).
      '';
    };

    telegram = {
      tokenFile = mkOption {
        type = types.nullOr types.str;
        default = null;
        example = "/run/secrets/car-sim-telegram";
        description = ''
          A file holding a Telegram bot's token (as a string, so the secret stays out of
          the Nix store; e.g. a sops-nix secret's path). If set, the bot tells
          the chat in {option}`services.car-sim.telegram.chatIdFile` who joins and leaves the server.
          The service reads it as a systemd credential, so the file may stay root's.
        '';
      };

      chatIdFile = mkOption {
        type = types.nullOr types.str;
        default = null;
        example = "/run/secrets/car-sim-telegram-chat";
        description = ''
          A file holding the chat the bot writes to (kept secret like the token, read as a
          systemd credential too): a user's, group's or channel's id, or a public
          channel's `@name`. A user must have written to the bot first, and the bot must
          be in a group or channel (an admin in a channel). Write to the bot and open
          `https://api.telegram.org/bot<token>/getUpdates` to find your id.
        '';
      };
    };

    web = {
      enable = mkEnableOption "serving the web version at https://<domain> with nginx (it joins this server)";

      package = mkOption {
        type = types.package;
        default = packages.web;
        defaultText = lib.literalExpression "car-sim.packages.\${system}.web";
        description = "The web build.";
      };

      windows = mkOption {
        type = types.nullOr types.package;
        default = packages.windows or null;
        defaultText = lib.literalExpression "car-sim.packages.\${system}.windows";
        description = ''
          The Windows build, its zip (`car-sim-windows.zip`) offered for download beside the
          web version's page (the web start menu's "Download the Windows build" links to it).
          `null` offers none.
        '';
      };
    };
  };

  config = mkIf cfg.enable (mkMerge [
    {
      assertions = [
        {
          assertion = (cfg.telegram.tokenFile != null) == (cfg.telegram.chatIdFile != null);
          message = "services.car-sim.telegram.tokenFile and chatIdFile go together";
        }
        {
          assertion = cfg.guests -> hasDatabase;
          message = "services.car-sim.guests needs a database (without one, everyone's a guest)";
        }
      ];

      environment.systemPackages = lib.optional hasDatabase userCommand;

      # A user of its own (not `DynamicUser`: that can't share its name with the
      # certificate's group).
      users.users.car-sim = {
        isSystemUser = true;
        group = "car-sim";
      };
      users.groups.car-sim = { };

      systemd.services.car-sim = {
        description = "Car Sim multiplayer server";
        wantedBy = [ "multi-user.target" ];
        wants = [
          "network-online.target"
          "acme-finished-${cfg.domain}.target"
        ];
        after = [
          "network-online.target"
          "acme-finished-${cfg.domain}.target"
        ];
        serviceConfig = {
          ExecStart = lib.escapeShellArgs (
            [
              (lib.getExe cfg.package)
              "--port"
              cfg.port
              "--cert"
              "${cert.directory}/fullchain.pem"
              "--key"
              "${cert.directory}/key.pem"
              "--traffic"
              cfg.traffic
              "--max-players"
              cfg.maxPlayers
              "--map-players"
              cfg.mapPlayers
              "--map-near"
              cfg.mapNear
              "--chat"
              (if cfg.chat then "on" else "off")
              "--name-tags"
              (if cfg.nameTags then "on" else "off")
              "--ai-cars"
              cfg.aiCars
              "--day-minutes"
              cfg.dayMinutes
              "--day-start"
              cfg.dayStart
              "--weather"
              cfg.weather
            ]
            ++ [
              "--map"
              "${cfg.map}"
            ]
            ++ lib.optionals (cfg.catalogue != null) [
              "--catalogue"
              "${cfg.catalogue}"
            ]
            ++ lib.optionals (cfg.mapUrl != null) [
              "--map-url"
              cfg.mapUrl
            ]
            ++ lib.optionals (cfg.shops != null) [
              "--shops"
              "${cfg.shops}"
            ]
            ++ lib.optionals (cfg.events != null) [
              "--events"
              "${cfg.events}"
            ]
            ++ lib.optionals (cfg.travel != null) [
              "--travel"
              "${cfg.travel}"
            ]
            ++ lib.optionals (cfg.spawn != null) [
              "--spawn"
              (lib.concatMapStringsSep " " toString (
                [
                  cfg.spawn.x
                  cfg.spawn.z
                ]
                ++ lib.optional (cfg.spawn.heading != null) cfg.spawn.heading
              ))
            ]
            ++ databaseArgs
            # The engine maps it worked out (in the service's own folder, too).
            ++ [
              "--maps-dir"
              "%S/car-sim/maps"
            ]
            ++ lib.optionals hasDatabase [
              "--guests"
              (if cfg.guests then "on" else "off")
            ]
            # The credentials' copies (%d: the service's credentials directory).
            ++ lib.optionals (cfg.telegram.tokenFile != null) [
              "--telegram-token-file"
              "%d/telegram-token"
              "--telegram-chat-file"
              "%d/telegram-chat"
            ]
          );
          LoadCredential =
            lib.optionals (cfg.telegram.tokenFile != null) [
              "telegram-token:${cfg.telegram.tokenFile}"
              "telegram-chat:${cfg.telegram.chatIdFile}"
            ]
            ++ lib.optional (cfg.databaseFile != null) "database:${cfg.databaseFile}";
          # The SQLite file's home, and the engine maps' (/var/lib/car-sim).
          StateDirectory = "car-sim";
          StateDirectoryMode = "0750";
          Restart = "on-failure";
          RestartSec = 5;
          User = "car-sim";
          Group = "car-sim";
          # To read the certificate.
          SupplementaryGroups = [ cert.group ];
          # A port under 1024 needs the capability; nothing else does.
          AmbientCapabilities = lib.optional (cfg.port < 1024) "CAP_NET_BIND_SERVICE";
          CapabilityBoundingSet = lib.optional (cfg.port < 1024) "CAP_NET_BIND_SERVICE";
          NoNewPrivileges = true;
          ProtectSystem = "strict";
          ProtectHome = true;
          PrivateTmp = true;
          PrivateDevices = true;
          ProtectKernelTunables = true;
          ProtectKernelModules = true;
          ProtectKernelLogs = true;
          ProtectControlGroups = true;
          ProtectClock = true;
          ProtectHostname = true;
          RestrictAddressFamilies = [
            "AF_INET"
            "AF_INET6"
            "AF_UNIX"
          ];
          RestrictNamespaces = true;
          RestrictRealtime = true;
          LockPersonality = true;
          SystemCallArchitectures = "native";
          SystemCallFilter = [ "@system-service" ];
        };
      };

      networking.firewall.allowedUDPPorts = mkIf cfg.openFirewall [ cfg.port ];
    }

    # The certificate alone: ACME's own little web server answers the challenge.
    (mkIf (!cfg.web.enable) {
      security.acme.certs.${cfg.domain} = {
        listenHTTP = ":80";
        group = "car-sim";
      };
      networking.firewall.allowedTCPPorts = mkIf cfg.openFirewall [ 80 ];
    })

    # With the web version: nginx gets the certificate and serves the page.
    (mkIf cfg.web.enable {
      services.nginx = {
        enable = true;
        virtualHosts.${cfg.domain} = {
          enableACME = true;
          forceSSL = true;
          root = cfg.web.package;
          locations."= /car-sim-windows.zip" = mkIf (cfg.web.windows != null) {
            alias = "${cfg.web.windows}/car-sim-windows.zip";
          };
          # The map's files, named by its fingerprint: never changed, cached for good. Any
          # origin may fetch them (the native game needs no CORS, a page elsewhere does).
          locations."/map/" = {
            alias = "${cfg.mapFiles}/";
            extraConfig = ''
              add_header Cache-Control "public, max-age=31536000, immutable";
              add_header Access-Control-Allow-Origin "*";
            '';
          };
        };
      };
      networking.firewall.allowedTCPPorts = mkIf cfg.openFirewall [
        80
        443
      ];
    })
  ]);
}
