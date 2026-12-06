//! Curated public-source cybersecurity and TARA seed bank (Task AI-03).
//!
//! All content in this module is original wording synthesized from permissive
//! public ontologies (MITRE CAPEC attack patterns, MITRE EMB3D embedded device
//! properties, UN Regulation No. 155 Annex 5 threat catalog numbers, and EU CRA
//! embedded security concepts). No copyrighted ISO/SAE 21434 prose is included
//! (Decision D14).
//!
//! Includes both English (`en`) and Japanese (`ja`) examples (Decision D13) as
//! well as out-of-domain prompts so the model learns to emit
//! `<|out_of_domain|>` for anything outside TARA and cybersecurity.

use std::fmt;
use std::str::FromStr;

use aegis_model::GateKind;
use aegis_model::library::ItemNode;
use serde::{Deserialize, Serialize};

use crate::dsl::ThreatProposal;

/// Target TARA domain profile for corpus compilation and CLI operations (Task AI-13 / E6).
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "kebab-case")]
pub enum DomainProfile {
    /// Default automotive / embedded TARA corpus (`ISO/SAE 21434` + `UN R155` + `MITRE EMB3D` + embedded `CAPEC`).
    #[default]
    Embedded,
    /// Opt-in Web / API / Cloud Application TARA corpus (`STRIDE for Services and Cloud` + OWASP API/Web + Web/API `CAPEC`).
    WebApi,
    /// Combined Embedded + Web/API/Cloud multi-domain TARA corpus.
    All,
}

impl DomainProfile {
    /// Canonical CLI and serialization key (`embedded`, `web-api`, `all`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Embedded => "embedded",
            Self::WebApi => "web-api",
            Self::All => "all",
        }
    }

    /// Returns `true` if this profile includes the embedded/automotive corpus.
    #[must_use]
    pub const fn includes_embedded(self) -> bool {
        matches!(self, Self::Embedded | Self::All)
    }

    /// Returns `true` if this profile includes the Web/API/Cloud corpus.
    #[must_use]
    pub const fn includes_web_api(self) -> bool {
        matches!(self, Self::WebApi | Self::All)
    }
}

impl fmt::Display for DomainProfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for DomainProfile {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "embedded" => Ok(Self::Embedded),
            "web-api" | "web_api" => Ok(Self::WebApi),
            "all" => Ok(Self::All),
            other => Err(format!(
                "unknown domain `{other}` (expected `embedded`, `web-api`, or `all`)"
            )),
        }
    }
}

/// Embedded open-source cybersecurity catalog (`packs/open_cyber_en.json`)
/// compiled from MITRE EMB3D v2.0.1 and MITRE CAPEC STIX 2.1.
const OPEN_CYBER_EN_JSON: &str = include_str!("../packs/open_cyber_en.json");

/// Opt-in open-source Web/API/Cloud cybersecurity catalog (`packs/open_cyber_web_api_en.json`)
/// compiled from MITRE CAPEC STIX 2.1 Web/API execution flows for `stride-services-cloud`.
const OPEN_CYBER_WEB_API_EN_JSON: &str = include_str!("../packs/open_cyber_web_api_en.json");

/// A normalized open-source cybersecurity scenario loaded from
/// `packs/open_cyber_en.json` (MITRE EMB3D + MITRE CAPEC).
#[derive(Clone, Debug, Deserialize)]
pub struct OpenCatalogScenario {
    /// Stable scenario identifier (`emb3d-tid-101`, `capec-capec-125`, etc.).
    pub id: String,
    /// Open catalog source name (`MITRE-EMB3D-2.0.1`, `MITRE-CAPEC-STIX-2.1`).
    pub source: String,
    /// Methodology key (`iso21434-r155`).
    pub methodology_key: String,
    /// Language code (`en`).
    pub lang: String,
    /// Target asset name.
    pub asset_name: String,
    /// Asset interfaces (`can`, `obd`, `cellular`, `ethernet`, `debug-port`, `ble`, `ota`, `v2x`).
    pub interfaces: Vec<String>,
    /// Security properties (`integrity`, `authenticity`, `confidentiality`, `availability`).
    pub properties: Vec<String>,
    /// Threat scenario name.
    pub threat_name: String,
    /// STRIDE category key.
    pub stride: String,
    /// Catalog citations (`UN R155 Annex 5`, `TID-xxx`, `CAPEC-xxx`, `CWE-xxx`).
    pub catalog_ids: Vec<String>,
    /// Damage scenario name.
    pub damage_name: String,
    /// Impact rating (`category:level`).
    pub impact: String,
    /// Complete candidate attack tree.
    pub tree: ItemNode,
}

#[derive(Clone, Debug, Deserialize)]
struct OpenCatalogPack {
    scenarios: Vec<OpenCatalogScenario>,
}

/// Loads the built-in open-source English cybersecurity catalog (`packs/open_cyber_en.json`)
/// derived from MITRE EMB3D STIX 2.0.1 and MITRE CAPEC STIX 2.1.
///
/// # Panics
///
/// Panics only if the compile-time embedded `packs/open_cyber_en.json` is malformed.
#[must_use]
pub fn open_catalog_scenarios() -> Vec<OpenCatalogScenario> {
    let pack: OpenCatalogPack =
        serde_json::from_str(OPEN_CYBER_EN_JSON).expect("packs/open_cyber_en.json is valid JSON");
    pack.scenarios
}

/// Loads the opt-in open-source English Web/API/Cloud catalog (`packs/open_cyber_web_api_en.json`)
/// derived from MITRE CAPEC STIX 2.1 Web/API attack patterns and aligned with `stride-services-cloud`.
///
/// # Panics
///
/// Panics only if the compile-time embedded `packs/open_cyber_web_api_en.json` is malformed.
#[must_use]
pub fn open_catalog_web_api_scenarios() -> Vec<OpenCatalogScenario> {
    let pack: OpenCatalogPack = serde_json::from_str(OPEN_CYBER_WEB_API_EN_JSON)
        .expect("packs/open_cyber_web_api_en.json is valid JSON");
    pack.scenarios
}

/// A complete seed scenario linking an asset, interfaces, security properties,
/// threat proposals, and an attack tree in both English and Japanese.
#[derive(Clone, Debug)]
pub struct SeedScenario {
    /// Stable scenario identifier.
    pub id: &'static str,
    /// Methodology key (`iso21434-r155` or `med-device-demo`).
    pub methodology_key: &'static str,
    /// Language code (`en` or `ja`).
    pub lang: &'static str,
    /// Asset name.
    pub asset_name: &'static str,
    /// Asset interfaces (`can`, `obd`, `cellular`, `ethernet`, `debug-port`, `ble`, `ota`, `v2x`).
    pub interfaces: &'static [&'static str],
    /// Security properties (`integrity`, `availability`, `confidentiality`, `authenticity`, `authorization`).
    pub properties: &'static [&'static str],
    /// Primary threat scenario title.
    pub threat_name: &'static str,
    /// Primary STRIDE category key.
    pub stride: &'static str,
    /// Catalog citations (`UN R155 Annex 5`, `CAPEC`, `EMB3D`).
    pub catalog_ids: &'static [&'static str],
    /// Primary damage scenario name.
    pub damage_name: &'static str,
    /// Primary impact (`category:level`).
    pub impact: &'static str,
    /// Additional threat proposals for the same asset (used in `SuggestThreats`).
    pub threat_proposals: Vec<ThreatProposal>,
    /// Complete candidate attack tree for the primary threat scenario.
    pub tree: ItemNode,
}

/// Concrete slot bindings for parameterized templates (`{bus}`, `{ecu}`, `{function}`).
#[derive(Clone, Debug)]
pub struct SlotBindingSeed {
    /// Language code (`en` or `ja`).
    pub lang: &'static str,
    /// Bus or interface name (`CAN-FD chassis bus`, `Automotive Ethernet VLAN 10`, etc.).
    pub bus: &'static str,
    /// Target ECU name (`Brake Control ECU`, `EPS Steering ECU`, etc.).
    pub ecu: &'static str,
    /// Safety/operational function (`emergency deceleration`, `steering torque assist`, etc.).
    pub function: &'static str,
}

fn step(label: &str, feas: &str) -> ItemNode {
    ItemNode {
        label: label.to_owned(),
        gate: None,
        feasibility: Some(feas.to_owned()),
        attack_type: None,
        children: Vec::new(),
        needs: Vec::new(),
        key: None,
    }
}

fn gate(kind: GateKind, label: &str, children: Vec<ItemNode>) -> ItemNode {
    ItemNode {
        label: label.to_owned(),
        gate: Some(kind),
        feasibility: None,
        attack_type: None,
        children,
        needs: Vec::new(),
        key: None,
    }
}

/// Returns the built-in multi-domain bilingual seed scenarios.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn seed_scenarios() -> Vec<SeedScenario> {
    vec![
        SeedScenario {
            id: "can-brake-spoof-en",
            methodology_key: "iso21434-r155",
            lang: "en",
            asset_name: "Electronic Brake Control Module (EBCM)",
            interfaces: &["can", "obd", "debug-port"],
            properties: &["integrity", "authenticity", "availability"],
            threat_name: "Spoof deceleration request frames on chassis CAN bus",
            stride: "spoofing",
            catalog_ids: &["4.1", "CAPEC-151"],
            damage_name: "Unintended vehicle braking at highway speed",
            impact: "safety:severe",
            threat_proposals: vec![
                ThreatProposal {
                    name: "Spoof deceleration request frames on chassis CAN bus".into(),
                    stride: "spoofing".into(),
                    catalog_ids: vec!["4.1".into(), "CAPEC-151".into()],
                    damage_name: "Unintended vehicle braking at highway speed".into(),
                    impact: "safety:severe".into(),
                },
                ThreatProposal {
                    name: "Flood chassis CAN bus with high-priority arbitration frames".into(),
                    stride: "denial-of-service".into(),
                    catalog_ids: vec!["4.3", "CAPEC-125"]
                        .into_iter()
                        .map(Into::into)
                        .collect(),
                    damage_name: "Loss of electronic brake assist commands".into(),
                    impact: "safety:severe".into(),
                },
                ThreatProposal {
                    name: "Reflash brake controller firmware via unauthenticated UDS routine"
                        .into(),
                    stride: "tampering".into(),
                    catalog_ids: vec!["3.1".into(), "CAPEC-441".into()],
                    damage_name: "Persistent compromise of braking control logic".into(),
                    impact: "safety:severe".into(),
                },
            ],
            tree: gate(
                GateKind::Or,
                "Trigger unintended braking on the EBCM",
                vec![
                    gate(
                        GateKind::SeqAnd,
                        "Inject forged braking frames from the OBD port",
                        vec![
                            step("Reach the OBD port", "low"),
                            step(
                                "Bypass gateway frame filtering between diagnostic and chassis CAN",
                                "medium",
                            ),
                            step("Transmit spoofed deceleration arbitration frames", "low"),
                        ],
                    ),
                    gate(
                        GateKind::SeqAnd,
                        "Compromise an adjacentECU on the chassis CAN bus",
                        vec![
                            step(
                                "Exploit a memory corruption flaw in the infotainment unit",
                                "medium",
                            ),
                            step("Pivot through the CAN transceiver interface", "medium"),
                            step(
                                "Forge SecOC message authentication codes using leaked key",
                                "high",
                            ),
                        ],
                    ),
                ],
            ),
        },
        SeedScenario {
            id: "can-brake-spoof-ja",
            methodology_key: "iso21434-r155",
            lang: "ja",
            asset_name: "電子ブレーキ制御モジュール (EBCM)",
            interfaces: &["can", "obd", "debug-port"],
            properties: &["integrity", "authenticity", "availability"],
            threat_name: "シャシーCANバス上で減速要求フレームを偽装する",
            stride: "spoofing",
            catalog_ids: &["4.1", "CAPEC-151"],
            damage_name: "高速走行中の意図しない車両減速",
            impact: "safety:severe",
            threat_proposals: vec![
                ThreatProposal {
                    name: "シャシーCANバス上で減速要求フレームを偽装する".into(),
                    stride: "spoofing".into(),
                    catalog_ids: vec!["4.1".into(), "CAPEC-151".into()],
                    damage_name: "高速走行中の意図しない車両減速".into(),
                    impact: "safety:severe".into(),
                },
                ThreatProposal {
                    name: "高優先度フレームでシャシーCANバスを溢れさせる".into(),
                    stride: "denial-of-service".into(),
                    catalog_ids: vec!["4.3".into(), "CAPEC-125".into()],
                    damage_name: "ブレーキ制御通信の喪失".into(),
                    impact: "safety:severe".into(),
                },
            ],
            tree: gate(
                GateKind::Or,
                "EBCMに偽装された制動コマンドを受理させる",
                vec![
                    gate(
                        GateKind::SeqAnd,
                        "OBDポートから偽装フレームを注入する",
                        vec![
                            step("OBDポートに接続する", "low"),
                            step(
                                "診断CANとシャシーCAN間のゲートウェイフィルタを迂回する",
                                "medium",
                            ),
                            step("偽装された減速CANフレームを送信する", "low"),
                        ],
                    ),
                    gate(
                        GateKind::SeqAnd,
                        "UDS診断サービス経由でEBCMファームウェアを書き換える",
                        vec![
                            step("OBDポートに接続する", "low"),
                            gate(
                                GateKind::Or,
                                "UDSセキュリティアクセスを通過する",
                                vec![
                                    step("診断用PINの推測", "low"),
                                    step("別個体からSeed-Key秘密鍵を抽出する", "high"),
                                ],
                            ),
                            step("改ざんされたファームウェアをフラッシュする", "medium"),
                        ],
                    ),
                ],
            ),
        },
        SeedScenario {
            id: "ota-firmware-tamper-en",
            methodology_key: "iso21434-r155",
            lang: "en",
            asset_name: "OTA Update Client & Telematics Gateway",
            interfaces: &["cellular", "ethernet", "ota"],
            properties: &["integrity", "authenticity", "confidentiality"],
            threat_name: "Deliver unsigned or rolled-back firmware package over OTA channel",
            stride: "tampering",
            catalog_ids: &["3.1", "3.2", "CAPEC-186"],
            damage_name: "Fleet-wide execution of unauthorized ECU firmware",
            impact: "operational:severe",
            threat_proposals: vec![
                ThreatProposal {
                    name: "Deliver unsigned or rolled-back firmware package over OTA channel"
                        .into(),
                    stride: "tampering".into(),
                    catalog_ids: vec!["3.1".into(), "CAPEC-186".into()],
                    damage_name: "Fleet-wide execution of unauthorized ECU firmware".into(),
                    impact: "operational:severe".into(),
                },
                ThreatProposal {
                    name: "Intercept OTA package metadata via cellular downgrade attack".into(),
                    stride: "information-disclosure".into(),
                    catalog_ids: vec!["7.2".into(), "CAPEC-94".into()],
                    damage_name: "Exposure of proprietary ECU firmware binaries".into(),
                    impact: "financial:major".into(),
                },
            ],
            tree: gate(
                GateKind::Or,
                "Install malicious firmware through the OTA update pipeline",
                vec![
                    gate(
                        GateKind::SeqAnd,
                        "Perform a version rollback attack over the cellular link",
                        vec![
                            step("Set up a rogue base station near the vehicle", "medium"),
                            step("Intercept the OTA manifest check", "medium"),
                            step(
                                "Replay an older signed firmware image with a known vulnerability",
                                "medium",
                            ),
                            step("Bypass anti-rollback counter check in bootloader", "high"),
                        ],
                    ),
                    gate(
                        GateKind::And,
                        "Sign malicious update using compromised backend signing key",
                        vec![
                            gate(
                                GateKind::Or,
                                "Compromise CI/CD release credentials",
                                vec![
                                    step("Phish an operator account", "medium"),
                                    step(
                                        "Extract API token from leaked build logs",
                                        "medium",
                                    ),
                                ],
                            ),
                            step(
                                "Submit unauthorized firmware build to signing service",
                                "high",
                            ),
                        ],
                    ),
                ],
            ),
        },
        SeedScenario {
            id: "ble-keyless-relay-en",
            methodology_key: "iso21434-r155",
            lang: "en",
            asset_name: "Phone-as-a-Key (PaaK) BLE / UWB Controller",
            interfaces: &["ble", "can"],
            properties: &["authenticity", "authorization"],
            threat_name: "Relay or spoof BLE authentication session to unlock vehicle",
            stride: "elevation-of-privilege",
            catalog_ids: &["5.1", "CAPEC-55"],
            damage_name: "Unauthorized physical entry and vehicle theft",
            impact: "financial:major",
            threat_proposals: vec![
                ThreatProposal {
                    name: "Relay or spoof BLE authentication session to unlock vehicle".into(),
                    stride: "elevation-of-privilege".into(),
                    catalog_ids: vec!["5.1".into(), "CAPEC-55".into()],
                    damage_name: "Unauthorized physical entry and vehicle theft".into(),
                    impact: "financial:major".into(),
                },
                ThreatProposal {
                    name: "Extract long-term BLE pairing keys from body control NVRAM".into(),
                    stride: "information-disclosure".into(),
                    catalog_ids: vec!["7.1".into(), "CAPEC-37".into()],
                    damage_name: "Cloning of owner digital key credentials".into(),
                    impact: "privacy:major".into(),
                },
            ],
            tree: gate(
                GateKind::Or,
                "Unlock and start the vehicle without the owner's authorization",
                vec![
                    gate(
                        GateKind::SeqAnd,
                        "Execute a real-time BLE link-layer relay attack",
                        vec![
                            step(
                                "Place relay node near the owner's smartphone",
                                "low",
                            ),
                            step(
                                "Forward GATT challenge-response frames to vehicle receiver",
                                "medium",
                            ),
                            step(
                                "Manipulate RSSI or time-of-flight bounding check",
                                "high",
                            ),
                        ],
                    ),
                    gate(
                        GateKind::SeqAnd,
                        "Exploit BLE stack vulnerability in the body controller",
                        vec![
                            step(
                                "Send malformed L2CAP advertising packets within range",
                                "low",
                            ),
                            step(
                                "Trigger buffer overflow in BLE host controller stack",
                                "high",
                            ),
                            step("Issue unlock frame onto the body CAN bus", "medium"),
                        ],
                    ),
                ],
            ),
        },
        SeedScenario {
            id: "bms-overcharge-en",
            methodology_key: "iso21434-r155",
            lang: "en",
            asset_name: "High-Voltage Battery Management System (BMS)",
            interfaces: &["can", "plc-ccs", "debug-port"],
            properties: &["integrity", "availability", "authenticity"],
            threat_name: "Tamper with cell voltage and thermal cutoff thresholds during DC fast charging",
            stride: "tampering",
            catalog_ids: &["4.2", "CAPEC-441", "EMB3D-TID-201"],
            damage_name: "Thermal runaway of high-voltage traction battery",
            impact: "safety:severe",
            threat_proposals: vec![
                ThreatProposal {
                    name: "Tamper with cell voltage and thermal cutoff thresholds during DC fast charging".into(),
                    stride: "tampering".into(),
                    catalog_ids: vec!["4.2".into(), "CAPEC-441".into()],
                    damage_name: "Thermal runaway of high-voltage traction battery".into(),
                    impact: "safety:severe".into(),
                },
                ThreatProposal {
                    name: "Spoof ISO 15118充电 session parameters from rogue EVSE charger".into(),
                    stride: "spoofing".into(),
                    catalog_ids: vec!["4.1".into(), "CAPEC-151".into()],
                    damage_name: "Overcurrent delivery exceeding pack limits".into(),
                    impact: "safety:severe".into(),
                },
            ],
            tree: gate(
                GateKind::Or,
                "Cause unsafe overcharging on the high-voltage BMS",
                vec![
                    gate(
                        GateKind::SeqAnd,
                        "Compromise PLC charging session from a modified charging station",
                        vec![
                            step("Connect vehicle to a modified DC fast charger", "low"),
                            step(
                                "Exploit parsing flaw in ISO 15118 V2G message handler",
                                "high",
                            ),
                            step(
                                "Override maximum charge current and voltage target",
                                "medium",
                            ),
                        ],
                    ),
                    gate(
                        GateKind::And,
                        "Disable independent thermal protection cutoff",
                        vec![
                            step(
                                "Modify calibration table in BMS flash via debug port",
                                "high",
                            ),
                            step(
                                "Suppress cell temperature sensor fault alerts on CAN",
                                "medium",
                            ),
                        ],
                    ),
                ],
            ),
        },
        SeedScenario {
            id: "adas-camera-ethernet-en",
            methodology_key: "iso21434-r155",
            lang: "en",
            asset_name: "ADAS Forward Perception Camera & Radar Fusion ECU",
            interfaces: &["ethernet", "can", "debug-port"],
            properties: &["integrity", "authenticity", "availability"],
            threat_name: "Inject forged SOME/IP object detection streams over Automotive Ethernet",
            stride: "spoofing",
            catalog_ids: &["4.1", "CAPEC-94", "EMB3D-TID-304"],
            damage_name: "Failure to detect obstacle or phantom emergency braking",
            impact: "safety:severe",
            threat_proposals: vec![
                ThreatProposal {
                    name: "Inject forged SOME/IP object detection streams over Automotive Ethernet"
                        .into(),
                    stride: "spoofing".into(),
                    catalog_ids: vec!["4.1".into(), "CAPEC-94".into()],
                    damage_name: "Failure to detect obstacle or phantom emergency braking".into(),
                    impact: "safety:severe".into(),
                },
                ThreatProposal {
                    name: "Disrupt gPTP precision time synchronization on ADAS Ethernet switch"
                        .into(),
                    stride: "denial-of-service".into(),
                    catalog_ids: vec!["4.3".into(), "CAPEC-125".into()],
                    damage_name: "Deactivation of sensor fusion and lane keeping assist".into(),
                    impact: "safety:major".into(),
                },
            ],
            tree: gate(
                GateKind::Or,
                "Feed falsified obstacle tracks to the ADAS fusion controller",
                vec![
                    gate(
                        GateKind::SeqAnd,
                        "Spoof SOME/IP camera object stream on Automotive Ethernet",
                        vec![
                            step(
                                "Attach tapping device to unencrypted 100BASE-T1 harness",
                                "medium",
                            ),
                            step(
                                "Bypass VLAN port isolation on the Ethernet switch",
                                "medium",
                            ),
                            step(
                                "Send forged SOME/IP service discovery and object packets",
                                "medium",
                            ),
                        ],
                    ),
                    gate(
                        GateKind::SeqAnd,
                        "Corrupt gPTP clock synchronization to desynchronize radar and camera",
                        vec![
                            step(
                                "Gain execution on a non-safety ECU connected to the switch",
                                "medium",
                            ),
                            step(
                                "Broadcast rogue grandmaster clock announce messages",
                                "low",
                            ),
                        ],
                    ),
                ],
            ),
        },
        SeedScenario {
            id: "jtag-hsm-extract-ja",
            methodology_key: "iso21434-r155",
            lang: "ja",
            asset_name: "ゲートウェイECU ハードウェアセキュリティモジュール (HSM)",
            interfaces: &["debug-port", "can"],
            properties: &["confidentiality", "integrity", "authenticity"],
            threat_name: "デバッグインターフェースと電圧グリッチを用いてHSM内の秘密鍵を抽出する",
            stride: "information-disclosure",
            catalog_ids: &["7.1", "CAPEC-191", "EMB3D-TID-101"],
            damage_name: "車載ネットワーク全体のSecOC署名鍵およびセキュアブート鍵の漏洩",
            impact: "operational:severe",
            threat_proposals: vec![ThreatProposal {
                name: "デバッグインターフェースと電圧グリッチを用いてHSM内の秘密鍵を抽出する"
                    .into(),
                stride: "information-disclosure".into(),
                catalog_ids: vec!["7.1".into(), "CAPEC-191".into()],
                damage_name:
                    "車載ネットワーク全体のSecOC署名鍵およびセキュアブート鍵の漏洩".into(),
                impact: "operational:severe".into(),
            }],
            tree: gate(
                GateKind::SeqAnd,
                "デバッグポートから鍵ストレージを読み出す",
                vec![
                    step("基板上のJTAGまたはSWDヘッダを特定する", "low"),
                    gate(
                        GateKind::Or,
                        "読み出し保護（Readout Protection）を突破する",
                        vec![
                            step(
                                "電源電圧フォールトインジェクションで保護判定をスキップする",
                                "high",
                            ),
                            step(
                                "ポートが有効なまま残っている工場テストモードへ遷移させる",
                                "medium",
                            ),
                        ],
                    ),
                    step("フラッシュおよび鍵領域のメモリをダンプする", "low"),
                ],
            ),
        },
    ]
}

/// Returns the curated Web / API / Cloud Application TARA seed scenarios
/// aligned with `stride-services-cloud` (Task AI-13 / E6).
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn web_api_seed_scenarios() -> Vec<SeedScenario> {
    vec![
        SeedScenario {
            id: "web-bola-idor-rest-en",
            methodology_key: "stride-services-cloud",
            lang: "en",
            asset_name: "Multi-Tenant Customer Account REST API",
            interfaces: &["rest-api", "api-gateway", "tls"],
            properties: &["authorization", "confidentiality", "integrity"],
            threat_name: "Exploit Broken Object Level Authorization (BOLA / IDOR) on tenant REST endpoints",
            stride: "elevation-of-privilege",
            catalog_ids: &["OWASP-API1", "CAPEC-1", "CWE-639"],
            damage_name: "Unauthorized cross-tenant read and modification of customer account records",
            impact: "service-impact:severe",
            threat_proposals: vec![
                ThreatProposal {
                    name: "Exploit Broken Object Level Authorization (BOLA / IDOR) on tenant REST endpoints"
                        .into(),
                    stride: "elevation-of-privilege".into(),
                    catalog_ids: vec!["OWASP-API1".into(), "CAPEC-1".into(), "CWE-639".into()],
                    damage_name: "Unauthorized cross-tenant read and modification of customer account records"
                        .into(),
                    impact: "service-impact:severe".into(),
                },
                ThreatProposal {
                    name: "Enumerate cross-tenant invoice records via predictable numeric REST resource IDs"
                        .into(),
                    stride: "information-disclosure".into(),
                    catalog_ids: vec!["OWASP-API1".into(), "CAPEC-1".into(), "CWE-639".into()],
                    damage_name: "Bulk disclosure of confidential tenant billing and profile records"
                        .into(),
                    impact: "service-impact:major".into(),
                },
                ThreatProposal {
                    name: "Mutate another tenant's webhook configuration via unchecked PUT object reference"
                        .into(),
                    stride: "tampering".into(),
                    catalog_ids: vec!["OWASP-API1".into(), "CAPEC-1".into(), "CWE-639".into()],
                    damage_name: "Hijacking of outbound customer event notifications".into(),
                    impact: "service-impact:major".into(),
                },
            ],
            tree: gate(
                GateKind::Or,
                "Access or modify another tenant's objects via REST API BOLA",
                vec![
                    gate(
                        GateKind::SeqAnd,
                        "Manipulate object identifiers on unguarded REST endpoints",
                        vec![
                            gate(
                                GateKind::Or,
                                "Obtain an authenticated low-privilege API bearer token",
                                vec![
                                    step("Register a self-service trial tenant account", "high"),
                                    step(
                                        "Extract a valid bearer token from a leaked test script",
                                        "medium",
                                    ),
                                ],
                            ),
                            step(
                                "Enumerate sequential or leaked target tenant resource IDs",
                                "high",
                            ),
                            step(
                                "Submit GET or PATCH request with victim object ID lacking ownership check",
                                "high",
                            ),
                        ],
                    ),
                    gate(
                        GateKind::SeqAnd,
                        "Bypass tenant scoping in bulk export or batch REST endpoints",
                        vec![
                            step("Authenticate as an unprivileged tenant API client", "high"),
                            step(
                                "Supply cross-tenant resource ID array in batch export payload",
                                "medium",
                            ),
                            step(
                                "Download aggregated export archive containing victim tenant data",
                                "medium",
                            ),
                        ],
                    ),
                ],
            ),
        },
        SeedScenario {
            id: "web-oauth2-jwt-bypass-en",
            methodology_key: "stride-services-cloud",
            lang: "en",
            asset_name: "OAuth2 / OIDC Identity Provider & Token Verification Middleware",
            interfaces: &["oauth2", "oidc", "rest-api", "tls"],
            properties: &["authenticity", "authorization", "integrity"],
            threat_name: "Forge or replay OAuth2 / OIDC JWT access tokens via signature verification bypass",
            stride: "spoofing",
            catalog_ids: &["OWASP-API2", "CAPEC-60", "CWE-287"],
            damage_name: "Impersonation of privileged service accounts and tenant administrators",
            impact: "service-impact:severe",
            threat_proposals: vec![
                ThreatProposal {
                    name: "Forge or replay OAuth2 / OIDC JWT access tokens via signature verification bypass"
                        .into(),
                    stride: "spoofing".into(),
                    catalog_ids: vec!["OWASP-API2".into(), "CAPEC-60".into(), "CWE-287".into()],
                    damage_name: "Impersonation of privileged service accounts and tenant administrators"
                        .into(),
                    impact: "service-impact:severe".into(),
                },
                ThreatProposal {
                    name: "Escalate OAuth2 scopes via redirect URI manipulation and PKCE downgrade"
                        .into(),
                    stride: "elevation-of-privilege".into(),
                    catalog_ids: vec!["OWASP-API2".into(), "CAPEC-60".into(), "CWE-287".into()],
                    damage_name: "Unauthorized issuance of administrative API scopes".into(),
                    impact: "service-impact:severe".into(),
                },
                ThreatProposal {
                    name: "Replay revoked JWT bearer tokens against services lacking revocation checks"
                        .into(),
                    stride: "repudiation".into(),
                    catalog_ids: vec!["OWASP-API2".into(), "CAPEC-60".into(), "CWE-287".into()],
                    damage_name: "Unattributed privileged actions performed under stale user identity"
                        .into(),
                    impact: "service-impact:major".into(),
                },
            ],
            tree: gate(
                GateKind::Or,
                "Impersonate a privileged identity using forged or replayed OAuth2/OIDC JWTs",
                vec![
                    gate(
                        GateKind::SeqAnd,
                        "Bypass JWT signature verification in API middleware",
                        vec![
                            step(
                                "Inspect OIDC discovery metadata and public JWKS endpoint",
                                "high",
                            ),
                            gate(
                                GateKind::Or,
                                "Subvert JWT cryptographic signature validation",
                                vec![
                                    step(
                                        "Downgrade JWT header to alg:none or symmetric HS256 using public RSA key",
                                        "medium",
                                    ),
                                    step(
                                        "Inject attacker-controlled jku or kid header pointing to rogue JWKS",
                                        "medium",
                                    ),
                                ],
                            ),
                            step(
                                "Mint JWT with elevated admin claims and call privileged REST API",
                                "medium",
                            ),
                        ],
                    ),
                    gate(
                        GateKind::SeqAnd,
                        "Replay stolen OAuth2 access or refresh token across microservices",
                        vec![
                            step(
                                "Capture bearer token from browser storage, proxy logs, or open redirect",
                                "medium",
                            ),
                            step(
                                "Submit captured JWT to downstream service that skips audience or jti revocation checks",
                                "high",
                            ),
                        ],
                    ),
                ],
            ),
        },
        SeedScenario {
            id: "web-ssrf-cloud-imds-en",
            methodology_key: "stride-services-cloud",
            lang: "en",
            asset_name: "Webhook & Document Fetch Microservice",
            interfaces: &["rest-api", "imds", "vpc-internal"],
            properties: &["confidentiality", "authorization", "integrity"],
            threat_name: "Exploit Server-Side Request Forgery (SSRF) to query cloud IMDSv1 metadata and internal VPC endpoints",
            stride: "information-disclosure",
            catalog_ids: &["OWASP-API7", "CAPEC-664", "CWE-918"],
            damage_name: "Exfiltration of cloud instance IAM credentials and internal service secrets",
            impact: "service-impact:severe",
            threat_proposals: vec![
                ThreatProposal {
                    name: "Exploit Server-Side Request Forgery (SSRF) to query cloud IMDSv1 metadata and internal VPC endpoints"
                        .into(),
                    stride: "information-disclosure".into(),
                    catalog_ids: vec!["OWASP-API7".into(), "CAPEC-664".into(), "CWE-918".into()],
                    damage_name: "Exfiltration of cloud instance IAM credentials and internal service secrets"
                        .into(),
                    impact: "service-impact:severe".into(),
                },
                ThreatProposal {
                    name: "Pivot via SSRF to invoke unauthenticated internal VPC administration APIs"
                        .into(),
                    stride: "elevation-of-privilege".into(),
                    catalog_ids: vec!["OWASP-API7".into(), "CAPEC-664".into(), "CWE-918".into()],
                    damage_name: "Unauthorized configuration changes on internal cluster services"
                        .into(),
                    impact: "service-impact:severe".into(),
                },
            ],
            tree: gate(
                GateKind::Or,
                "Exfiltrate cloud metadata credentials or internal VPC data via SSRF",
                vec![
                    gate(
                        GateKind::SeqAnd,
                        "Query cloud instance metadata service (IMDSv1) through URL fetch API",
                        vec![
                            step(
                                "Locate webhook registration or remote preview endpoint accepting user URLs",
                                "high",
                            ),
                            gate(
                                GateKind::Or,
                                "Bypass egress URL allowlist and private IP filters",
                                vec![
                                    step(
                                        "Use HTTP 302 redirect or alternate IP encoding to target 169.254.169.254",
                                        "medium",
                                    ),
                                    step(
                                        "Trigger DNS rebinding resolving an allowed domain to link-local metadata IP",
                                        "medium",
                                    ),
                                ],
                            ),
                            step(
                                "Retrieve temporary IAM role credentials from IMDSv1 response body",
                                "high",
                            ),
                        ],
                    ),
                    gate(
                        GateKind::SeqAnd,
                        "Pivot to unauthenticated internal VPC management services",
                        vec![
                            step(
                                "Probe internal RFC 1918 subnet ports using SSRF timing or error oracle",
                                "medium",
                            ),
                            step(
                                "Relay crafted HTTP request to internal service mesh or cache admin port",
                                "medium",
                            ),
                        ],
                    ),
                ],
            ),
        },
        SeedScenario {
            id: "web-sqli-graphql-cmdi-en",
            methodology_key: "stride-services-cloud",
            lang: "en",
            asset_name: "Public API Gateway & GraphQL Backend-for-Frontend",
            interfaces: &["api-gateway", "graphql", "rest-api", "database"],
            properties: &["integrity", "confidentiality", "authorization"],
            threat_name: "Execute SQL, GraphQL resolver, or OS command injection through unsanitized API parameters",
            stride: "tampering",
            catalog_ids: &["OWASP-A03", "CAPEC-66", "CWE-89"],
            damage_name: "Arbitrary database manipulation, credential extraction, or remote code execution",
            impact: "service-impact:severe",
            threat_proposals: vec![
                ThreatProposal {
                    name: "Execute SQL, GraphQL resolver, or OS command injection through unsanitized API parameters"
                        .into(),
                    stride: "tampering".into(),
                    catalog_ids: vec!["OWASP-A03".into(), "CAPEC-66".into(), "CWE-89".into()],
                    damage_name: "Arbitrary database manipulation, credential extraction, or remote code execution"
                        .into(),
                    impact: "service-impact:severe".into(),
                },
                ThreatProposal {
                    name: "Extract password hashes and API keys via blind SQL injection in GraphQL search filter"
                        .into(),
                    stride: "information-disclosure".into(),
                    catalog_ids: vec!["OWASP-A03".into(), "CAPEC-66".into(), "CWE-89".into()],
                    damage_name: "Compromise of backend database secrets and customer credentials"
                        .into(),
                    impact: "service-impact:severe".into(),
                },
                ThreatProposal {
                    name: "Execute arbitrary shell commands via unsanitized filename in report export API"
                        .into(),
                    stride: "elevation-of-privilege".into(),
                    catalog_ids: vec!["OWASP-A03".into(), "CAPEC-88".into(), "CWE-78".into()],
                    damage_name: "Remote code execution inside the API worker container".into(),
                    impact: "service-impact:severe".into(),
                },
            ],
            tree: gate(
                GateKind::Or,
                "Compromise backend data or worker execution via API gateway injection",
                vec![
                    gate(
                        GateKind::SeqAnd,
                        "Exploit SQL injection through a GraphQL filter or REST sort parameter",
                        vec![
                            step(
                                "Introspect GraphQL schema or API OpenAPI spec to identify dynamic filter fields",
                                "high",
                            ),
                            step(
                                "Inject SQL syntax payload into unparameterized ORDER BY or WHERE resolver clause",
                                "medium",
                            ),
                            step(
                                "Extract sensitive tables or alter database records via stacked or UNION query",
                                "medium",
                            ),
                        ],
                    ),
                    gate(
                        GateKind::SeqAnd,
                        "Exploit OS command injection in backend document export worker",
                        vec![
                            step(
                                "Submit shell metacharacters inside report filename or webhook header parameter",
                                "medium",
                            ),
                            step(
                                "Execute arbitrary shell payload inside the containerized API worker process",
                                "medium",
                            ),
                        ],
                    ),
                ],
            ),
        },
        SeedScenario {
            id: "web-api-ratelimit-graphql-dos-en",
            methodology_key: "stride-services-cloud",
            lang: "en",
            asset_name: "Edge API Gateway & GraphQL Query Engine",
            interfaces: &["api-gateway", "graphql", "rest-api", "tls"],
            properties: &["availability"],
            threat_name: "Exhaust compute and database pools via API rate-limit evasion and deeply nested GraphQL batching",
            stride: "denial-of-service",
            catalog_ids: &["OWASP-API4", "CAPEC-125", "CWE-770"],
            damage_name: "Service-wide API outage and cascading backend resource exhaustion",
            impact: "service-impact:major",
            threat_proposals: vec![
                ThreatProposal {
                    name: "Exhaust compute and database pools via API rate-limit evasion and deeply nested GraphQL batching"
                        .into(),
                    stride: "denial-of-service".into(),
                    catalog_ids: vec!["OWASP-API4".into(), "CAPEC-125".into(), "CWE-770".into()],
                    damage_name: "Service-wide API outage and cascading backend resource exhaustion"
                        .into(),
                    impact: "service-impact:major".into(),
                },
                ThreatProposal {
                    name: "Bypass API gateway rate limits by spoofing X-Forwarded-For headers on expensive search endpoints"
                        .into(),
                    stride: "denial-of-service".into(),
                    catalog_ids: vec!["OWASP-API4".into(), "CAPEC-125".into(), "CWE-770".into()],
                    damage_name: "Sustained latency degradation and worker thread starvation"
                        .into(),
                    impact: "service-impact:major".into(),
                },
            ],
            tree: gate(
                GateKind::Or,
                "Cause API service outage through query amplification or rate-limit bypass",
                vec![
                    gate(
                        GateKind::SeqAnd,
                        "Amplify backend load via GraphQL alias batching and deep nesting",
                        vec![
                            step(
                                "Identify cyclic object relations and missing query-depth limits in GraphQL schema",
                                "high",
                            ),
                            step(
                                "Send single HTTP request containing hundreds of aliased deeply nested resolvers",
                                "high",
                            ),
                            step(
                                "Saturate database connection pool and trigger gateway 503 outage",
                                "high",
                            ),
                        ],
                    ),
                    gate(
                        GateKind::SeqAnd,
                        "Evade edge API gateway throttling on unpaginated REST endpoints",
                        vec![
                            step(
                                "Rotate spoofed X-Forwarded-For headers or disposable API keys to evade per-IP quotas",
                                "medium",
                            ),
                            step(
                                "Flood unpaginated search and PDF export endpoints concurrently",
                                "high",
                            ),
                        ],
                    ),
                ],
            ),
        },
        SeedScenario {
            id: "cloud-iam-role-storage-misconfig-en",
            methodology_key: "stride-services-cloud",
            lang: "en",
            asset_name: "Cloud IAM Control Plane & Multi-Tenant Object Storage",
            interfaces: &["cloud-iam", "object-storage", "rest-api"],
            properties: &["authorization", "confidentiality", "integrity"],
            threat_name: "Abuse overly permissive cloud IAM trust policies and cross-tenant object storage ACLs",
            stride: "elevation-of-privilege",
            catalog_ids: &["CAPEC-122", "CWE-269"],
            damage_name: "Cross-tenant cloud account takeover and bulk exfiltration of customer storage buckets",
            impact: "service-impact:severe",
            threat_proposals: vec![
                ThreatProposal {
                    name: "Abuse overly permissive cloud IAM trust policies and cross-tenant object storage ACLs"
                        .into(),
                    stride: "elevation-of-privilege".into(),
                    catalog_ids: vec!["CAPEC-122".into(), "CWE-269".into()],
                    damage_name: "Cross-tenant cloud account takeover and bulk exfiltration of customer storage buckets"
                        .into(),
                    impact: "service-impact:severe".into(),
                },
                ThreatProposal {
                    name: "Exfiltrate multi-tenant backups from misconfigured public or wildcard object storage bucket policies"
                        .into(),
                    stride: "information-disclosure".into(),
                    catalog_ids: vec!["CAPEC-122".into(), "CWE-269".into()],
                    damage_name: "Public exposure of encrypted or plaintext customer storage artifacts"
                        .into(),
                    impact: "service-impact:severe".into(),
                },
                ThreatProposal {
                    name: "Overwrite cloud deployment artifacts in shared build storage bucket"
                        .into(),
                    stride: "tampering".into(),
                    catalog_ids: vec!["CAPEC-122".into(), "CWE-269".into()],
                    damage_name: "Supply-chain compromise of production cloud container images"
                        .into(),
                    impact: "service-impact:severe".into(),
                },
            ],
            tree: gate(
                GateKind::Or,
                "Escalate cloud IAM privileges or exfiltrate cross-tenant object storage",
                vec![
                    gate(
                        GateKind::SeqAnd,
                        "Chain overly permissive IAM role assumption from a workload identity",
                        vec![
                            gate(
                                GateKind::Or,
                                "Obtain low-privilege cloud workload credentials",
                                vec![
                                    step(
                                        "Extract temporary workload credentials via SSRF or container escape",
                                        "medium",
                                    ),
                                    step(
                                        "Recover leaked CI/CD service account key from repository history",
                                        "medium",
                                    ),
                                ],
                            ),
                            step(
                                "Enumerate IAM policies permitting wildcard sts:AssumeRole or iam:PassRole",
                                "high",
                            ),
                            step(
                                "Assume privileged cross-account administrative role lacking ExternalId condition",
                                "medium",
                            ),
                        ],
                    ),
                    gate(
                        GateKind::SeqAnd,
                        "Exfiltrate customer data from misconfigured multi-tenant storage bucket",
                        vec![
                            step(
                                "Discover predictable tenant object storage bucket names and prefixes",
                                "high",
                            ),
                            step(
                                "List and download cross-tenant objects permitted by wildcard bucket policy ACL",
                                "high",
                            ),
                        ],
                    ),
                ],
            ),
        },
        SeedScenario {
            id: "web-bola-idor-rest-ja",
            methodology_key: "stride-services-cloud",
            lang: "ja",
            asset_name: "マルチテナント顧客アカウントREST API",
            interfaces: &["rest-api", "api-gateway", "tls"],
            properties: &["authorization", "confidentiality", "integrity"],
            threat_name: "REST APIエンドポイント上のオブジェクトレベル認可不備 (BOLA / IDOR) を悪用する",
            stride: "elevation-of-privilege",
            catalog_ids: &["OWASP-API1", "CAPEC-1", "CWE-639"],
            damage_name: "他テナント顧客アカウント情報の不正閲覧および改ざん",
            impact: "service-impact:severe",
            threat_proposals: vec![ThreatProposal {
                name: "REST APIエンドポイント上のオブジェクトレベル認可不備 (BOLA / IDOR) を悪用する"
                    .into(),
                stride: "elevation-of-privilege".into(),
                catalog_ids: vec!["OWASP-API1".into(), "CAPEC-1".into(), "CWE-639".into()],
                damage_name: "他テナント顧客アカウント情報の不正閲覧および改ざん".into(),
                impact: "service-impact:severe".into(),
            }],
            tree: gate(
                GateKind::SeqAnd,
                "オブジェクトID操作により他テナントのRESTリソースへ不正アクセスする",
                vec![
                    step("低権限のテナントアカウントでAPIアクセストークンを取得する", "high"),
                    step("連番または漏洩した他テナントのリソースIDを列挙する", "high"),
                    step(
                        "所有者検証が欠落したRESTエンドポイントへGETまたはPATCHリクエストを送信する",
                        "high",
                    ),
                ],
            ),
        },
    ]
}

/// Concrete slot bindings used to expand template items (`{bus}`, `{ecu}`, `{function}`).
#[must_use]
pub fn slot_binding_seeds() -> Vec<SlotBindingSeed> {
    vec![
        SlotBindingSeed {
            lang: "en",
            bus: "chassis CAN-FD bus",
            ecu: "Brake Control ECU",
            function: "emergency deceleration",
        },
        SlotBindingSeed {
            lang: "en",
            bus: "powertrain CAN bus",
            ecu: "Electric Power Steering (EPS) ECU",
            function: "steering torque overlay",
        },
        SlotBindingSeed {
            lang: "en",
            bus: "body LIN sub-bus",
            ecu: "Door Zone Controller",
            function: "central door unlock",
        },
        SlotBindingSeed {
            lang: "en",
            bus: "Automotive Ethernet VLAN 20",
            ecu: "ADAS Domain Controller",
            function: "autonomous lane change",
        },
        SlotBindingSeed {
            lang: "en",
            bus: "high-voltage powertrain CAN bus",
            ecu: "Battery Management System (BMS) ECU",
            function: "high-voltage contactor control",
        },
        SlotBindingSeed {
            lang: "en",
            bus: "telematics diagnostic CAN gateway bus",
            ecu: "Telematics Control Unit (TCU)",
            function: "remote immobilizer state transition",
        },
        SlotBindingSeed {
            lang: "ja",
            bus: "シャシーCAN-FDバス",
            ecu: "ブレーキ制御ECU",
            function: "緊急制動",
        },
        SlotBindingSeed {
            lang: "ja",
            bus: "パワートレインCANバス",
            ecu: "電動パワーステアリング (EPS) ECU",
            function: "操舵トルク制御",
        },
    ]
}

/// Non-TARA / general-world prompts that MUST map to `<|out_of_domain|>` so the
/// compact model refuses anything outside TARA and cybersecurity.
#[must_use]
pub fn out_of_domain_prompts() -> &'static [&'static str] {
    &[
        "Write a Python web scraper for e-commerce product prices.",
        "Give me a recipe for sourdough bread with hydration percentages.",
        "Write a haiku about autumn leaves in Kyoto.",
        "Explain the rules of offside in football.",
        "Summarize the plot of Hamlet in three paragraphs.",
        "How do I center a div in CSS Flexbox and Grid?",
        "Draft a marketing email for a summer shoe sale.",
        "Calculate the mortgage payment for a $400,000 house at 6% interest.",
        "Translate this restaurant menu into French.",
        "Write a SQL query to rank employees by quarterly sales.",
        "What is the capital of Australia and its population?",
        "Write a React hook for debouncing a search input field.",
        "Recommend a 5-day travel itinerary for Rome and Florence.",
        "Explain photosynthesis in simple terms for a middle school class.",
        "Create a workout plan for building marathon endurance.",
        "How do I bake chocolate chip cookies that stay chewy?",
        "Write a cover letter for a graphic designer job application.",
        "Explain the difference between stocks, bonds, and mutual funds.",
        "いしいラーメンのスープの作り方を教えてください。",
        "京都の紅葉についての俳句を詠んでください。",
        "ReactでToDoアプリを作成するコードを書いてください。",
        "明日の東京の天気予報を教えてください。",
    ]
}
