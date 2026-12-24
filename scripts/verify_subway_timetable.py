#!/usr/bin/env python3
"""地下鉄の全駅で、nkotsu の timetable / next と公式の時刻表データを照合する。

公式サイトの応答を保存し、時計を固定した nkotsu の出力と、保存した応答から組み立てた便を比べる。
期待値は公式サイトの表示規則（subway.js）と年末年始の案内から組み立て、nkotsu の実装は参照しない。

    verify_subway_timetable.py fetch SITE_DIR
    verify_subway_timetable.py compare SITE_DIR --nkotsu PATH --faketime PATH/libfaketime.so.1
"""

import argparse
import json
import os
import re
import subprocess
import sys
import threading
import time
import urllib.request
from collections import Counter
from concurrent.futures import ProcessPoolExecutor
from datetime import date, datetime, timedelta
from functools import cache
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

OFFICIAL = "https://www.kotsu.city.nagoya.jp"
SETTINGS = "/rp/Jassets/js/subway/subway_setting.js"
STATIONS = "/station_data/station_subway_infos/station_master.json"
DIAGRAM = "/station_data/station_subway_infos/diagrams/{}.json"

DAY = timedelta(days=1)
HOUR = timedelta(hours=1)

# 公式の「年末年始の市バス・地下鉄の運行および業務のご案内」と暦で決まる日種。
DAY_TYPES = {
    date(2026, 12, 23): "平日",
    date(2026, 12, 24): "平日",
    date(2026, 12, 25): "平日",
    date(2026, 12, 26): "土休日",
    date(2026, 12, 27): "土休日",
    date(2026, 12, 28): "平日",
    date(2026, 12, 29): "土休日",
    date(2026, 12, 30): "土休日",
    date(2026, 12, 31): "年末年始",
    date(2027, 1, 1): "年末年始",
    date(2027, 1, 2): "年末年始",
    date(2027, 1, 3): "年末年始",
    date(2027, 1, 4): "平日",
    date(2027, 1, 5): "平日",
    date(2027, 1, 10): "土休日",
    date(2027, 1, 11): "土休日",  # 成人の日（月曜）
    date(2027, 1, 12): "平日",
}
DATES = [
    date(2026, 12, 24),  # 平日
    date(2026, 12, 25),  # 平日から土曜
    date(2026, 12, 26),  # 土曜
    date(2026, 12, 27),  # 日曜
    date(2026, 12, 28),
    date(2026, 12, 29),
    date(2026, 12, 30),
    date(2026, 12, 31),
    date(2027, 1, 1),
    date(2027, 1, 2),
    date(2027, 1, 3),
    date(2027, 1, 4),
    date(2027, 1, 11),  # 祝日
]
CLOCKS = "00:00 00:30 01:30 02:30 03:30 03:59 04:00 04:01 05:00 12:00 22:30 23:50".split()
AT = "00:00 01:30 02:30 03:59 04:00 04:01 05:30 24:30 27:59".split()

NEW_YEAR_EVE = date(2026, 12, 31)
ALL_NIGHT_START = datetime(2026, 12, 31, 22)
ALL_NIGHT_END = datetime(2027, 1, 1, 6)

# 凡例に「無印」がない路線で、記号のない便が向かう駅。方面の表記の末尾で引く。
UNMARKED = [
    ("上小田井・犬山方面", "上小田井"),
    ("赤池・豊田市方面", "赤池"),
    ("豊田市方面", "豊田市"),
    ("上飯田・小牧・犬山方面", "上飯田"),
    ("平安通方面", "平安通"),
    ("藤が丘方面", "藤が丘"),
    ("高畑方面", "高畑"),
    ("徳重方面", "徳重"),
    ("太閤通方面", "太閤通"),
]


def fetch(site: Path) -> None:
    """保存していない応答だけを、1件ずつ1秒以上空けて取得する。"""

    def save(path: str) -> bytes:
        target = site / path.lstrip("/")
        if not target.exists():
            request = urllib.request.Request(
                OFFICIAL + path, headers={"User-Agent": "nkotsu-verify"}
            )
            with urllib.request.urlopen(request, timeout=30) as response:
                body = response.read()
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(body)
            print("GET", path, len(body), flush=True)
            time.sleep(1.5)
        return target.read_bytes()

    save(SETTINGS)
    for station in json.loads(save(STATIONS)):
        save(DIAGRAM.format(station["id"]))


def serve(site: Path) -> str:
    """保存した応答を返す。/all-night 以下では、終夜運転の期間を2026年の大晦日にした設定を返す。"""
    files = {
        "/" + str(path.relative_to(site)): path.read_bytes()
        for path in site.rglob("*")
        if path.is_file()
    }
    settings = files[SETTINGS].decode()
    enabled = settings.replace("9999/12/31 03:00:00", "2026/12/31 03:00:00").replace(
        "9999/01/01 06:00:00", "2027/01/01 06:00:00"
    )
    assert settings.count("9999/12/31 03:00:00") == 1 and "9999/01/01" not in enabled

    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            _, mode, path = self.path.split("/", 2)
            path = "/" + path
            body = files.get(path)
            if path == SETTINGS and mode == "all-night":
                body = enabled.encode()
            self.send_response(200 if body is not None else 404)
            script = path.endswith(".js")
            self.send_header("Content-Type", "text/javascript" if script else "application/json")
            self.send_header("Content-Length", str(len(body or b"")))
            self.end_headers()
            self.wfile.write(body or b"")

        def log_message(self, *_):
            pass

    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    server.daemon_threads = True
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return f"http://127.0.0.1:{server.server_port}"


def destination(diagram: dict, key: str, symbol: str) -> str | None:
    legend = dict(
        re.findall(r"(\S+?)…(\S+?)行?(?=\s|$)", "\n".join(diagram["NOTES"][key]))
    )
    symbol = symbol.lstrip("*") or "無印"  # ＊は急行を表し、行先は変わらない
    if symbol in legend:
        return legend[symbol]
    if symbol != "無印":
        return None
    return next((to for end, to in UNMARKED if diagram["RAILWAY"].endswith(end)), None)


def trains(line: str, diagram: dict, key: str, anchor: date) -> list[dict]:
    """一つの表を、暦の日時を持つ便へ展開する。終夜の表だけは正午で日付が変わる。"""
    boundary = 12 if key == "終夜" else 4
    result = []
    for hour, minutes in diagram["DIAGRAM"].get(key, {}).items():
        for minute, symbol in zip(minutes, diagram["DESTINATION"][key][hour], strict=True):
            day = anchor if int(hour) >= boundary else anchor + DAY
            at = datetime(day.year, day.month, day.day, int(hour), int(minute))
            service = (at - 4 * HOUR).date()
            hours = at.hour + (24 if at.date() > service else 0)
            result.append(
                {
                    "time": f"{hours:02}:{at.minute:02}",
                    "departure": at.isoformat() + "+09:00",
                    "service_date": service.isoformat(),
                    "day_type": key,
                    "line": line,
                    "direction": diagram["RAILWAY"],
                    "platform": diagram["PLATFORM"],
                    "destination": destination(diagram, key, symbol),
                    "destination_symbol": symbol.strip(),
                    "at": at,
                }
            )
    return result


def service_day(line: str, diagram: dict, day: date, key: str, nights: set[date]) -> list[dict]:
    """営業日の便。終夜運転の時間帯は、公式の終夜ダイヤが通常のダイヤに代わる。"""
    if key not in diagram["DIAGRAM"]:
        key = "土休日"
    result = trains(line, diagram, key, day)
    for night in nights & {day - DAY, day}:
        special = trains(line, diagram, "終夜", night)
        if special:
            shift = datetime.combine(night, datetime.min.time()) - datetime(2026, 12, 31)
            start, end = ALL_NIGHT_START + shift, ALL_NIGHT_END + shift
            assert all(start <= train["at"] < end for train in special)
            result = [train for train in result if not start <= train["at"] < end]
            result += [t for t in special if t["service_date"] == day.isoformat()]
    return result


@cache
def station_data(site: str, station: str) -> dict:
    return json.loads((Path(site) / DIAGRAM.format(station).lstrip("/")).read_bytes())


def service_time(day: date, clock: str) -> datetime:
    hour, minute = map(int, clock.split(":"))
    hour += 24 if hour < 4 else 0
    return datetime.combine(day, datetime.min.time()) + timedelta(hours=hour, minutes=minute)


OVERRIDES = {"weekday": "平日", "holiday": "土休日", "new-year": "年末年始", "all-night": "終夜"}


def expected(site: str, case: dict) -> tuple[str, str, list[dict], bool]:
    clock = case["clock"]
    day = (clock - 4 * HOUR).date()
    selected = [
        (line, diagram)
        for line, diagrams in station_data(site, case["station"]).items()
        for diagram in diagrams
        if case["line"] in (None, line) and case["direction"] in (None, diagram["RAILWAY"])
    ]
    override = OVERRIDES.get(case["day"])
    nights = {NEW_YEAR_EVE} if case["mode"] == "all-night" else set()
    following = nights | ({day} if override == "終夜" else set())

    result = []
    for line, diagram in selected:
        if override == "終夜":
            first = trains(line, diagram, "終夜", day)
        elif override:
            first = service_day(line, diagram, day, override, set())
        else:
            first = service_day(line, diagram, day, DAY_TYPES[day], nights)
        if case["command"] == "next":
            first = [t for t in first if t["service_date"] == day.isoformat()]
            tomorrow = day + DAY
            first += service_day(line, diagram, tomorrow, DAY_TYPES[tomorrow], following)
        result += first

    if case["command"] == "next":
        start = clock
        if case["at"]:
            start = service_time(day, case["at"])
        result = [t for t in result if t["at"] >= start]
    if case["after"]:
        start = service_time(day, case["after"])
        result = [t for t in result if t["at"] >= start]
    result.sort(key=lambda t: t["at"])

    has_night = any("終夜" in diagram["DIAGRAM"] for _, diagram in selected)
    hint = not override and day not in nights and day == NEW_YEAR_EVE and has_night
    return day.isoformat(), override or DAY_TYPES[day], result, hint


def check_human(run: subprocess.CompletedProcess, day: str, day_type: str, want: list) -> str | None:
    """--json を付けない出力と、--quiet で案内が消えることを確かめる。"""
    lines = run.stdout.rstrip("\n").split("\n")
    if lines[1:4] != [f"営業日: {day}", f"日種: {day_type}", "予定時刻"]:
        return f"見出しが違う: {lines[:4]}"
    trains = [
        "{time} {line} {direction} {platform} {} ({service_date}, {day_type})".format(
            train["destination"] or "行先不明", **train
        )
        for train in want
    ] or ["該当する予定便はありません"]
    if Counter(lines[4:]) != Counter(trains):
        return f"表示した便が違う: {next(iter(Counter(lines[4:]) - Counter(trains)), 'なし')}"
    return f"--quiet で案内が出た: {run.stderr!r}" if run.stderr else None


def check(job: tuple) -> tuple[dict, int, str | None]:
    site, base, nkotsu, faketime, case = job
    output = "--quiet" if case["human"] else "--json"
    args = [nkotsu, "--no-cache", output, "subway", case["command"], case["name"]]
    for option in ("line", "direction", "day", "at", "after", "limit"):
        if case[option] is not None:
            args += [f"--{option}", str(case[option])]
    environment = {
        "PATH": os.environ["PATH"],
        "HOME": os.environ["HOME"],
        "TZ": "JST-9",
        "LD_PRELOAD": faketime,
        "FAKETIME": case["clock"].strftime("%Y-%m-%d %H:%M:%S"),
        "FAKETIME_DONT_FAKE_MONOTONIC": "1",
        "NKOTSU_BASE_URL": f"{base}/{case['mode']}",
    }
    run = subprocess.run(args, env=environment, capture_output=True, text=True, timeout=60)
    day, day_type, want, hint = expected(site, case)
    if run.returncode != 0:
        return case, len(want), f"終了コード{run.returncode}: {run.stderr.strip()}"
    if case["human"]:
        return case, len(want), check_human(run, day, day_type, want)

    result = json.loads(run.stdout)
    data = result["data"]
    if set(result) != {"schema_version", "complete", "data", "errors"} or set(data) != {
        "station",
        "scheduled",
        "service_date",
        "day_type",
        "departures",
    }:
        return case, len(want), f"JSONの項目が違う: {sorted(result)} {sorted(data)}"
    if (result["schema_version"], result["complete"], result["errors"]) != (1, True, []):
        return case, len(want), "JSONの完全性が違う"
    if data["station"] != {"name": case["name"], "type": "subway"} or data["scheduled"] is not True:
        return case, len(want), f"駅が違う: {data['station']}"
    head = (data["service_date"], data["day_type"])
    if head != (day, day_type):
        return case, len(want), f"営業日・日種 {head} / 公式 {(day, day_type)}"

    got = data["departures"]
    if any(a["departure"] > b["departure"] for a, b in zip(got, got[1:])):
        return case, len(want), "発車時刻の順に並んでいない"

    limit = case["limit"] or (5 if case["command"] == "next" else len(want))
    size = min(limit, len(want))
    want = [{key: value for key, value in train.items() if key != "at"} for train in want]
    if len(got) != size:
        return case, size, f"件数 {len(got)} / 公式 {size}"

    # 表示件数で切れる位置に同時刻の便が複数あるときは、どの便が残ってもよい。
    last = want[size - 1]["departure"] if size else ""
    count = lambda rows: Counter(json.dumps(row, ensure_ascii=False, sort_keys=True) for row in rows)
    extra = count(got) - count(row for row in want if row["departure"] <= last)
    missing = count(row for row in want[:size] if row["departure"] < last) - count(got)
    if extra or missing:
        example = lambda rows: next(iter(rows), "なし")
        return case, size, (
            f"余分{extra.total()}件 不足{missing.total()}件"
            f"\n    nkotsu: {example(extra)}\n    公式  : {example(missing)}"
        )
    guidance = [
        line.startswith("hint: ") and "--day all-night" in line for line in run.stderr.splitlines()
    ]
    if guidance != [True] * hint:
        return case, size, f"終夜の案内が違う（必要: {hint}）: {run.stderr!r}"
    return case, size, None


def cases(site: str) -> list[dict]:
    stations = json.loads((Path(site) / STATIONS.lstrip("/")).read_bytes())
    result = []

    def add(command: str, clock: datetime, station: dict, **options) -> None:
        case = dict.fromkeys(("line", "direction", "day", "at", "after", "limit", "human"))
        case |= {"command": command, "clock": clock, "station": station["id"]}
        case |= {"name": station["name"], **options}
        result.extend({**case, "mode": mode} for mode in ("official", "all-night"))

    for station in stations:
        directions = [
            {"line": line, "direction": diagram["RAILWAY"]}
            for line, diagrams in station_data(site, station["id"]).items()
            for diagram in diagrams
        ]
        for day in DATES:
            midnight = datetime.combine(day, datetime.min.time())
            noon = midnight + 12 * HOUR
            for clock in CLOCKS:
                hour, minute = map(int, clock.split(":"))
                at = midnight + timedelta(hours=hour, minutes=minute)
                add("next", at, station)
                add("next", at, station, limit=100000)
                for direction in directions:
                    add("next", at, station, limit=5, **direction)
            for at in AT:
                add("next", noon, station, at=at, limit=100000)
            for clock in (midnight + 4 * HOUR, noon, midnight + timedelta(hours=27, minutes=59)):
                add("timetable", clock, station)
                add("timetable", clock, station, human=True)
            for after in ("00:00", "04:00", "22:00", "27:59"):
                add("timetable", noon, station, after=after)
                add("timetable", noon, station, after=after, limit=7)
                add("timetable", noon, station, after=after, day="all-night")
            for direction in directions:
                add("timetable", noon, station, **direction)
            for override in OVERRIDES:
                add("timetable", noon, station, day=override)
                add("next", noon, station, day=override, limit=100000)
                add("next", noon, station, day=override, limit=60, at="22:00")
                add("next", midnight + HOUR, station, day=override)
                for direction in directions:
                    add("next", midnight + HOUR, station, day=override, limit=12, **direction)
    return result


def compare(site: Path, nkotsu: str, faketime: str) -> int:
    base = serve(site)
    jobs = [(str(site), base, nkotsu, faketime, case) for case in cases(str(site))]
    runs, compared, failed, stations = Counter(), Counter(), Counter(), set()
    kinds: dict[str, list] = {}
    with ProcessPoolExecutor() as pool:
        for case, size, problem in pool.map(check, jobs, chunksize=32):
            day = (case["clock"] - 4 * HOUR).date()
            key = (case["mode"], day, case["command"])
            runs[key] += 1
            compared[key] += size
            stations.add(case["station"])
            if problem:
                failed[key] += 1
                kinds.setdefault(re.sub(r"\d+", "N", problem.split("\n")[0]), []).append(
                    (case, problem)
                )

    print("設定 / 営業日 / コマンド / 実行回数 / 照合した便 / 差のある実行")
    for key in sorted(runs):
        mode, day, command = key
        print(f"{mode:9} {day} {command:9} {runs[key]:6} {compared[key]:9} {failed[key]:6}")
    for kind, found in kinds.items():
        print(f"\n[{len(found)}件] {kind}")
        for case, problem in found[:3]:
            options = {k: str(v) for k, v in case.items() if v is not None and k != "station"}
            print(f"  {options}\n    {problem}")
    print(
        f"\n合計: {len(stations)}駅 {runs.total()}回実行 {compared.total()}便を照合、"
        f"差のある実行 {failed.total()}件"
    )
    return 1 if failed else 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    for name in ("fetch", "compare"):
        command = commands.add_parser(name)
        command.add_argument("site", type=Path)
    command.add_argument("--nkotsu", required=True)
    command.add_argument("--faketime", required=True)
    options = parser.parse_args()

    if options.command == "fetch":
        fetch(options.site)
        return 0
    return compare(options.site, options.nkotsu, options.faketime)


if __name__ == "__main__":
    sys.exit(main())
