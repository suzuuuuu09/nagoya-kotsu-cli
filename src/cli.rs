use clap::{Args, Parser, Subcommand, ValueEnum};

const PLACE_INPUT: &str = "施設名または完全修飾名（駅記号は表示用で、地点指定には使えません）";

#[derive(Debug, Parser)]
#[command(
    name = "nkotsu",
    version,
    about = "名古屋市交通局の市バス・地下鉄情報を取得するCLI",
    after_help = "Examples:\n  nkotsu status\n  nkotsu bus live 上社\n  nkotsu subway next 藤が丘\n  nkotsu route 藤が丘 名古屋 --subway\n  nkotsu route 藤が丘 名古屋 --subway --json\n  nkotsu fare 藤が丘 名古屋\n  nkotsu pass 藤が丘 名古屋 --type 大学生 --months 1\n  nkotsu delay-cert --line 東山線\n  nkotsu search 藤が丘\n  nkotsu subway station 藤が丘\n  nkotsu coordinates '藤が丘(名古屋市地下鉄)'\n  nkotsu nearby 藤が丘 --origin-type subway\n\nNotes:\n  --json と --raw は同時指定できません。エラー・警告・診断はstderrへ出します。\n\nDetailed documentation:\n  nkotsu docs list\n  nkotsu docs show <name>",
    disable_help_subcommand = true
)]
pub struct Cli {
    #[arg(
        long,
        global = true,
        help_heading = "Global Options",
        help = "機械処理向けJSONで出力",
        conflicts_with = "raw"
    )]
    pub json: bool,
    #[arg(
        long,
        global = true,
        help_heading = "Global Options",
        help = "内部APIの生レスポンスをURLごとに出力"
    )]
    pub raw: bool,
    #[arg(
        long,
        global = true,
        help_heading = "Global Options",
        help = "キャッシュを再検証して取得"
    )]
    pub refresh: bool,
    #[arg(
        long,
        global = true,
        help_heading = "Global Options",
        help = "永続キャッシュの読み書きを無効化"
    )]
    pub no_cache: bool,
    #[arg(long, global = true, help_heading = "Global Options", help = "HTTPタイムアウト（秒、1以上）", value_name = "SECONDS", default_value = "10", value_parser = clap::value_parser!(u64).range(1..))]
    pub timeout: u64,
    #[arg(
        short = 'v',
        long,
        global = true,
        help_heading = "Global Options",
        help = "HTTP取得・エラーの詳細診断を表示",
        conflicts_with = "quiet"
    )]
    pub verbose: bool,
    #[arg(
        short = 'q',
        long,
        global = true,
        help_heading = "Global Options",
        help = "補助メッセージを抑制（結果・エラー・警告は表示）"
    )]
    pub quiet: bool,
    #[arg(
        long,
        global = true,
        help_heading = "Global Options",
        help = "色を付けずに表示（通常も色なし）"
    )]
    pub no_color: bool,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    #[command(
        about = "運行情報を表示",
        long_about = "市バス・地下鉄の運行状況や運行変更の記事を表示します。記事作成日時とAPI取得日時は別です。",
        after_help = "Examples:\n  nkotsu status\n  nkotsu status --line 東山線 --json\n\nNotes:\n  有効な路線で記事が0件の場合も成功です。取得失敗を平常運行と断定しません。\n\nMore:\n  nkotsu docs show output"
    )]
    Status(Status),
    #[command(
        about = "市バスの停留所・時刻表・接近情報",
        long_about = "市バスの情報を取得します。停留所とのりば、時刻表、バスの接近情報を名前で調べられます。",
        after_help = "Examples:\n  nkotsu bus stop 上社\n  nkotsu bus timetable 上社\n  nkotsu bus live 上社\n\nMore:\n  nkotsu docs show bus"
    )]
    Bus {
        #[command(subcommand)]
        command: Bus,
    },
    #[command(
        about = "地下鉄の駅情報・時刻表・次発列車",
        long_about = "地下鉄駅の基本情報・時刻表と、時刻表から算出した次発の予定列車を取得します。",
        after_help = "Examples:\n  nkotsu subway timetable 藤が丘\n  nkotsu subway next 藤が丘 --limit 3\n  nkotsu subway station 藤が丘\n\nNotes:\n  次発はリアルタイムの列車位置ではありません。\n\nMore:\n  nkotsu docs show subway"
    )]
    Subway {
        #[command(subcommand)]
        command: Subway,
    },
    #[command(
        about = "出発地から到着地までの経路を検索",
        long_about = "出発地から到着地までの経路を検索します。交通手段・経由地・検索時刻を指定できます。",
        after_help = "Examples:\n  nkotsu route '藤が丘(名古屋市地下鉄)' '名古屋(名古屋市地下鉄)' --subway\n  nkotsu route 藤が丘 名古屋 --subway --at 09:00\n  nkotsu route 藤が丘 名古屋 --subway --at 18:00 --arrive\n  nkotsu route 藤が丘 名古屋 --subway --via 栄\n  nkotsu route 藤が丘 名古屋 --subway --stops\n  nkotsu route 藤が丘 名古屋 --subway --json\n\nNotes:\n  --at HH:MM は日本時間の今日として扱い、過去時刻でも翌日へ繰り越しません。\n  完全修飾名は施設を指定し、経路全体の交通手段を制限しません。地下鉄だけなら --subway を指定します。\n  同名の交通施設は自動選択しません。交通手段指定は地点候補と乗車区間の両方に適用します。\n  --bus だけなら市バスのみ、--subway だけなら地下鉄のみ。無指定・両方指定では両方を対象にします。\n  --stops で駅・停留所を取得できない区間は推測で補わず、部分失敗（終了コード5）として示します。\n\nMore:\n  nkotsu docs show route"
    )]
    Route(Route),
    #[command(
        about = "普通運賃を検索",
        long_about = "料金検索用データから駅間の普通運賃を取得します。複数の料金経路がある場合はすべて表示し、最初の経路を最短・推奨経路として扱いません。",
        after_help = "Examples:\n  nkotsu fare 藤が丘 名古屋\n  nkotsu fare 藤が丘 名古屋 --json\n  nkotsu fare 藤が丘 名古屋 --route 東山線\n\nMore:\n  nkotsu docs show fare"
    )]
    Fare(Fare),
    #[command(
        about = "定期券料金を検索",
        long_about = "料金経路ごとの定期券料金を取得します。表示料金から購入資格を判定しません。券種名はAPIの候補から選びます。",
        after_help = "Examples:\n  nkotsu pass 藤が丘 名古屋\n  nkotsu pass 藤が丘 名古屋 --type 大学生 --months 1\n  nkotsu pass 藤が丘 名古屋 --with-bus --json\n\nMore:\n  nkotsu docs show pass"
    )]
    Pass(Pass),
    #[command(
        about = "延着証明書を表示",
        long_about = "交通局が公開している延着証明書の一覧を取得します。現在の遅延状況ではありません。現在の運行状況は status で確認してください。",
        after_help = "Examples:\n  nkotsu delay-cert\n  nkotsu delay-cert --line 東山線 --json\n  nkotsu delay-cert --date 2026-09-08 --limit 5\n\nMore:\n  nkotsu docs show delay-cert"
    )]
    DelayCert(DelayCert),
    #[command(
        about = "駅・バス停を検索",
        long_about = "市バス・地下鉄を横断検索し、名前・種別・完全修飾名を返します。所属路線を網羅する一覧ではありません。",
        after_help = "Examples:\n  nkotsu search 藤が丘\n  nkotsu search 藤が丘 --type subway --limit 5 --json\n\nNotes:\n  複数候補を自動選択しません。次のコマンドへ渡す候補を選んでください。\n\nMore:\n  nkotsu docs show places"
    )]
    Search(Search),
    #[command(
        about = "駅・バス停の座標を表示",
        long_about = "交通局に登録された駅・バス停の代表座標を表示します。利用者や端末の現在位置を取得するコマンドではありません。",
        after_help = "Examples:\n  nkotsu coordinates '藤が丘(名古屋市地下鉄)'\n  nkotsu coordinates 上社 --type bus --json\n\nMore:\n  nkotsu docs show places"
    )]
    Coordinates(Coordinates),
    #[command(
        about = "周辺の駅・バス停を検索",
        long_about = "指定した交通施設を基準に周辺の駅・バス停を探します。距離は徒歩距離ではなく概算直線距離です。端末の現在位置は取得しません。",
        after_help = "Examples:\n  nkotsu nearby '藤が丘(名古屋市地下鉄)'\n  nkotsu nearby 藤が丘 --origin-type subway --result-type bus\n  nkotsu nearby 栄 --origin-type subway --radius 500 --limit 5 --json\n\nMore:\n  nkotsu docs show places"
    )]
    Nearby(Nearby),
    #[command(
        about = "nkotsuの詳細ドキュメントを表示",
        long_about = "バイナリに内蔵された詳細ドキュメントを表示します。通信や永続キャッシュは使用しません。",
        after_help = "Examples:\n  nkotsu docs list\n  nkotsu docs show output\n\nNotes:\n  --json で文書を機械処理向けに取得できます。--raw は使用できません。\n\nMore:\n  nkotsu docs show output"
    )]
    Docs {
        #[command(subcommand)]
        command: Docs,
    },
}

#[derive(Debug, Args)]
pub struct Status {
    #[arg(long, help = "路線を指定（例: 東山線）", value_name = "LINE")]
    pub line: Option<String>,
    #[arg(long, help = "市バスの運行情報に絞り込み（両方指定では絞り込まない）")]
    pub bus: bool,
    #[arg(long, help = "地下鉄の運行情報に絞り込み（両方指定では絞り込まない）")]
    pub subway: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, ValueEnum)]
pub enum PlaceType {
    Bus,
    Subway,
}
impl PlaceType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Bus => "bus",
            Self::Subway => "subway",
        }
    }
    pub fn suffix(self) -> &'static str {
        match self {
            Self::Bus => "名古屋市バス",
            Self::Subway => "名古屋市地下鉄",
        }
    }
}

#[derive(Debug, Args)]
pub struct Coordinates {
    #[arg(help = PLACE_INPUT, value_name = "PLACE")]
    pub place: String,
    #[arg(
        long = "type",
        value_enum,
        help = "地点種別: bus（市バス）/ subway（地下鉄）",
        value_name = "TYPE"
    )]
    pub kind: Option<PlaceType>,
}

#[derive(Debug, Args)]
pub struct Nearby {
    #[arg(
        help = "基準施設の名前または完全修飾名（駅記号は表示用）",
        value_name = "PLACE"
    )]
    pub place: String,
    #[arg(
        long,
        value_enum,
        help = "基準施設の種別: bus（市バス）/ subway（地下鉄）",
        value_name = "TYPE"
    )]
    pub origin_type: Option<PlaceType>,
    #[arg(
        long = "result-type",
        value_enum,
        help = "探す施設の種別: bus（市バス）/ subway（地下鉄）",
        value_name = "TYPE"
    )]
    pub kind: Option<PlaceType>,
    #[arg(long, help = "最大概算直線距離（メートル、1以上、既定1000m）", value_name = "METERS", value_parser = clap::value_parser!(u32).range(1..))]
    pub radius: Option<u32>,
    #[arg(long, conflicts_with = "radius", help = "距離制限なしで近い順に検索")]
    pub no_radius: bool,
    #[arg(long, help = "表示件数（1以上）", value_name = "N", default_value = "10", value_parser = clap::value_parser!(u32).range(1..))]
    pub limit: u32,
}

impl Nearby {
    pub fn effective_radius(&self) -> Option<u32> {
        if self.no_radius {
            None
        } else {
            Some(self.radius.unwrap_or(1000))
        }
    }
}

#[derive(Debug, Args)]
pub struct Search {
    #[arg(help = "検索する駅・バス停名", value_name = "QUERY")]
    pub query: String,
    #[arg(
        long = "type",
        value_enum,
        help = "検索する種別: bus（市バス）/ subway（地下鉄）",
        value_name = "TYPE"
    )]
    pub kind: Option<PlaceType>,
    #[arg(long, help = "表示件数（1以上）", value_name = "N", default_value = "20", value_parser = clap::value_parser!(u32).range(1..))]
    pub limit: u32,
}

#[derive(Debug, Args)]
pub struct Fare {
    #[arg(help = PLACE_INPUT)]
    pub from: String,
    #[arg(help = PLACE_INPUT)]
    pub to: String,
    #[arg(long, help = "料金経路名で絞り込む", value_name = "ROUTE")]
    pub route: Option<String>,
}

#[derive(Debug, Args)]
pub struct Pass {
    #[command(flatten)]
    pub fare: Fare,
    #[arg(long = "type", help = "APIの券種名で絞り込む", value_name = "TYPE")]
    pub ticket_type: Option<String>,
    #[arg(long, help = "定期券の期間で絞り込む", value_name = "MONTHS", value_parser = ["1", "3", "6"])]
    pub months: Option<String>,
    #[arg(long, help = "市バス併用用の定期料金区分を使用")]
    pub with_bus: bool,
}

#[derive(Debug, Args)]
pub struct DelayCert {
    #[arg(long, help = "路線名で絞り込む", value_name = "LINE")]
    pub line: Option<String>,
    #[arg(long, help = "証明対象の日付で絞り込む", value_name = "YYYY-MM-DD", value_parser = calendar_date)]
    pub date: Option<chrono::NaiveDate>,
    #[arg(long, help = "表示件数（1以上、省略時は全件）", value_name = "N", value_parser = clap::value_parser!(u32).range(1..))]
    pub limit: Option<u32>,
}

fn calendar_date(s: &str) -> Result<chrono::NaiveDate, String> {
    let date = chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .map_err(|_| "日付は実在する暦日の YYYY-MM-DD で指定してください".to_owned())?;
    if date.format("%Y-%m-%d").to_string() != s {
        return Err("日付は YYYY-MM-DD で指定してください".into());
    }
    Ok(date)
}

#[derive(Debug, Subcommand)]
pub enum Bus {
    #[command(
        about = "停留所とのりばを表示",
        long_about = "指定した市バス停留所のIDとのりばを表示します。",
        after_help = "Examples:\n  nkotsu bus stop 上社\n  nkotsu bus stop 藤が丘 --json\n\nNotes:\n  名前が曖昧な場合は候補を表示し、自動選択しません。\n\nMore:\n  nkotsu docs show bus"
    )]
    Stop {
        #[arg(help = PLACE_INPUT)]
        stop: String,
    },
    #[command(
        about = "停留所の時刻表を表示",
        long_about = "指定した停留所の予定時刻を表示します。営業日は04:00から翌04:00までで、00〜03時台は24〜27時台として扱います。",
        after_help = "Examples:\n  nkotsu bus timetable 上社\n  nkotsu bus timetable 上社 --day weekday --after 14:00 --limit 10\n\nNotes:\n  自動の日種判定ができない場合は --day を指定してください。有効な条件で0件の場合も成功です。\n\nMore:\n  nkotsu docs show bus"
    )]
    Timetable {
        #[arg(help = PLACE_INPUT)]
        stop: String,
        #[command(flatten)]
        filter: BusTimetable,
    },
    #[command(
        about = "バスの接近情報を表示",
        long_about = "指定した停留所のバス接近情報を表示します。\n\nこれは到着予測ではありません。公式サイトの現在位置情報と通過履歴を表示します。",
        after_help = "Examples:\n  nkotsu bus live 上社\n  nkotsu bus live 上社 --route 上社12\n  nkotsu bus live 上社 --pole 4番\n  nkotsu bus live 上社 --route 上社12 --json\n\nNotes:\n  到着予測時刻・遅延分数・GPS座標を推定して表示しません。\n  現在位置が取得できない場合は「現在位置情報なし」と通過履歴を表示します。\n  通常は未通過・位置関係不明の車両が対象です。--all でも系統・のりばの絞り込みは維持します。\n\nMore:\n  nkotsu docs show bus"
    )]
    Live {
        #[arg(help = PLACE_INPUT)]
        stop: String,
        #[arg(long, help = "系統名で絞り込み（例: 上社12）", value_name = "ROUTE")]
        route: Option<String>,
        #[arg(long, help = "のりばで絞り込み（例: 4番）", value_name = "POLE")]
        pole: Option<String>,
        #[arg(long, help = "対象停留所を通過済みのバスも表示")]
        all: bool,
    },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum BusDayType {
    Weekday,
    Saturday,
    Holiday,
}

#[derive(Debug, Args)]
pub struct BusTimetable {
    #[arg(
        long,
        help = "使用する日種（省略時は自動判定、不明なら指定が必要）",
        value_name = "DAY"
    )]
    pub day: Option<BusDayType>,
    #[arg(long, help = "のりばで絞り込み（例: 4番）", value_name = "POLE")]
    pub pole: Option<String>,
    #[arg(long, help = "系統名で絞り込み（例: 上社12）", value_name = "ROUTE")]
    pub route: Option<String>,
    #[arg(long, value_parser = service_time, help = "指定時刻以降の予定便を表示（00:00〜27:59）", value_name = "HH:MM")]
    pub after: Option<u32>,
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..), help = "表示件数（1以上）", value_name = "N")]
    pub limit: Option<u32>,
}

#[derive(Debug, Subcommand)]
pub enum Subway {
    #[command(
        about = "地下鉄駅の基本情報を表示",
        long_about = "地下鉄駅の名前・駅記号・代表座標を表示します。市バス停の詳細は bus stop を使用してください。",
        after_help = "Examples:\n  nkotsu subway station 藤が丘\n  nkotsu subway station 名古屋 --json\n\nMore:\n  nkotsu docs show places"
    )]
    Station {
        #[arg(help = PLACE_INPUT, value_name = "STATION")]
        station: String,
    },

    #[command(
        about = "地下鉄駅の時刻表を表示",
        long_about = "指定した駅の予定時刻を表示します。営業日は04:00から翌04:00までで、00〜03時台は24〜27時台として扱います。",
        after_help = "Examples:\n  nkotsu subway timetable 藤が丘\n  nkotsu subway timetable 藤が丘 --day weekday --after 14:00 --limit 10\n\nNotes:\n  自動の日種判定ができない場合は --day を指定してください。有効な条件で0件の場合も成功です。\n\nMore:\n  nkotsu docs show subway"
    )]
    Timetable {
        #[arg(help = PLACE_INPUT)]
        station: String,
        #[command(flatten)]
        filter: SubwayFilter,
        #[arg(long, value_parser = service_time, help = "指定時刻以降の予定便を表示（00:00〜27:59）", value_name = "HH:MM")]
        after: Option<u32>,
        #[arg(long, value_parser = clap::value_parser!(u32).range(1..), help = "表示件数（1以上）", value_name = "N")]
        limit: Option<u32>,
    },
    #[command(
        about = "時刻表から次に発車する予定列車を表示",
        long_about = "時刻表から次に発車する予定列車を表示します。\n\nリアルタイムの列車位置ではありません。",
        after_help = "Examples:\n  nkotsu subway next 藤が丘\n  nkotsu subway next 藤が丘 --limit 3\n  nkotsu subway next 栄 --line 東山線 --direction 藤が丘方面\n\nNotes:\n  営業日は04:00で区切り、翌営業日まで検索します。--day の指定は最初の営業日だけに適用します。\n  自動の日種判定ができない場合は --day を指定してください。\n\nMore:\n  nkotsu docs show subway"
    )]
    Next {
        #[arg(help = PLACE_INPUT)]
        station: String,
        #[command(flatten)]
        filter: SubwayFilter,
        #[arg(long, value_parser = service_time, value_name = "HH:MM", help = "指定時刻以降の列車を検索（省略時は現在時刻、00:00〜27:59）")]
        at: Option<u32>,
        #[arg(long, default_value = "5", value_parser = clap::value_parser!(u32).range(1..), help = "表示件数（1以上）", value_name = "N")]
        limit: u32,
    },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum SubwayDayType {
    Weekday,
    Holiday,
    NewYear,
    AllNight,
}

#[derive(Debug, Args)]
pub struct SubwayFilter {
    #[arg(long, help = "路線を指定（例: 東山線）", value_name = "LINE")]
    pub line: Option<String>,
    #[arg(long, help = "方面を指定（例: 藤が丘方面）", value_name = "DIRECTION")]
    pub direction: Option<String>,
    #[arg(
        long,
        help = "使用する日種（省略時は自動判定、不明なら指定が必要）",
        value_name = "DAY"
    )]
    pub day: Option<SubwayDayType>,
}

#[derive(Debug, Args)]
pub struct Route {
    #[arg(help = PLACE_INPUT)]
    pub from: String,
    #[arg(help = PLACE_INPUT)]
    pub to: String,
    #[arg(long, conflicts_with_all = ["first", "last"], value_name = "TIME", help = "検索時刻（HH:MM または YYYY-MM-DDTHH:MM）")]
    pub at: Option<String>,
    #[arg(long, conflicts_with_all = ["first", "last"], help = "--atで指定した時刻までに到着する経路を検索")]
    pub arrive: bool,
    #[arg(long, conflicts_with = "last", help = "始発を検索")]
    pub first: bool,
    #[arg(long, help = "終発を検索")]
    pub last: bool,
    #[arg(
        long,
        help = "経由施設の名前または完全修飾名（駅記号は表示用）",
        value_name = "STATION"
    )]
    pub via: Option<String>,
    #[arg(long, help = "市バスのみを検索対象にする（--subway も指定すると両方）")]
    pub bus: bool,
    #[arg(long, help = "地下鉄のみを検索対象にする（--bus も指定すると両方）")]
    pub subway: bool,
    #[arg(long, help = "ゆっくり乗換を使用")]
    pub slow_transfer: bool,
    #[arg(long, help = "のりば・区間運賃など詳細を表示")]
    pub details: bool,
    #[arg(
        long,
        help = "区間ごとに、乗車地から降車地までの駅・停留所を順番に表示"
    )]
    pub stops: bool,
}

pub fn service_time(s: &str) -> Result<u32, String> {
    let (h, m) = s.split_once(':').ok_or("時刻は HH:MM で指定してください")?;
    let h = h
        .parse::<u32>()
        .map_err(|_| "時刻は HH:MM で指定してください")?;
    let m = m
        .parse::<u32>()
        .map_err(|_| "時刻は HH:MM で指定してください")?;
    if h > 27 || m > 59 {
        return Err("時刻は00:00〜27:59で指定してください".into());
    }
    Ok((if h < 4 { h + 24 } else { h }) * 60 + m)
}

#[derive(Debug, Subcommand)]
pub enum Docs {
    #[command(
        about = "利用できる内蔵ドキュメントを一覧表示",
        after_help = "Examples:\n  nkotsu docs list\n  nkotsu docs list --json\n\nMore:\n  nkotsu docs show output"
    )]
    List,
    #[command(
        about = "指定した内蔵ドキュメントを表示",
        after_help = "Examples:\n  nkotsu docs show bus\n  nkotsu docs show output --json\n\nNotes:\n  文書名は完全一致で指定します。未知の名前は候補と終了コード3を返します。\n\nMore:\n  nkotsu docs show output"
    )]
    Show {
        #[arg(
            help = "文書名: bus / subway / route / fare / pass / delay-cert / places / output / troubleshooting"
        )]
        name: String,
    },
}
