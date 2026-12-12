//! The words and ratings of the demo, English and Japanese side by side.
//! Keys tie the lists together; they are never shown.

/// A text in English and Japanese.
pub(super) type Text = (&'static str, &'static str);

pub(super) const NAME: Text = ("Midnight at the Museum", "真夜中の美術館");

pub(super) const ITEM: Text = (
    "**Nocturne One** is a display case that locks, watches and breathes for the object inside it. \
It is a product with digital elements under the EU Cyber Resilience Act.\n\n\
In three weeks the exhibition *Treasures of the Night Sky* opens at the Harbour Museum. \
Its star is the Comet Crown, four hundred years old and on loan. Ten Nocturne One cases travel with the tour.\n\n\
A crew that calls itself the Magpies has the same three weeks. One of them listens to radios, \
one picks locks, one writes software, and one is good with people.\n\n\
This analysis answers one question before opening night: **how could they get the crown, and what stops them?**\n\n\
*The company, the museum, the crown and the crew are invented.*",
    "**Nocturne One** は、展示物のために施錠・監視・空調を行う展示ケースです。\
EUサイバーレジリエンス法における「デジタル要素を備えた製品」にあたります。\n\n\
3週間後、ハーバー美術館で「夜空の至宝展」が開幕します。\
主役は、借用中の400年前の「彗星の冠」です。10台のNocturne Oneが巡回展に同行します。\n\n\
「マグパイ」と名乗る一味にも、同じ3週間があります。無線を傍受する者、\
錠を開ける者、ソフトウェアを書く者、そして人あしらいのうまい者がいます。\n\n\
この分析は、開幕の夜までに一つの問いに答えます。**一味はどうやって冠を手に入れるのか。それを何が止めるのか。**\n\n\
*会社、美術館、冠、一味はすべて架空です。*",
);

/// Systems: key, name, outside the product.
pub(super) const SYSTEMS: &[(&str, Text, bool)] = &[
    ("case", ("Display case", "展示ケース"), false),
    ("gallery", ("Gallery network", "展示室ネットワーク"), false),
    (
        "fleet",
        ("Fleet cloud and app", "フリートクラウドとアプリ"),
        false,
    ),
    ("museum", ("Museum security", "美術館の警備"), true),
];

/// Components: key, system, name, description.
pub(super) const COMPONENTS: &[(&str, &str, Text, Text)] = &[
    (
        "controller",
        "case",
        ("Case controller", "ケースコントローラー"),
        (
            "The brain of the case. It checks every command, drives the lock and keeps the opening record.",
            "ケースの頭脳。すべてのコマンドを検証し、錠を駆動し、開閉記録を保持します。",
        ),
    ),
    (
        "lock",
        "case",
        ("Lid and lock drive", "蓋と錠の駆動部"),
        (
            "Two bolts and the motor of the glass lid. An emergency key opens the bolts without power.",
            "2本のボルトとガラス蓋のモーター。停電時は非常用の鍵でボルトを開けられます。",
        ),
    ),
    (
        "sensors",
        "case",
        ("Glass and vibration sensors", "ガラス・振動センサー"),
        (
            "Report touch, vibration and an open lid ten times a second.",
            "接触、振動、蓋の開放を毎秒10回報告します。",
        ),
    ),
    (
        "climate",
        "case",
        ("Climate unit", "空調ユニット"),
        (
            "Holds 45 percent humidity and 20 degrees around the object.",
            "展示物の周囲を湿度45%、温度20度に保ちます。",
        ),
    ),
    (
        "reader",
        "case",
        ("Curator badge reader", "学芸員バッジリーダー"),
        (
            "Opens the case for a curator who stands in front of it.",
            "ケースの前に立つ学芸員のためにケースを開けます。",
        ),
    ),
    (
        "gateway",
        "gallery",
        ("Gallery gateway", "展示室ゲートウェイ"),
        (
            "Connects all cases of a room to the cloud, with a 4G backup link.",
            "展示室の全ケースをクラウドに接続します。4Gのバックアップ回線があります。",
        ),
    ),
    (
        "cloud",
        "fleet",
        ("Fleet service", "フリートサービス"),
        (
            "Knows every case of the tour, its state and who may open it.",
            "巡回展の全ケースについて、状態と開けてよい人を管理します。",
        ),
    ),
    (
        "app",
        "fleet",
        ("Curator app", "学芸員アプリ"),
        (
            "Curators open cases and set the climate from a tablet.",
            "学芸員がタブレットからケースを開け、空調を設定します。",
        ),
    ),
    (
        "updates",
        "fleet",
        ("Update service", "更新サービス"),
        (
            "Builds and sends firmware to the cases.",
            "ファームウェアを作成し、ケースに配信します。",
        ),
    ),
    (
        "desk",
        "museum",
        ("Security desk", "警備室"),
        (
            "Night guards watch the alarms. The desk belongs to the museum, not to the product.",
            "夜間警備員が警報を監視します。警備室は美術館のもので、製品の範囲外です。",
        ),
    ),
];

/// Interfaces: key, component, kind, name.
pub(super) const INTERFACES: &[(&str, &str, &str, Text)] = &[
    (
        "case-ethernet",
        "controller",
        "ethernet",
        ("Gallery cable", "展示室ケーブル"),
    ),
    (
        "usb",
        "controller",
        "usb",
        ("USB service port", "USBサービスポート"),
    ),
    (
        "debug",
        "controller",
        "debug",
        ("Debug header", "デバッグ端子"),
    ),
    (
        "bluetooth",
        "controller",
        "bluetooth",
        ("Bluetooth service key", "Bluetoothサービスキー"),
    ),
    ("lock-bus", "lock", "serial", ("Lock bus", "錠バス")),
    (
        "sensor-bus",
        "sensors",
        "serial",
        ("Sensor bus", "センサーバス"),
    ),
    (
        "climate-bus",
        "climate",
        "serial",
        ("Climate bus", "空調バス"),
    ),
    (
        "badge-field",
        "reader",
        "nfc",
        ("Badge field", "バッジ読取部"),
    ),
    ("wifi", "gateway", "wifi", ("Museum Wi-Fi", "美術館Wi-Fi")),
    (
        "cellular",
        "gateway",
        "cellular",
        ("4G backup link", "4Gバックアップ回線"),
    ),
    (
        "fleet-api",
        "cloud",
        "web-api",
        ("Fleet API", "フリートAPI"),
    ),
    (
        "login-page",
        "app",
        "user-interface",
        ("Login page", "ログイン画面"),
    ),
    (
        "update-download",
        "updates",
        "web-api",
        ("Update download", "更新ダウンロード"),
    ),
    ("alarm-line", "desk", "ethernet", ("Alarm line", "警報回線")),
];

/// Data flows: name, from, to, interface.
pub(super) const FLOWS: &[(Text, &str, &str, &str)] = &[
    (("Unlock request", "解錠要求"), "app", "cloud", "fleet-api"),
    (
        ("Case commands", "ケースへのコマンド"),
        "cloud",
        "gateway",
        "fleet-api",
    ),
    (
        ("Signed command", "署名付きコマンド"),
        "gateway",
        "controller",
        "case-ethernet",
    ),
    (
        ("Open and close", "開閉指示"),
        "controller",
        "lock",
        "lock-bus",
    ),
    (
        ("Touch and vibration", "接触と振動"),
        "sensors",
        "controller",
        "sensor-bus",
    ),
    (
        ("Climate set-points", "空調の設定値"),
        "controller",
        "climate",
        "climate-bus",
    ),
    (
        ("Badge number", "バッジ番号"),
        "reader",
        "controller",
        "badge-field",
    ),
    (("Alarm", "警報"), "gateway", "desk", "alarm-line"),
    (
        ("Firmware image", "ファームウェアイメージ"),
        "updates",
        "controller",
        "update-download",
    ),
];

/// Trust boundaries: name, members.
pub(super) const BOUNDARIES: &[(Text, &[&str])] = &[
    (
        ("Inside the glass case", "ガラスケースの内側"),
        &["controller", "lock", "sensors", "climate", "reader"],
    ),
    (("Museum building", "美術館の建物"), &["gateway", "desk"]),
    (
        ("Maker's cloud", "メーカーのクラウド"),
        &["cloud", "app", "updates"],
    ),
];

/// Functions: name, component.
pub(super) const FUNCTIONS: &[(Text, &str)] = &[
    (("Keep the object locked", "展示物を施錠して守る"), "lock"),
    (("Raise the alarm", "警報を出す"), "sensors"),
    (("Hold the climate", "空調を保つ"), "climate"),
    (("Open for a curator", "学芸員のために開ける"), "controller"),
    (
        ("Update the firmware", "ファームウェアを更新する"),
        "updates",
    ),
];

/// Assets: key, component, security properties, name.
pub(super) const ASSETS: &[(&str, &str, &[&str], Text)] = &[
    (
        "unlock",
        "controller",
        &["authenticity"],
        ("Unlock command", "解錠コマンド"),
    ),
    (
        "alarm",
        "sensors",
        &["availability"],
        ("Alarm signal", "警報信号"),
    ),
    (
        "firmware",
        "controller",
        &["integrity"],
        ("Case firmware", "ケースのファームウェア"),
    ),
    (
        "keys",
        "controller",
        &["confidentiality"],
        ("Device keys", "機器鍵"),
    ),
    (
        "set-points",
        "climate",
        &["integrity"],
        ("Climate set-points", "空調の設定値"),
    ),
    (
        "account",
        "app",
        &["authorization"],
        ("Curator account", "学芸員アカウント"),
    ),
    (
        "rota",
        "desk",
        &["confidentiality"],
        ("Guard rota", "警備シフト表"),
    ),
    (
        "record",
        "controller",
        &["non-repudiation"],
        ("Opening record", "開閉記録"),
    ),
    (
        "badge",
        "reader",
        &["authenticity"],
        ("Curator badge", "学芸員バッジ"),
    ),
    (
        "key",
        "lock",
        &["authorization"],
        ("Emergency key", "非常用の鍵"),
    ),
    (
        "service",
        "cloud",
        &["availability"],
        ("Fleet service", "フリートサービス"),
    ),
    ("lid", "lock", &["integrity"], ("Lid movement", "蓋の動き")),
];

/// Harms: key, name, ratings (category, level), why they are rated so.
pub(super) type Harm = (
    &'static str,
    Text,
    &'static [(&'static str, &'static str)],
    Text,
);

pub(super) const HARMS: &[Harm] = &[
    (
        "theft",
        ("The Comet Crown is stolen", "「彗星の冠」が盗まれる"),
        &[
            ("financial-material", "severe"),
            ("availability-continuity", "major"),
        ],
        (
            "The crown cannot be replaced. The lender ends the tour the same day.",
            "冠は替えがききません。貸出元はその日のうちに巡回展を打ち切ります。",
        ),
    ),
    (
        "late",
        (
            "The theft is noticed only in the morning",
            "盗難が翌朝まで発覚しない",
        ),
        &[
            ("financial-material", "major"),
            ("availability-continuity", "moderate"),
        ],
        (
            "Six lost hours are enough to leave the country.",
            "6時間の遅れがあれば国外に逃げられます。",
        ),
    ),
    (
        "damp",
        (
            "Damp air cracks the enamel of the crown",
            "湿気で冠の琺瑯がひび割れる",
        ),
        &[("financial-material", "major")],
        (
            "Enamel cracks after about ten days above 60 percent humidity. It can be restored, at great cost.",
            "湿度60%超が10日ほど続くと琺瑯がひび割れます。多額の費用をかければ修復できます。",
        ),
    ),
    (
        "hand",
        ("The closing lid crushes a hand", "閉まる蓋に手を挟まれる"),
        &[("safety-health", "major")],
        (
            "The lid weighs 90 kilograms. Curators work with both hands in the case.",
            "蓋の重さは90kgです。学芸員は両手をケースに入れて作業します。",
        ),
    ),
    (
        "rota-known",
        (
            "Strangers know when a guard is alone",
            "警備員が一人になる時間が外部に知られる",
        ),
        &[("data-privacy", "moderate"), ("safety-health", "moderate")],
        (
            "The rota names people and their working hours.",
            "シフト表には氏名と勤務時間が載っています。",
        ),
    ),
    (
        "tour-stops",
        (
            "All ten cases must be taken out of service",
            "10台すべてのケースが使えなくなる",
        ),
        &[
            ("availability-continuity", "severe"),
            ("financial-material", "major"),
        ],
        (
            "One copied key would open every case of the tour.",
            "鍵が1つ複製されると、巡回展の全ケースが開けられます。",
        ),
    ),
    (
        "no-proof",
        (
            "Nobody can prove who opened the case",
            "誰がケースを開けたか証明できない",
        ),
        &[("financial-material", "major")],
        (
            "The insurer pays only if the opening record is complete.",
            "保険会社は、開閉記録が完全な場合にのみ支払います。",
        ),
    ),
    (
        "blind",
        (
            "Curators cannot see or open the cases",
            "学芸員がケースを確認も開閉もできない",
        ),
        &[("availability-continuity", "moderate")],
        (
            "The cases stay locked and the local alarm still works.",
            "ケースは施錠されたままで、館内の警報は動作します。",
        ),
    ),
];

/// How a threat is treated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Decision {
    /// Security requirements, by key.
    Reduce(&'static [&'static str]),
    /// The claim, by key.
    Share(&'static str),
    /// The claim, by key.
    Retain(&'static str),
    /// The function is taken out.
    Avoid,
}

/// One threat scenario.
pub(super) struct Threat {
    /// Also the key of its attack tree.
    pub key: &'static str,
    pub name: Text,
    pub asset: &'static str,
    pub category: &'static str,
    pub harms: &'static [&'static str],
    pub decision: Decision,
    /// Where Annex I of the regulation asks for this.
    pub annex: &'static str,
    pub story: Text,
    /// Whether one success works on every case, and why.
    pub scales: Option<(bool, Text)>,
}

pub(super) const THREATS: &[Threat] = &[
    Threat {
        key: "forged-unlock",
        name: (
            "The crew sends a forged unlock command",
            "一味が偽の解錠コマンドを送る",
        ),
        asset: "unlock",
        category: "spoofing",
        harms: &["theft"],
        decision: Decision::Reduce(&["fresh-command"]),
        annex: "CRA-1.2",
        story: (
            "The radio specialist sits in the museum café with a laptop and a cold coffee.",
            "無線担当は、冷めたコーヒーとノートPCを前に美術館のカフェに座っています。",
        ),
        scales: Some((
            true,
            (
                "A command that works once works on every case in the room.",
                "一度通用したコマンドは、同じ展示室の全ケースに通用します。",
            ),
        )),
    },
    Threat {
        key: "silent-alarm",
        name: (
            "The alarm never reaches the security desk",
            "警報が警備室に届かない",
        ),
        asset: "alarm",
        category: "denial-of-service",
        harms: &["late"],
        decision: Decision::Reduce(&["silence-is-alarm"]),
        annex: "CRA-1.2",
        story: (
            "A thief does not need a quiet case. A quiet security desk is enough.",
            "泥棒に必要なのは静かなケースではなく、静かな警備室です。",
        ),
        scales: None,
    },
    Threat {
        key: "altered-firmware",
        name: (
            "Altered firmware reports a closed lid",
            "改変ファームウェアが「閉」と報告する",
        ),
        asset: "firmware",
        category: "tampering",
        harms: &["theft", "late"],
        decision: Decision::Reduce(&["maker-software"]),
        annex: "CRA-2.7",
        story: (
            "The case would open and say it is closed. The software writer calls this the polite way.",
            "ケースは開きながら「閉じている」と答えます。ソフトウェア担当はこれを「礼儀正しいやり方」と呼びます。",
        ),
        scales: Some((
            true,
            (
                "One false update reaches all ten cases.",
                "偽の更新1つが10台すべてに届きます。",
            ),
        )),
    },
    Threat {
        key: "copied-keys",
        name: (
            "The device keys are copied from a retired case",
            "廃棄ケースから機器鍵が複製される",
        ),
        asset: "keys",
        category: "information-disclosure",
        harms: &["tour-stops"],
        decision: Decision::Reduce(&["one-case-one-key"]),
        annex: "CRA-1.2",
        story: (
            "Last month the crew bought a scratched Nocturne One at an online auction for 240 euros.",
            "先月、一味は傷のあるNocturne Oneをネットオークションで240ユーロで落札しました。",
        ),
        scales: Some((
            true,
            (
                "Today all cases of one tour share a key.",
                "現状では、同じ巡回展の全ケースが鍵を共有しています。",
            ),
        )),
    },
    Threat {
        key: "slow-climate",
        name: (
            "The climate is changed one percent a day",
            "空調が1日1%ずつ変えられる",
        ),
        asset: "set-points",
        category: "tampering",
        harms: &["damp"],
        decision: Decision::Reduce(&["safe-climate"]),
        annex: "CRA-1.2",
        story: (
            "A damaged crown goes to a restorer's workshop. The workshop has no guards.",
            "傷んだ冠は修復工房へ運ばれます。工房に警備員はいません。",
        ),
        scales: None,
    },
    Threat {
        key: "curator-rights",
        name: (
            "A visitor account becomes a curator",
            "来館者アカウントが学芸員になる",
        ),
        asset: "account",
        category: "elevation-of-privilege",
        harms: &["theft"],
        decision: Decision::Reduce(&["server-decides", "fresh-command"]),
        annex: "CRA-1.2",
        story: (
            "Everybody may sign up in the app for a guided tour. The form has one hidden field too many.",
            "ガイドツアーのために誰でもアプリに登録できます。そのフォームには、隠し項目が一つ多いのです。",
        ),
        scales: None,
    },
    Threat {
        key: "guard-rota",
        name: (
            "The guard rota is read by strangers",
            "警備シフト表が外部の者に読まれる",
        ),
        asset: "rota",
        category: "information-disclosure",
        harms: &["rota-known"],
        decision: Decision::Retain("rota-accepted"),
        annex: "CRA-1.2",
        story: (
            "Knowing the hour helps the crew, but it opens nothing.",
            "時間がわかれば一味の助けになりますが、それで開くものはありません。",
        ),
        scales: None,
    },
    Threat {
        key: "wiped-record",
        name: (
            "The opening is removed from the record",
            "開閉の記録が消される",
        ),
        asset: "record",
        category: "repudiation",
        harms: &["no-proof"],
        decision: Decision::Reduce(&["provable-opening"]),
        annex: "CRA-1.2",
        story: (
            "The best theft is one that nobody can say happened.",
            "最良の盗みとは、起きたと誰にも言えない盗みです。",
        ),
        scales: None,
    },
    Threat {
        key: "cloned-badge",
        name: ("A cloned badge opens the case", "複製バッジでケースが開く"),
        asset: "badge",
        category: "spoofing",
        harms: &["theft"],
        decision: Decision::Reduce(&["badge-not-copied"]),
        annex: "CRA-1.2",
        story: (
            "The queue in the museum shop is long. Somebody stands a little too close.",
            "ミュージアムショップの列は長く、誰かが少し近すぎる所に立っています。",
        ),
        scales: None,
    },
    Threat {
        key: "emergency-key",
        name: (
            "The emergency key opens the case",
            "非常用の鍵でケースが開く",
        ),
        asset: "key",
        category: "elevation-of-privilege",
        harms: &["theft"],
        decision: Decision::Share("museum-vets-guards"),
        annex: "CRA-1.2",
        story: (
            "Every case can be opened by hand in a fire. The key hangs in a safe at the security desk.",
            "火災時にはどのケースも手で開けられます。鍵は警備室の金庫にあります。",
        ),
        scales: Some((
            false,
            (
                "The key opens one case at a time, by hand.",
                "鍵で開けられるのは、手作業で一度に1台だけです。",
            ),
        )),
    },
    Threat {
        key: "cloud-outage",
        name: (
            "The fleet service is down on opening night",
            "開幕の夜にフリートサービスが停止する",
        ),
        asset: "service",
        category: "denial-of-service",
        harms: &["blind"],
        decision: Decision::Share("host-keeps-service"),
        annex: "CRA-1.2",
        story: (
            "It makes noise and opens nothing. But everybody would look at the screens.",
            "騒ぎにはなりますが、何も開きません。ただ、全員が画面に気を取られます。",
        ),
        scales: None,
    },
    Threat {
        key: "moving-lid",
        name: (
            "The lid moves while hands are inside",
            "手が入っている間に蓋が動く",
        ),
        asset: "lid",
        category: "tampering",
        harms: &["hand"],
        decision: Decision::Avoid,
        annex: "CRA-1.2",
        story: (
            "Nobody in the crew wants this. Remote closing is taken out of the product, so it cannot happen.",
            "一味の誰もこれを望んでいません。遠隔閉鎖の機能を製品から外すので、起こりえなくなります。",
        ),
        scales: None,
    },
];

/// The step several trees share: name, where, attack type, likelihood,
/// attacker.
pub(super) const AFTER_HOURS: (Text, &str, &str, &str, &str) = (
    ("Get inside the museum after closing", "閉館後に館内へ入る"),
    "desk",
    "physical-tampering",
    "medium",
    "organised-crime",
);

/// Whether a control counts now, later, or only once switched on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Status {
    Built,
    Planned,
    Off,
}

/// One security control.
pub(super) struct Control {
    pub key: &'static str,
    pub name: Text,
    pub status: Status,
    /// A preset of the methodology.
    pub preset: Option<&'static str>,
    /// Components or interfaces it is fitted to.
    pub on: &'static [&'static str],
    /// Attack types it makes harder, and the most that stays possible.
    pub rules: &'static [(&'static str, &'static str)],
    /// Steps it makes harder: tree, English step text, what stays possible.
    pub steps: &'static [(&'static str, &'static str, &'static str)],
    pub about: Text,
}

pub(super) const CONTROLS: &[Control] = &[
    Control {
        key: "secure-boot",
        name: ("Secure boot", "セキュアブート"),
        status: Status::Built,
        preset: Some("secure-boot"),
        on: &["controller"],
        rules: &[],
        steps: &[],
        about: (
            "In the product since 2024. The controller starts only software it can check.",
            "2024年から製品に搭載。コントローラーは検証できるソフトウェアだけを起動します。",
        ),
    },
    Control {
        key: "sealed",
        name: ("Sealed sensor housing", "封印されたセンサー筐体"),
        status: Status::Built,
        preset: Some("housing-sealed"),
        on: &["sensors"],
        rules: &[],
        steps: &[],
        about: (
            "A broken seal is visible from two metres.",
            "封印が破れると2m離れていても見えます。",
        ),
    },
    Control {
        key: "signed-updates",
        name: ("Signed updates", "署名付き更新"),
        status: Status::Planned,
        preset: Some("secure-flash"),
        on: &["controller"],
        rules: &[],
        steps: &[(
            "altered-firmware",
            "Let the case install the unsigned image",
            "very-low",
        )],
        about: (
            "The case installs only images signed by the maker. Its own bypass tree shows how the crew would get round it.",
            "ケースはメーカーが署名したイメージだけを導入します。回避ツリーは、一味がこれをどうすり抜けるかを示します。",
        ),
    },
    Control {
        key: "no-rollback",
        name: (
            "No way back to old firmware",
            "旧ファームウェアへの巻き戻し防止",
        ),
        status: Status::Planned,
        preset: None,
        on: &["controller"],
        rules: &[
            ("firmware-modification", "very-low"),
            ("bootloader-exploit", "very-low"),
        ],
        steps: &[],
        about: (
            "A counter in the chip refuses every older image.",
            "チップ内のカウンターが古いイメージをすべて拒否します。",
        ),
    },
    Control {
        key: "usb-closed",
        name: (
            "USB port open only during service",
            "USBポートは保守中のみ有効",
        ),
        status: Status::Planned,
        preset: None,
        on: &["usb"],
        rules: &[("physical-tampering", "very-low")],
        steps: &[],
        about: (
            "The port has no power until the maker's service opens it for one hour.",
            "メーカーの保守窓口が1時間だけ有効にするまで、ポートには通電しません。",
        ),
    },
    Control {
        key: "debug-locked",
        name: ("Debug port locked", "デバッグポートのロック"),
        status: Status::Planned,
        preset: Some("debug-port-locked"),
        on: &["debug"],
        rules: &[],
        steps: &[],
        about: (
            "Locked at the end of the production line.",
            "生産ラインの最終工程でロックします。",
        ),
    },
    Control {
        key: "key-chip",
        name: ("Keys in a security chip", "セキュリティチップでの鍵保管"),
        status: Status::Planned,
        preset: Some("hsm-key-storage"),
        on: &["controller"],
        rules: &[],
        steps: &[],
        about: (
            "The keys never leave the chip.",
            "鍵がチップの外に出ることはありません。",
        ),
    },
    Control {
        key: "own-key",
        name: ("One key per case", "ケースごとに固有の鍵"),
        status: Status::Planned,
        preset: None,
        on: &[],
        rules: &[],
        steps: &[
            ("copied-keys", "Read the keys from flash", "very-low"),
            (
                "copied-keys",
                "Recover the key from the power trace",
                "very-low",
            ),
        ],
        about: (
            "The key of the auction case opens the auction case, and nothing else.",
            "オークションのケースの鍵で開くのは、そのケースだけです。",
        ),
    },
    Control {
        key: "signed-commands",
        name: (
            "Signed commands that work once",
            "一度だけ有効な署名付きコマンド",
        ),
        status: Status::Planned,
        preset: None,
        on: &["case-ethernet"],
        rules: &[("remote-network", "very-low")],
        steps: &[],
        about: (
            "A recorded command is worthless one second later.",
            "記録されたコマンドは、1秒後には無価値になります。",
        ),
    },
    Control {
        key: "two-people",
        name: (
            "Two people for every remote opening",
            "遠隔開錠は必ず二人で",
        ),
        status: Status::Planned,
        preset: None,
        on: &[],
        rules: &[],
        steps: &[
            (
                "forged-unlock",
                "Send an unlock request for somebody else's case",
                "very-low",
            ),
            (
                "curator-rights",
                "Sign in with the stolen password",
                "very-low",
            ),
        ],
        about: (
            "A second curator confirms on their own tablet.",
            "別の学芸員が自分のタブレットで承認します。",
        ),
    },
    Control {
        key: "split-network",
        name: (
            "Guest Wi-Fi apart from the cases",
            "来館者用Wi-Fiとケースの分離",
        ),
        status: Status::Planned,
        preset: Some("network-firewall"),
        on: &["wifi"],
        rules: &[],
        steps: &[],
        about: (
            "Visitors get a network that ends at the café.",
            "来館者用ネットワークはカフェまでで途切れます。",
        ),
    },
    Control {
        key: "heartbeat",
        name: ("Silence raises the alarm", "無音こそ警報"),
        status: Status::Planned,
        preset: None,
        on: &["cellular", "alarm-line"],
        rules: &[
            ("wireless-proximity", "very-low"),
            ("remote-network", "low"),
        ],
        steps: &[],
        about: (
            "Each case reports every second. After ten silent seconds a guard must look.",
            "各ケースは毎秒報告します。10秒間沈黙すると、警備員が確認に行かなければなりません。",
        ),
    },
    Control {
        key: "climate-limits",
        name: (
            "Climate limits in hardware",
            "ハードウェアによる空調の上下限",
        ),
        status: Status::Planned,
        preset: None,
        on: &["climate-bus"],
        rules: &[("local-bus-injection", "very-low")],
        steps: &[],
        about: (
            "The unit refuses any humidity above 50 percent, whoever asks.",
            "誰の指示であっても、湿度50%を超える設定は拒否します。",
        ),
    },
    Control {
        key: "second-factor",
        name: ("Second factor at login", "ログイン時の二要素認証"),
        status: Status::Planned,
        preset: None,
        on: &["login-page"],
        rules: &[("remote-network", "low")],
        steps: &[],
        about: (
            "A password alone opens nothing.",
            "パスワードだけでは何も開きません。",
        ),
    },
    Control {
        key: "server-roles",
        name: (
            "Roles are set only by the server",
            "役割はサーバーだけが設定",
        ),
        status: Status::Planned,
        preset: None,
        on: &[],
        rules: &[],
        steps: &[(
            "curator-rights",
            "Change the role in the sign-up request",
            "very-low",
        )],
        about: (
            "The service ignores any role that a sign-up request brings along.",
            "登録要求に含まれる役割は、サービス側で無視します。",
        ),
    },
    Control {
        key: "second-record",
        name: (
            "Second opening record at the museum",
            "美術館側の第二の開閉記録",
        ),
        status: Status::Planned,
        preset: None,
        on: &[],
        rules: &[],
        steps: &[
            (
                "wiped-record",
                "Delete one line of the opening record",
                "very-low",
            ),
            (
                "wiped-record",
                "Reset the record to the factory state",
                "very-low",
            ),
        ],
        about: (
            "Every opening is also written to a log that the maker cannot change.",
            "すべての開閉は、メーカーが変更できない記録にも書き込まれます。",
        ),
    },
    Control {
        key: "smart-badge",
        name: ("Badges that prove themselves", "自らを証明するバッジ"),
        status: Status::Planned,
        preset: None,
        on: &["badge-field"],
        rules: &[("wireless-proximity", "very-low")],
        steps: &[],
        about: (
            "The badge answers a new question each time. A copied number is worth nothing.",
            "バッジは毎回異なる問いに答えます。番号を写しても役に立ちません。",
        ),
    },
    Control {
        key: "lid-by-hand",
        name: ("The lid closes only by hand", "蓋は手でのみ閉じる"),
        status: Status::Planned,
        preset: None,
        on: &[],
        rules: &[],
        steps: &[(
            "moving-lid",
            "Send a close command during the installation",
            "very-low",
        )],
        about: (
            "The motor can open the lid, never close it.",
            "モーターは蓋を開けられますが、閉じることはできません。",
        ),
    },
    Control {
        key: "paired-key",
        name: (
            "Courier key paired at the museum",
            "美術館でペアリングする輸送用キー",
        ),
        status: Status::Off,
        preset: None,
        on: &["bluetooth"],
        rules: &[("wireless-proximity", "very-low")],
        steps: &[],
        about: (
            "Needed only if the tour travels with Bluetooth keys. Switch it on together with Touring mode.",
            "Bluetoothキーを使って巡回する場合にのみ必要です。「巡回モード」と合わせて有効にします。",
        ),
    },
    Control {
        key: "two-keys",
        name: (
            "The emergency key needs two people",
            "非常用の鍵は二人で使用",
        ),
        status: Status::Off,
        preset: None,
        on: &[],
        rules: &[],
        steps: &[
            (
                "emergency-key",
                "Pay the night guard to open the case",
                "very-low",
            ),
            (
                "silent-alarm",
                "Ask the night guard to mute the alarm",
                "low",
            ),
        ],
        about: (
            "Kept in reserve, in case the guards cannot be trusted after all.",
            "警備員を信頼できないとわかった場合の備えです。",
        ),
    },
];

/// The control whose bypass is worked out as a tree of its own, and the tree.
pub(super) const BYPASS: (&str, &str) = ("signed-updates", "bypass-updates");

/// Who is responsible: key, name, role.
pub(super) const PARTIES: &[(&str, Text, aegis_model::PartyKind)] = &[
    (
        "us",
        ("Nocturne Cases (maker)", "Nocturne Cases（メーカー）"),
        aegis_model::PartyKind::Us,
    ),
    (
        "museum",
        ("Harbour Museum", "ハーバー美術館"),
        aegis_model::PartyKind::Customer,
    ),
    (
        "host",
        ("Cloud host", "クラウド事業者"),
        aegis_model::PartyKind::Supplier,
    ),
    (
        "courier",
        ("Fine-art courier", "美術品輸送会社"),
        aegis_model::PartyKind::Other,
    ),
];

/// Security requirements: key, name, controls, who is responsible.
pub(super) type Goal = (
    &'static str,
    Text,
    &'static [&'static str],
    &'static [&'static str],
);

pub(super) const GOALS: &[Goal] = &[
    (
        "fresh-command",
        (
            "A case opens only on a fresh command that two people stand behind",
            "ケースは、二人が責任を負う新しいコマンドでのみ開くこと",
        ),
        &[
            "signed-commands",
            "two-people",
            "split-network",
            "paired-key",
        ],
        &["us", "courier"],
    ),
    (
        "silence-is-alarm",
        (
            "The security desk notices a silent case within ten seconds",
            "警備室は、沈黙したケースに10秒以内に気づくこと",
        ),
        &["heartbeat", "sealed"],
        &["us", "museum"],
    ),
    (
        "maker-software",
        (
            "A case runs only current software from its maker",
            "ケースは、メーカーの最新ソフトウェアだけを動作させること",
        ),
        &["secure-boot", "signed-updates", "no-rollback", "usb-closed"],
        &["us"],
    ),
    (
        "one-case-one-key",
        (
            "Nothing taken from one case opens another case",
            "あるケースから得たもので、別のケースが開かないこと",
        ),
        &["own-key", "key-chip", "debug-locked"],
        &["us"],
    ),
    (
        "safe-climate",
        (
            "The climate never leaves the safe range",
            "空調が安全な範囲から外れないこと",
        ),
        &["climate-limits", "second-factor"],
        &["us"],
    ),
    (
        "server-decides",
        (
            "Only the fleet service decides who is a curator",
            "誰が学芸員かは、フリートサービスだけが決めること",
        ),
        &["server-roles", "second-factor"],
        &["us"],
    ),
    (
        "provable-opening",
        (
            "Every opening can be proved afterwards",
            "すべての開閉を後から証明できること",
        ),
        &["second-record", "usb-closed"],
        &["us", "museum"],
    ),
    (
        "badge-not-copied",
        (
            "A badge cannot be copied in passing",
            "すれ違いざまにバッジを複製できないこと",
        ),
        &["smart-badge"],
        &["us"],
    ),
];

/// Claims: key, name, who is responsible.
pub(super) const CLAIMS: &[(&str, Text, &str)] = &[
    (
        "rota-accepted",
        (
            "The remaining risk of a leaked rota is accepted, because it opens nothing",
            "シフト表の漏えいは何も開けないため、残るリスクを受容する",
        ),
        "us",
    ),
    (
        "museum-vets-guards",
        (
            "The museum vets everyone who can reach the emergency key",
            "美術館は、非常用の鍵に触れる全員の身元を確認する",
        ),
        "museum",
    ),
    (
        "host-keeps-service",
        (
            "The cloud host keeps the fleet service reachable",
            "クラウド事業者は、フリートサービスを利用可能に保つ",
        ),
        "host",
    ),
];

/// Assumptions: key, name, the claim that rests on it. `GUARDS` leaves out
/// the steps marked `?guard`.
pub(super) const GUARDS: &str = "guards";
pub(super) const ASSUMPTIONS: &[(&str, Text, &str)] = &[
    (
        GUARDS,
        ("The night guards can be trusted", "夜間警備員は信頼できる"),
        "museum-vets-guards",
    ),
    (
        "rota-changes",
        ("The rota changes every week", "シフト表は毎週変わる"),
        "rota-accepted",
    ),
    (
        "host-answers",
        (
            "The cloud host answers an outage within one hour",
            "クラウド事業者は障害に1時間以内に対応する",
        ),
        "host-keeps-service",
    ),
];

/// The condition the steps marked `?touring` need.
pub(super) const TOURING: Text = ("Touring mode", "巡回モード");
pub(super) const TOURING_ABOUT: Text = (
    "Couriers carry Bluetooth keys between museums. Off at the Harbour Museum, where the crown arrives by armoured van.",
    "輸送担当が美術館間の移動にBluetoothキーを携行します。冠が装甲車で届くハーバー美術館ではオフです。",
);

/// Misuse cases: name, story, threats.
pub(super) const MISUSE: &[(Text, Text, &[&str])] = &[
    (
        ("The guest who never orders", "何も注文しない客"),
        (
            "A visitor spends three afternoons in the café. The museum Wi-Fi is free, and it reaches further than the café.",
            "ある来館者が3日続けて午後をカフェで過ごします。美術館のWi-Fiは無料で、カフェより遠くまで届きます。",
        ),
        &["forged-unlock", "cloned-badge"],
    ),
    (
        ("The case from the auction", "オークションのケース"),
        (
            "A retired case is sold without being erased. The buyer has a workshop and plenty of time.",
            "廃棄されたケースが、消去されないまま売られます。買い手には工房と十分な時間があります。",
        ),
        &["copied-keys", "altered-firmware"],
    ),
    (
        ("The helpful guard", "親切な警備員"),
        (
            "Somebody pays the debts of a night guard and asks for a small favour in return.",
            "何者かが夜間警備員の借金を肩代わりし、見返りに小さな頼みごとをします。",
        ),
        &["emergency-key", "silent-alarm"],
    ),
];

/// Detailed requirements: name, components, security requirement, how it is
/// verified, the result, and the verification's name.
pub(super) struct Requirement {
    pub name: Text,
    pub on: &'static [&'static str],
    pub goal: &'static str,
    pub method: &'static str,
    pub result: &'static str,
    pub check: Text,
}

pub(super) const REQUIREMENTS: &[Requirement] = &[
    Requirement {
        name: (
            "The controller shall refuse a command it has seen before",
            "コントローラーは、一度受け取ったコマンドを拒否すること",
        ),
        on: &["controller"],
        goal: "fresh-command",
        method: "penetration-test",
        result: "passed",
        check: (
            "Replay one thousand recorded commands",
            "記録した1,000件のコマンドを再送する",
        ),
    },
    Requirement {
        name: (
            "The security desk shall show a silent case within ten seconds",
            "警備室は、沈黙したケースを10秒以内に表示すること",
        ),
        on: &["gateway", "desk"],
        goal: "silence-is-alarm",
        method: "test",
        result: "passed",
        check: (
            "Pull the cable and the antenna at 3 a.m.",
            "午前3時にケーブルとアンテナを抜く",
        ),
    },
    Requirement {
        name: (
            "The controller shall refuse firmware older than its own",
            "コントローラーは、現在より古いファームウェアを拒否すること",
        ),
        on: &["controller", "updates"],
        goal: "maker-software",
        method: "test",
        result: "failed",
        check: (
            "Install last year's signed image",
            "昨年の署名済みイメージを導入する",
        ),
    },
    Requirement {
        name: (
            "Each case shall get its own key on the production line",
            "各ケースは、生産ラインで固有の鍵を受け取ること",
        ),
        on: &["controller"],
        goal: "one-case-one-key",
        method: "review",
        result: "open",
        check: (
            "Compare the keys of ten cases",
            "10台のケースの鍵を比較する",
        ),
    },
];

/// Glossary: term, meaning.
pub(super) const GLOSSARY: &[(Text, Text)] = &[
    (
        ("Case", "ケース"),
        (
            "A Nocturne One display case with its controller",
            "コントローラーを含むNocturne One展示ケース",
        ),
    ),
    (
        ("Curator", "学芸員"),
        (
            "A museum employee who may open a case",
            "ケースを開けることを許された美術館職員",
        ),
    ),
    (
        ("Opening record", "開閉記録"),
        (
            "The list of who opened which case, and when",
            "誰がいつどのケースを開けたかの一覧",
        ),
    ),
    (
        ("Retired case", "廃棄ケース"),
        (
            "A case that left the fleet and was sold or scrapped",
            "フリートから外れ、売却または廃棄されたケース",
        ),
    ),
    (
        ("Security desk", "警備室"),
        (
            "The room where the night guards watch the alarms",
            "夜間警備員が警報を監視する部屋",
        ),
    ),
];

/// Related documents: title, number, version.
pub(super) const DOCUMENTS: &[(Text, &str, &str)] = &[
    (
        (
            "Nocturne One product description",
            "Nocturne One 製品仕様書",
        ),
        "NC-100",
        "3.1",
    ),
    (
        (
            "Loan agreement for the Comet Crown",
            "「彗星の冠」貸出契約書",
        ),
        "HM-2026-017",
        "1.0",
    ),
    (
        (
            "Regulation (EU) 2024/2847, Annex I",
            "規則 (EU) 2024/2847 附属書I",
        ),
        "2024/2847",
        "2024",
    ),
];
