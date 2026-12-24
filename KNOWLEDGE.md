# Project knowledge

**CI and Nix Rust versions**
CI and release workflows use the current Rust stable toolchain; the development shell follows the Rust version in `flake.lock`. They can differ. Rust 1.99 Clippy rejected the borrowed `stop_name` closure in bus live parsing while the Nix Rust 1.98 check passed. When CI lint fails, inspect its actual Rust version and validate the fix with that toolchain as well as the locked development shell.

**Cargo package include patterns**
Anchor release `include` patterns with a leading `/`. Unanchored names such as `README.md` and `LICENSE` also match files beneath `.direnv/flake-inputs`, and explicit includes override Git ignore rules. A local package check pulled Nixpkgs files into the archive until the patterns were rooted. Inspect the actual `.crate` file list, not just whether packaging compiles.

**Shared package-verification build artifacts**
An existing `target/debug/nkotsu` and its dependency file referenced the extracted `target/package/nagoya-kotsu-cli-0.1.0` sources. Ordinary builds and integration tests reused that old CLI even after the working-tree CLI changed; the same test passed with a fresh `CARGO_TARGET_DIR`. If a new command remains unrecognized after Cargo reports a fresh build, inspect the binary dependency file and verify in a separate target directory. Use a separate target directory for package verification to keep those artifacts out of the development build.

**Global output flag conflicts across subcommands**
Clap's global `conflicts_with` check does not reject every placement of output flags across command levels: `--raw status --json` can parse successfully. Check the parsed `json` and `raw` flags together before creating the API client, so incompatible output modes never trigger a request.

**Local HTTP test server sockets on macOS**
The nonblocking listener can yield nonblocking accepted streams on macOS. Explicitly set each accepted stream to blocking mode before reading a request. Otherwise the fixture's read loop can treat a would-block read as EOF and send a response to an empty request, intermittently turning expected HTTP failures into Hyper `UnexpectedMessage` network errors. HTTP tests became repeatable after this change; production HTTP behavior does not need a workaround.

**Route endpoint names and transport modes**
The official `Suggest/StationInfos/json` response separates `station_name` from `station_div`. The official site's `GetNameFromItem` adds transport-specific suffixes for display; those suffixes are not part of the API's `station_name`. Exact names can identify different transport facilities: `藤が丘` has city bus and subway candidates, and `名古屋` has subway and Aonami Line candidates. Preserve the transport mode when resolving names and constructing the search name.

*Avoid*: Assuming an exact name is unique, merging facilities solely by name, or treating a displayed transport suffix as part of every upstream name field.

Sources: [StationInfos](https://map.kotsu.city.nagoya.jp/optimizeapi/api/Suggest/StationInfos/json?key=%E8%97%A4%E3%81%8C%E4%B8%98&marge=pole), [suggest display logic](https://map.kotsu.city.nagoya.jp/rp/Jassets/lib/js_suggest/js_suggest.js), [route search logic](https://map.kotsu.city.nagoya.jp/rp/Jassets/js/route/JNRMForOSM.js).

**Active timetable masters**
The current bus and subway frontend's `GetStationDataUrl` uses `/station_data/`, even though settings also contain legacy uppercase `/STATION_DATA/` paths. The subway timetable master supplies its own `id`, distinct from the suggest endpoint's `station_cd` and `station_num`. Resolve those masters separately. The bus `station_infos/station_name.json` currently encodes IDs as JSON numeric tokens; preserve their lexical text as strings without numeric conversion.

Sources: [bus station frontend](https://www.kotsu.city.nagoya.jp/rp/Jassets/js/bus/station.js), [subway frontend](https://www.kotsu.city.nagoya.jp/rp/Jassets/js/subway/subway.js).

**Route segment transport classification**
The route XML can report `KEIRONAME=バス` and an empty `LINETYPE` for actual subway segments. Determine subway membership from the confirmed subway `ROSENNAME` values, and bus membership from explicitly bus-marked endpoint names; do not use `KEIRONAME` alone to enforce CLI transport filters. `Nstatus/Status` is the boolean text `true` on a successful response.

Source: official `GetLatitudeLongitudePlusMultiIOSearchRouteDiagram` response for 藤が丘 to 名古屋, using subway endpoints and `use_agency=名古屋市地下鉄`.

**Subway timetable parity checks**
`scripts/verify_subway_timetable.py` compares `subway timetable` and `subway next` with the official timetable data for every station, line, and direction. `fetch` saves the official responses one at a time and never fetches a saved file again; `compare` replays them from a local server with the clock fixed by libfaketime (`nix build nixpkgs#libfaketime`). It builds the expected departures from the official frontend's rules instead of the CLI code, so update its date table when the New Year schedule changes.

The official `終夜` table is the only one split at noon instead of 04:00: its 0–5 o'clock rows belong to January 1. Its 22 and 23 o'clock rows repeat the regular departures, sometimes with a different terminal, so the two tables must not be merged. Express trains have `*` before the symbol in `DESTINATION`, but the legend in `NOTES` lists the symbol without it. Lines without `…` in `NOTES` can be guidance rather than legend entries.

Sources: [subway frontend](https://www.kotsu.city.nagoya.jp/rp/Jassets/js/subway/subway.js), [New Year service notice](https://www.kotsu.city.nagoya.jp/rp/BUSSUBTIC/TRP0002665.htm).
