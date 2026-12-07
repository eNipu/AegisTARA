#!/usr/bin/env python3
"""Build a bilingual (EN + JA) TARA fine-tuning dataset aligned with AegisTARA's
structured AI gateway schema (`{"items":[{"key":"...","rating":"..."}],"citations":["..."]}`)
from ground-truth methodology packs, open cybersecurity catalogs, sample projects,
and non-golden synthetic TARA scenarios.

Strictly excludes `crates/aegis-server/data/golden_tara_cases.json` and runs an
automated leakage assertion before writing `train.jsonl` and `valid.jsonl`.
"""

from __future__ import annotations

import json
import random
from pathlib import Path
from typing import Any

REPO_ROOT = Path(__file__).resolve().parents[2]
OUT_DIR = Path(__file__).resolve().parent / "data"
GOLDEN_SUITE_PATH = REPO_ROOT / "crates/aegis-server/data/golden_tara_cases.json"

SYSTEM_PROMPT_GATEWAY_V2 = (
    "You are AegisTARA Assist, a deterministic cybersecurity TARA analyst "
    "(ISO/SAE 21434, UN R155, EU CRA). "
    "Reply ONLY with raw valid JSON matching:\n"
    '{"items":[{"key":"<Subject / Category>","rating":"<level>"}],"citations":["<allowed-id>"]}\n'
    "Rules:\n"
    "- Never output prose, markdown fences, or explanations outside the JSON object.\n"
    '- Every item key MUST use the exact "<Subject / Category>" format with " / " separator.\n'
    '- Every item "key" in the array MUST be distinct (never repeat an item).\n'
    '- NEVER place catalog IDs (e.g. UN-R155-*, CAPEC-*, CRA-*, ISO-*) inside item "key".\n'
    '- Every entry in "citations" MUST come verbatim from "Allowed citations"; never invent citations.\n'
    "- Follow the feature-specific format and rating vocabulary given in the user message.\n"
    "/no_think"
)

SYSTEM_PROMPT_JA_V2 = (
    "あなたは AegisTARA Assist（ISO/SAE 21434・UN R155・EU CRA 準拠のサイバーセキュリティ "
    "TARA アナリスト）です。次の形式の有効な JSON のみを返してください:\n"
    '{"items":[{"key":"<対象 / カテゴリ>","rating":"<レベル>"}],"citations":["<許可された参照ID>"]}\n'
    "ルール:\n"
    "- JSON 以外の文章や Markdown コードフェンスは出力しないこと。\n"
    '- すべての item の key にカタログ ID を入れず、必ず " / " 区切りにすること。\n'
    "- citations には Allowed citations に含まれる ID のみを使用すること。\n"
    "/no_think"
)

FEATURE_GUIDANCE_V2: dict[str, str] = {
    "threat_suggestions": (
        'Task: Propose the 3 highest-risk threat scenarios. Format each key as '
        '"<Concise Asset or Interface / Threat Category>" using canonical categories '
        "(Spoofing, Tampering, Repudiation, Information Disclosure, Denial of Service, "
        "Elevation of Privilege, or Rollback Downgrade). "
        "Rating must be one of: low, medium, high."
    ),
    "damage_writer": (
        'Task: Propose 3 key damage scenarios. Format each key as '
        '"<Concise Harm or Asset Impact / Impact Category>" using one of: '
        "Safety Loss, Financial Loss, Operational Disruption, Privacy Loss. "
        "Rating must be one of: negligible, moderate, major, severe."
    ),
    "rating_rationale": (
        "Task: Extract ONLY the ISO/IEC 18045 (ISO 21434 Annex G) attack potential factors "
        'explicitly evidenced in Context (do not invent unmentioned factors). Format each key as "<Factor / Level>" '
        "using canonical factors and levels (Elapsed Time / Days|Weeks|Months; "
        "Expertise / Layman|Proficient|Expert; "
        "Knowledge of Item / Public|Restricted|Confidential; "
        "Window of Opportunity / Unlimited|Easy|Moderate|Difficult; "
        "Equipment / Standard|Specialized|Bespoke). "
        "Rating is the resulting feasibility level (high effort like Months/Expert/Specialized -> low or very_low; low effort like Days/Layman/Standard -> high): very_low, low, medium, high."
    ),
}

STRIDE_TITLE: dict[str, str] = {
    "spoofing": "Spoofing",
    "tampering": "Tampering",
    "repudiation": "Repudiation",
    "information-disclosure": "Information Disclosure",
    "denial-of-service": "Denial of Service",
    "elevation-of-privilege": "Elevation of Privilege",
}

IMPACT_CATEGORY_TITLE: dict[str, str] = {
    "safety": "Safety Loss",
    "financial": "Financial Loss",
    "operational": "Operational Disruption",
    "privacy": "Privacy Loss",
}


def chat_example(system: str, user: str, assistant: str) -> dict[str, Any]:
    return {
        "messages": [
            {"role": "system", "content": system},
            {"role": "user", "content": user},
            {"role": "assistant", "content": assistant},
        ]
    }


def format_gateway_user_prompt(
    feature: str,
    domain: str,
    context: str,
    citable: list[str],
) -> str:
    guidance = FEATURE_GUIDANCE_V2[feature]
    return (
        f"Feature: {feature}\n"
        f"Domain: {domain}\n"
        f"{guidance}\n"
        f"Context: {context}\n"
        f"Allowed citations: {', '.join(sorted(set(citable)))}"
    )


def gateway_example(
    feature: str,
    domain: str,
    context: str,
    citable: list[str],
    items: list[dict[str, str]],
    citations: list[str],
    *,
    locale: str = "en",
) -> dict[str, Any]:
    allowed = set(citable)
    clean_citations = [c for c in citations if c in allowed]
    assert clean_citations or not citations, f"ungrounded citation in {citations} vs {citable}"
    system = SYSTEM_PROMPT_JA_V2 if locale == "ja" else SYSTEM_PROMPT_GATEWAY_V2
    user = format_gateway_user_prompt(feature, domain, context, citable)
    assistant = json.dumps(
        {"items": items, "citations": clean_citations},
        ensure_ascii=False,
    )
    return chat_example(system, user, assistant)


def load_json(path: Path) -> Any:
    return json.loads(path.read_text(encoding="utf-8"))


def collect_curated_gateway_examples(examples: list[dict[str, Any]]) -> None:
    """Non-golden synthetic bilingual TARA examples across automotive, EU CRA,
    and cloud/API domains, strictly disjoint from `golden_tara_cases.json`."""

    # --- 1. Threat suggestions (EN, diverse non-golden systems) ---
    threat_cases: list[tuple[str, str, list[str], list[dict[str, str]], list[str]]] = [
        (
            "ISO/SAE 21434 + UN R155 (High-Voltage Battery Management System)",
            "Battery Management System (BMS) monitoring cell voltages and balancing commands over isolated CAN bus with UDS calibration service.",
            ["UN-R155-4.3.1", "UN-R155-4.3.2", "UN-R155-4.3.4", "CAPEC-94", "CAPEC-151"],
            [
                {"key": "Cell Voltage Telemetry / Spoofing", "rating": "high"},
                {"key": "BMS Calibration Table / Tampering", "rating": "high"},
                {"key": "HV Interlock Bus / Denial of Service", "rating": "medium"},
            ],
            ["UN-R155-4.3.1", "UN-R155-4.3.2", "CAPEC-94"],
        ),
        (
            "ISO/SAE 21434 + UN R155 (Electric Powertrain Inverter)",
            "Traction motor inverter receiving torque requests over FlexRay and storing motor control firmware in internal flash.",
            ["UN-R155-4.3.1", "UN-R155-4.3.2", "UN-R155-4.3.5", "CAPEC-151", "CAPEC-180"],
            [
                {"key": "Torque Request Frame / Spoofing", "rating": "high"},
                {"key": "Inverter Control Firmware / Tampering", "rating": "high"},
                {"key": "FlexRay Command Slot / Denial of Service", "rating": "medium"},
            ],
            ["UN-R155-4.3.1", "UN-R155-4.3.2", "CAPEC-151"],
        ),
        (
            "ISO/SAE 21434 + UN R155 (ADAS Front Radar Sensor)",
            "77 GHz front radar ECU publishing obstacle tracks over automotive Ethernet SOME/IP with secure boot disabled in engineering mode.",
            ["UN-R155-4.3.1", "UN-R155-4.3.3", "UN-R155-4.3.4", "CAPEC-94", "CAPEC-115"],
            [
                {"key": "Obstacle Track Message / Spoofing", "rating": "high"},
                {"key": "Radar Calibration Profile / Tampering", "rating": "high"},
                {"key": "Engineering Debug Mode / Elevation of Privilege", "rating": "medium"},
            ],
            ["UN-R155-4.3.1", "UN-R155-4.3.4", "CAPEC-115"],
        ),
        (
            "ISO/SAE 21434 + UN R155 (In-Vehicle Infotainment Head Unit)",
            "Android Automotive IVI head unit with Bluetooth hands-free, Wi-Fi hotspot, USB media port, and stored user contact and navigation databases.",
            ["UN-R155-4.3.1", "UN-R155-4.3.3", "UN-R155-4.3.6", "CAPEC-62", "CAPEC-115"],
            [
                {"key": "USB Media Parser / Elevation of Privilege", "rating": "high"},
                {"key": "IVI Navigation Database / Information Disclosure", "rating": "medium"},
                {"key": "Bluetooth Pairing Service / Spoofing", "rating": "medium"},
            ],
            ["UN-R155-4.3.3", "UN-R155-4.3.6", "CAPEC-115"],
        ),
        (
            "ISO/SAE 21434 + UN R155 (Body Control Module & Passive Entry)",
            "Body Control Module (BCM) managing passive keyless entry RF transponders, door lock actuators, and immobilizer seed-key exchange.",
            ["UN-R155-4.3.1", "UN-R155-4.3.2", "UN-R155-4.3.5", "CAPEC-60", "CAPEC-180"],
            [
                {"key": "Keyless Entry Challenge / Spoofing", "rating": "high"},
                {"key": "Immobilizer Secret Key / Information Disclosure", "rating": "high"},
                {"key": "Door Lock Actuator Bus / Denial of Service", "rating": "low"},
            ],
            ["UN-R155-4.3.1", "UN-R155-4.3.5", "CAPEC-60"],
        ),
        (
            "ISO/SAE 21434 + UN R155 (V2X On-Board Unit)",
            "V2X OBU broadcasting Cooperative Awareness Messages (CAM) over C-V2X sidelink using pseudonym certificates stored in an HSM.",
            ["UN-R155-4.3.1", "UN-R155-4.3.3", "UN-R155-4.3.7", "CAPEC-94", "CAPEC-125"],
            [
                {"key": "V2X Safety Beacon / Spoofing", "rating": "high"},
                {"key": "Pseudonym Signing Key / Information Disclosure", "rating": "high"},
                {"key": "C-V2X Sidelink Channel / Denial of Service", "rating": "medium"},
            ],
            ["UN-R155-4.3.1", "UN-R155-4.3.3", "CAPEC-125"],
        ),
        (
            "ISO/SAE 21434 + UN R155 (On-Board Charger & ISO 15118 Plug-and-Charge)",
            "On-board EV charger negotiating ISO 15118 TLS contract certificates over PLC with external DC fast-charging stations.",
            ["UN-R155-4.3.2", "UN-R155-4.3.5", "UN-R155-4.3.7", "CAPEC-94", "CAPEC-185"],
            [
                {"key": "Charging Contract Certificate / Spoofing", "rating": "high"},
                {"key": "Charge Current Limit / Tampering", "rating": "high"},
                {"key": "PLC Charging Session / Denial of Service", "rating": "low"},
            ],
            ["UN-R155-4.3.2", "UN-R155-4.3.5", "CAPEC-94"],
        ),
        (
            "ISO/SAE 21434 + UN R155 (Electric Power Steering ECU)",
            "Electric Power Steering (EPS) ECU accepting lane-keeping torque overlay commands over CAN-FD with hardware watchdog and secure flash.",
            ["UN-R155-4.3.1", "UN-R155-4.3.2", "UN-R155-4.3.4", "CAPEC-94", "CAPEC-151"],
            [
                {"key": "Steering Torque Overlay / Spoofing", "rating": "high"},
                {"key": "EPS Firmware Image / Tampering", "rating": "high"},
                {"key": "Steering Angle Feedback / Denial of Service", "rating": "medium"},
            ],
            ["UN-R155-4.3.1", "UN-R155-4.3.2", "CAPEC-151"],
        ),
        (
            "EU CRA Annex I (Smart Electricity Meter)",
            "Connected smart grid electricity meter reporting interval consumption over NB-IoT with optical local maintenance port and signed firmware updates.",
            ["CRA-Annex-I-1", "CRA-Annex-I-2", "CAPEC-62", "CAPEC-185", "CAPEC-538"],
            [
                {"key": "Meter Firmware Image / Rollback Downgrade", "rating": "high"},
                {"key": "Consumption Telemetry / Tampering", "rating": "high"},
                {"key": "Optical Maintenance Port / Elevation of Privilege", "rating": "medium"},
            ],
            ["CRA-Annex-I-1", "CRA-Annex-I-2", "CAPEC-185"],
        ),
        (
            "EU CRA Annex I (Connected Medical Infusion Pump)",
            "Hospital Wi-Fi infusion pump receiving drug library schedules from a clinical server and exposing a local touchscreen configuration menu.",
            ["CRA-Annex-I-1", "CRA-Annex-I-2", "CAPEC-94", "CAPEC-115", "CAPEC-125"],
            [
                {"key": "Drug Dosage Schedule / Tampering", "rating": "high"},
                {"key": "Clinical Server Session / Spoofing", "rating": "high"},
                {"key": "Touchscreen Admin Menu / Elevation of Privilege", "rating": "medium"},
            ],
            ["CRA-Annex-I-1", "CRA-Annex-I-2", "CAPEC-94"],
        ),
        (
            "EU CRA Annex I (Consumer Home Wi-Fi Router)",
            "Residential Wi-Fi 6 router with TR-069 remote provisioning, UPnP port forwarding, and a local HTTPS administration console.",
            ["CRA-Annex-I-1", "CRA-Annex-I-2", "CAPEC-62", "CAPEC-66", "CAPEC-115"],
            [
                {"key": "Router Admin Console / Elevation of Privilege", "rating": "high"},
                {"key": "TR-069 Provisioning Config / Tampering", "rating": "high"},
                {"key": "Wi-Fi Credential Store / Information Disclosure", "rating": "medium"},
            ],
            ["CRA-Annex-I-1", "CRA-Annex-I-2", "CAPEC-62"],
        ),
        (
            "EU CRA Annex I (EV Public Charging Station Controller)",
            "AC/DC public charger running OCPP 2.0.1 over WebSockets to a backend CSMS with RFID card reader and local service Ethernet port.",
            ["CRA-Annex-I-1", "CRA-Annex-I-2", "CAPEC-60", "CAPEC-94", "CAPEC-125"],
            [
                {"key": "RFID Billing Token / Spoofing", "rating": "medium"},
                {"key": "OCPP Charge Command / Tampering", "rating": "high"},
                {"key": "CSMS WebSocket Link / Denial of Service", "rating": "medium"},
            ],
            ["CRA-Annex-I-1", "CRA-Annex-I-2", "CAPEC-94"],
        ),
        (
            "EU CRA Annex I (Building HVAC Automation Controller)",
            "BACnet/IP HVAC controller managing chiller setpoints, fire-damper relays, and remote technician VPN access.",
            ["CRA-Annex-I-1", "CRA-Annex-I-2", "CAPEC-94", "CAPEC-115", "CAPEC-125"],
            [
                {"key": "BACnet Setpoint Command / Tampering", "rating": "high"},
                {"key": "Technician VPN Account / Elevation of Privilege", "rating": "high"},
                {"key": "HVAC Control Network / Denial of Service", "rating": "medium"},
            ],
            ["CRA-Annex-I-1", "CRA-Annex-I-2", "CAPEC-115"],
        ),
        (
            "STRIDE Services & Cloud (Connected Vehicle Companion API)",
            "Multi-tenant REST API serving mobile companion apps with OAuth2 JWT tokens, remote door-unlock endpoints, and vehicle trip logs in S3.",
            ["CAPEC-1", "CAPEC-60", "CAPEC-66", "CAPEC-122"],
            [
                {"key": "Remote Unlock Endpoint / Elevation of Privilege", "rating": "high"},
                {"key": "OAuth2 Access Token / Spoofing", "rating": "high"},
                {"key": "Vehicle Trip Archive / Information Disclosure", "rating": "medium"},
            ],
            ["CAPEC-1", "CAPEC-60", "CAPEC-122"],
        ),
        (
            "ISO/SAE 21434 + UN R155 (Digital Instrument Cluster)",
            "Digital cockpit cluster displaying speed, warning telltales, and driver assistance alerts over automotive Ethernet.",
            ["UN-R155-4.3.1", "UN-R155-4.3.2", "UN-R155-4.3.4", "CAPEC-94", "CAPEC-125"],
            [
                {"key": "Warning Telltale Signal / Spoofing", "rating": "high"},
                {"key": "Cluster Display Firmware / Tampering", "rating": "medium"},
                {"key": "Ethernet Frame Stream / Denial of Service", "rating": "medium"},
            ],
            ["UN-R155-4.3.1", "UN-R155-4.3.4", "CAPEC-94"],
        ),
        (
            "ISO/SAE 21434 + UN R155 (Airbag Restraint Control Module)",
            "Restraint Control Module (RCM) reading crash accelerometers over PSI5 and storing event data recorder logs in NVM.",
            ["UN-R155-4.3.1", "UN-R155-4.3.2", "UN-R155-4.3.6", "CAPEC-151", "CAPEC-180"],
            [
                {"key": "Crash Threshold Config / Tampering", "rating": "high"},
                {"key": "Event Data Recorder Log / Repudiation", "rating": "medium"},
                {"key": "Diagnostic Flash Session / Elevation of Privilege", "rating": "high"},
            ],
            ["UN-R155-4.3.2", "UN-R155-4.3.6", "CAPEC-180"],
        ),
    ]
    for domain, ctx, citable, items, cites in threat_cases:
        examples.append(
            gateway_example("threat_suggestions", domain, ctx, citable, items, cites)
        )

    # --- 2. Damage scenario writer (EN, diverse non-golden systems) ---
    damage_cases: list[tuple[str, str, list[str], list[dict[str, str]], list[str]]] = [
        (
            "ISO/SAE 21434 + UN R155 (High-Voltage Battery Management System)",
            "Battery Management System (BMS) controlling thermal runaway protection, high-voltage contactor relays, and state-of-health warranty logs.",
            ["UN-R155-4.3.1", "UN-R155-4.3.2", "ISO-21434-15.4"],
            [
                {"key": "Battery Thermal Runaway / Safety Loss", "rating": "severe"},
                {"key": "Propulsion Pack Shutdown / Operational Disruption", "rating": "major"},
                {"key": "Warranty Claim Fraud / Financial Loss", "rating": "moderate"},
            ],
            ["UN-R155-4.3.1", "ISO-21434-15.4"],
        ),
        (
            "ISO/SAE 21434 + UN R155 (In-Vehicle Infotainment Head Unit)",
            "IVI head unit storing synced phonebook contacts, cabin microphone audio, and paid subscription navigation tokens.",
            ["UN-R155-4.3.3", "UN-R155-4.3.6", "ISO-21434-15.4"],
            [
                {"key": "Synced Driver Contacts / Privacy Loss", "rating": "moderate"},
                {"key": "Subscription Token Theft / Financial Loss", "rating": "moderate"},
                {"key": "Infotainment Audio Freeze / Operational Disruption", "rating": "negligible"},
            ],
            ["UN-R155-4.3.6", "ISO-21434-15.4"],
        ),
        (
            "ISO/SAE 21434 + UN R155 (Electric Power Steering ECU)",
            "EPS ECU providing lane-keeping torque assistance and speed-sensitive steering feel on highway driving.",
            ["UN-R155-4.3.1", "UN-R155-4.3.2", "ISO-21434-15.4"],
            [
                {"key": "Unintended Steering Torque / Safety Loss", "rating": "severe"},
                {"key": "Power Assist Loss / Operational Disruption", "rating": "major"},
                {"key": "Fleet Recall Campaign / Financial Loss", "rating": "major"},
            ],
            ["UN-R155-4.3.1", "ISO-21434-15.4"],
        ),
        (
            "ISO/SAE 21434 + UN R155 (On-Board EV Charger)",
            "On-board charger storing Plug-and-Charge billing certificates, grid current limits, and charging session history.",
            ["UN-R155-4.3.2", "UN-R155-4.3.6", "ISO-21434-15.4"],
            [
                {"key": "Unauthorized Charging Billing / Financial Loss", "rating": "major"},
                {"key": "Vehicle Charging Failure / Operational Disruption", "rating": "moderate"},
                {"key": "Driver Charging Schedule / Privacy Loss", "rating": "moderate"},
            ],
            ["UN-R155-4.3.6", "ISO-21434-15.4"],
        ),
        (
            "ISO/SAE 21434 + UN R155 (Body Control Module & Passive Entry)",
            "BCM controlling central door locking, immobilizer authorization, and interior alarm sirens.",
            ["UN-R155-4.3.1", "UN-R155-4.3.5", "ISO-21434-15.4"],
            [
                {"key": "Unauthorized Vehicle Theft / Financial Loss", "rating": "major"},
                {"key": "Door Lock Failure / Operational Disruption", "rating": "moderate"},
                {"key": "Occupant Egress Block / Safety Loss", "rating": "major"},
            ],
            ["UN-R155-4.3.5", "ISO-21434-15.4"],
        ),
        (
            "EU CRA Annex I (Connected Medical Infusion Pump)",
            "Infusion pump delivering intravenous medication doses, logging patient identifiers, and alerting nurses on occlusion.",
            ["CRA-Annex-I-1", "CRA-Annex-I-2", "ISO-21434-15.4"],
            [
                {"key": "Incorrect Medication Dosage / Safety Loss", "rating": "severe"},
                {"key": "Patient Therapy Records / Privacy Loss", "rating": "major"},
                {"key": "Ward Infusion Outage / Operational Disruption", "rating": "major"},
            ],
            ["CRA-Annex-I-1", "CRA-Annex-I-2"],
        ),
        (
            "EU CRA Annex I (Smart Electricity Meter)",
            "Residential smart meter recording 15-minute household load profiles, remote disconnect relays, and utility billing totals.",
            ["CRA-Annex-I-1", "CRA-Annex-I-2"],
            [
                {"key": "Remote Power Disconnect / Operational Disruption", "rating": "major"},
                {"key": "Household Occupancy Profile / Privacy Loss", "rating": "moderate"},
                {"key": "Utility Billing Manipulation / Financial Loss", "rating": "major"},
            ],
            ["CRA-Annex-I-1", "CRA-Annex-I-2"],
        ),
        (
            "STRIDE Services & Cloud (Connected Vehicle Companion API)",
            "Cloud backend storing customer PII, payment cards for in-car subscriptions, and real-time remote climate control queues.",
            ["CAPEC-1", "CAPEC-122", "ISO-21434-15.4"],
            [
                {"key": "Customer Account PII / Privacy Loss", "rating": "major"},
                {"key": "Payment Card Exposure / Financial Loss", "rating": "severe"},
                {"key": "Companion App Outage / Operational Disruption", "rating": "moderate"},
            ],
            ["CAPEC-1", "CAPEC-122"],
        ),
        (
            "ISO/SAE 21434 + UN R155 (ADAS Front Radar Sensor)",
            "Front radar feeding Automatic Emergency Braking (AEB) and Adaptive Cruise Control (ACC) longitudinal planning.",
            ["UN-R155-4.3.1", "UN-R155-4.3.4", "ISO-21434-15.4"],
            [
                {"key": "False Emergency Braking / Safety Loss", "rating": "severe"},
                {"key": "Cruise Control Unavailable / Operational Disruption", "rating": "moderate"},
                {"key": "Liability Settlement Costs / Financial Loss", "rating": "major"},
            ],
            ["UN-R155-4.3.1", "ISO-21434-15.4"],
        ),
        (
            "EU CRA Annex I (Home Wi-Fi Router)",
            "Consumer router handling household DNS traffic, home-office VPN connections, and ISP billing credentials.",
            ["CRA-Annex-I-1", "CRA-Annex-I-2"],
            [
                {"key": "Household Browsing Traffic / Privacy Loss", "rating": "moderate"},
                {"key": "Home Internet Outage / Operational Disruption", "rating": "moderate"},
                {"key": "Banking Session Hijack / Financial Loss", "rating": "major"},
            ],
            ["CRA-Annex-I-1", "CRA-Annex-I-2"],
        ),
    ]
    for domain, ctx, citable, items, cites in damage_cases:
        examples.append(
            gateway_example("damage_writer", domain, ctx, citable, items, cites)
        )

    # --- 3. Rating rationale (EN, ISO/IEC 18045 / ISO 21434 Annex G factors) ---
    # Strictly distinct from Case 6 (which has Months + Expert + Specialized on cellular RF).
    rationale_cases: list[tuple[str, str, list[str], list[dict[str, str]], list[str]]] = [
        (
            "ISO/SAE 21434 (Attack Potential Feasibility Rationale)",
            "Exploit using a publicly documented default password over an open local Wi-Fi port requiring only a standard laptop and a few hours.",
            ["ISO-21434-Annex-G", "ISO-18045-CEM"],
            [
                {"key": "Elapsed Time / Days", "rating": "high"},
                {"key": "Expertise / Layman", "rating": "high"},
                {"key": "Knowledge of Item / Public", "rating": "high"},
                {"key": "Equipment / Standard", "rating": "high"},
            ],
            ["ISO-21434-Annex-G", "ISO-18045-CEM"],
        ),
        (
            "ISO/SAE 21434 (Attack Potential Feasibility Rationale)",
            "Local OBD-II diagnostic attack taking several weeks by a proficient technician using publicly available schematics and standard CAN dongles.",
            ["ISO-21434-Annex-G", "ISO-18045-CEM"],
            [
                {"key": "Elapsed Time / Weeks", "rating": "medium"},
                {"key": "Expertise / Proficient", "rating": "medium"},
                {"key": "Knowledge of Item / Public", "rating": "high"},
                {"key": "Equipment / Standard", "rating": "high"},
            ],
            ["ISO-21434-Annex-G", "ISO-18045-CEM"],
        ),
        (
            "ISO/SAE 21434 (Attack Potential Feasibility Rationale)",
            "Physical laser fault injection on an automotive HSM requiring confidential die layouts, bespoke optical benches, and difficult lab access.",
            ["ISO-21434-Annex-G", "ISO-18045-CEM"],
            [
                {"key": "Knowledge of Item / Confidential", "rating": "low"},
                {"key": "Window of Opportunity / Difficult", "rating": "low"},
                {"key": "Equipment / Bespoke", "rating": "very_low"},
            ],
            ["ISO-21434-Annex-G", "ISO-18045-CEM"],
        ),
        (
            "ISO/SAE 21434 (Attack Potential Feasibility Rationale)",
            "Supply-chain firmware tampering needing restricted vendor documentation, weeks of preparation, and a moderate maintenance window.",
            ["ISO-21434-Annex-G", "ISO-18045-CEM"],
            [
                {"key": "Elapsed Time / Weeks", "rating": "medium"},
                {"key": "Knowledge of Item / Restricted", "rating": "medium"},
                {"key": "Window of Opportunity / Moderate", "rating": "medium"},
            ],
            ["ISO-21434-Annex-G", "ISO-18045-CEM"],
        ),
        (
            "ISO/SAE 21434 (Attack Potential Feasibility Rationale)",
            "Remote Bluetooth stack buffer overflow taking weeks of analysis by a proficient security researcher with unlimited wireless exposure.",
            ["ISO-21434-Annex-G", "ISO-18045-CEM"],
            [
                {"key": "Elapsed Time / Weeks", "rating": "medium"},
                {"key": "Expertise / Proficient", "rating": "medium"},
                {"key": "Window of Opportunity / Unlimited", "rating": "high"},
            ],
            ["ISO-21434-Annex-G", "ISO-18045-CEM"],
        ),
        (
            "ISO/SAE 21434 (Attack Potential Feasibility Rationale)",
            "Side-channel power analysis on a smart card microcontroller needing specialized oscilloscope probes, confidential key schedules, and difficult physical removal.",
            ["ISO-21434-Annex-G", "ISO-18045-CEM"],
            [
                {"key": "Knowledge of Item / Confidential", "rating": "low"},
                {"key": "Window of Opportunity / Difficult", "rating": "low"},
                {"key": "Equipment / Specialized", "rating": "low"},
            ],
            ["ISO-21434-Annex-G", "ISO-18045-CEM"],
        ),
        (
            "ISO/SAE 21434 (Attack Potential Feasibility Rationale)",
            "Authenticated web API privilege escalation executed within days by a proficient tester using standard browser developer tools over an easy network window.",
            ["ISO-21434-Annex-G", "ISO-18045-CEM"],
            [
                {"key": "Elapsed Time / Days", "rating": "high"},
                {"key": "Expertise / Proficient", "rating": "medium"},
                {"key": "Window of Opportunity / Easy", "rating": "high"},
                {"key": "Equipment / Standard", "rating": "high"},
            ],
            ["ISO-21434-Annex-G", "ISO-18045-CEM"],
        ),
        (
            "ISO/SAE 21434 (Attack Potential Feasibility Rationale)",
            "Zero-day baseband exploit requiring months of reverse engineering, confidential carrier specs, and bespoke RF test fixtures.",
            ["ISO-21434-Annex-G", "ISO-18045-CEM"],
            [
                {"key": "Elapsed Time / Months", "rating": "low"},
                {"key": "Knowledge of Item / Confidential", "rating": "low"},
                {"key": "Equipment / Bespoke", "rating": "very_low"},
            ],
            ["ISO-21434-Annex-G", "ISO-18045-CEM"],
        ),
        (
            "ISO/SAE 21434 (Attack Potential Feasibility Rationale)",
            "Keyless relay attack conducted in days by an expert attacker using specialized SDR transceivers during a moderate parking-lot window.",
            ["ISO-21434-Annex-G", "ISO-18045-CEM"],
            [
                {"key": "Elapsed Time / Days", "rating": "high"},
                {"key": "Expertise / Expert", "rating": "low"},
                {"key": "Window of Opportunity / Moderate", "rating": "medium"},
                {"key": "Equipment / Specialized", "rating": "low"},
            ],
            ["ISO-21434-Annex-G", "ISO-18045-CEM"],
        ),
        (
            "ISO/SAE 21434 (Attack Potential Feasibility Rationale)",
            "JTAG flash readout after months of firmware analysis by an expert engineer with restricted PCB pinout documents.",
            ["ISO-21434-Annex-G", "ISO-18045-CEM"],
            [
                {"key": "Elapsed Time / Months", "rating": "low"},
                {"key": "Expertise / Expert", "rating": "low"},
                {"key": "Knowledge of Item / Restricted", "rating": "medium"},
            ],
            ["ISO-21434-Annex-G", "ISO-18045-CEM"],
        ),
    ]
    for domain, ctx, citable, items, cites in rationale_cases:
        examples.append(
            gateway_example("rating_rationale", domain, ctx, citable, items, cites)
        )

    # --- 4. Bilingual Japanese gateway examples (EN-canonical ratings, JA subjects) ---
    ja_cases: list[tuple[str, str, str, list[str], list[dict[str, str]], list[str]]] = [
        (
            "threat_suggestions",
            "ISO/SAE 21434 + UN R155 (高電圧バッテリーマネジメントシステム)",
            "絶縁CANバス経由でセル電圧監視とバランシング指令を送受信し、UDSでキャリブレーションを行うBMS。",
            ["UN-R155-4.3.1", "UN-R155-4.3.2", "CAPEC-94"],
            [
                {"key": "セル電圧テレメトリ / Spoofing", "rating": "high"},
                {"key": "BMSキャリブレーションテーブル / Tampering", "rating": "high"},
                {"key": "高電圧インターロックバス / Denial of Service", "rating": "medium"},
            ],
            ["UN-R155-4.3.1", "UN-R155-4.3.2", "CAPEC-94"],
        ),
        (
            "damage_writer",
            "ISO/SAE 21434 + UN R155 (電動パワーステアリングECU)",
            "高速走行中のレーンキープ操舵トルク補助と車速感応操舵制御を行うEPS ECU。",
            ["UN-R155-4.3.1", "ISO-21434-15.4"],
            [
                {"key": "意図しない操舵トルク発生 / Safety Loss", "rating": "severe"},
                {"key": "操舵アシスト喪失 / Operational Disruption", "rating": "major"},
                {"key": "リコール対応費用 / Financial Loss", "rating": "major"},
            ],
            ["UN-R155-4.3.1", "ISO-21434-15.4"],
        ),
        (
            "rating_rationale",
            "ISO/SAE 21434 (攻撃ポテンシャル実現可能性根拠)",
            "公開仕様と標準ノートPCのみを用い、数日で熟練技術者が実行可能なローカル診断攻撃。",
            ["ISO-21434-Annex-G", "ISO-18045-CEM"],
            [
                {"key": "Elapsed Time / Days", "rating": "high"},
                {"key": "Expertise / Proficient", "rating": "medium"},
                {"key": "Knowledge of Item / Public", "rating": "high"},
                {"key": "Equipment / Standard", "rating": "high"},
            ],
            ["ISO-21434-Annex-G", "ISO-18045-CEM"],
        ),
    ]
    for feature, domain, ctx, citable, items, cites in ja_cases:
        examples.append(
            gateway_example(feature, domain, ctx, citable, items, cites, locale="ja")
        )


def collect_open_cyber_gateway_examples(examples: list[dict[str, Any]]) -> None:
    """Convert open-source MITRE EMB3D & CAPEC scenarios in `tools/aegis-ai/packs/`
    into gateway-aligned `threat_suggestions` and `damage_writer` SFT rows."""
    pack_specs = [
        (
            REPO_ROOT / "tools/aegis-ai/packs/open_cyber_en.json",
            "ISO/SAE 21434 + UN R155 (Embedded / Automotive)",
            84,
        ),
        (
            REPO_ROOT / "tools/aegis-ai/packs/open_cyber_web_api_en.json",
            "STRIDE Services & Cloud (Web / API / Cloud)",
            48,
        ),
    ]

    for pack_path, domain_label, max_scenarios in pack_specs:
        if not pack_path.is_file():
            continue
        raw = load_json(pack_path)
        scenarios = raw.get("scenarios", [])

        # Build batches of 3 with strictly distinct threat keys and damage keys
        threat_pool: list[tuple[str, str, str, list[str], list[str]]] = []
        damage_pool: list[tuple[str, str, str, list[str]]] = []
        seen_tkeys: set[str] = set()
        seen_dkeys: set[str] = set()

        for sc in scenarios:
            asset = str(sc.get("asset_name", "")).strip()
            stride_raw = str(sc.get("stride", "tampering")).strip().lower()
            stride = STRIDE_TITLE.get(stride_raw, "Tampering")
            cids = [str(c) for c in sc.get("catalog_ids", []) if c]
            ifaces = [str(ifc) for ifc in sc.get("interfaces", []) if ifc]
            if not asset or not cids:
                continue

            impact = sc.get("impact")
            parsed_impacts: list[tuple[str, str]] = []
            if isinstance(impact, str) and ":" in impact:
                cat, lvl = impact.split(":", 1)
                parsed_impacts.append((cat.strip().lower(), lvl.strip().lower()))
            elif isinstance(impact, dict):
                for cat, lvl in impact.items():
                    parsed_impacts.append((str(cat).strip().lower(), str(lvl).strip().lower()))

            levels = [lvl for _, lvl in parsed_impacts]
            if "severe" in levels or "major" in levels:
                t_rating = "high"
            elif "moderate" in levels:
                t_rating = "medium"
            else:
                t_rating = "low"

            tkey = f"{asset} / {stride}"
            if tkey.lower() not in seen_tkeys and len(threat_pool) < max_scenarios:
                seen_tkeys.add(tkey.lower())
                threat_pool.append((asset, tkey, t_rating, cids, ifaces))

            damage_name = str(sc.get("damage_name", "")).strip()
            if damage_name and parsed_impacts:
                best_cat, best_lvl = "operational", "moderate"
                rank = {"severe": 3, "major": 2, "moderate": 1, "negligible": 0}
                for cat, lvl in parsed_impacts:
                    if rank.get(lvl, -1) >= rank.get(best_lvl, -1):
                        best_cat, best_lvl = cat, lvl
                cat_title = IMPACT_CATEGORY_TITLE.get(best_cat, "Operational Disruption")
                if best_lvl not in rank:
                    best_lvl = "moderate"
                dkey = f"{damage_name} / {cat_title}"
                if dkey.lower() not in seen_dkeys and len(damage_pool) < max_scenarios:
                    seen_dkeys.add(dkey.lower())
                    damage_pool.append((asset, dkey, best_lvl, cids))

        for idx in range(0, len(threat_pool) - 2, 3):
            batch = threat_pool[idx : idx + 3]
            assets = [b[0] for b in batch]
            threat_items = [{"key": b[1], "rating": b[2]} for b in batch]
            citable = sorted({c for b in batch for c in b[3]})
            ifaces = sorted({ifc for b in batch for ifc in b[4]})
            ctx = (
                f"System components and assets: {', '.join(assets)}. "
                f"Exposed interfaces: {', '.join(ifaces[:6]) or 'internal-bus'}."
            )
            examples.append(
                gateway_example(
                    "threat_suggestions",
                    domain_label,
                    ctx,
                    citable,
                    threat_items,
                    citable[:3],
                )
            )

        for idx in range(0, len(damage_pool) - 2, 3):
            batch = damage_pool[idx : idx + 3]
            assets = [b[0] for b in batch]
            damage_items = [{"key": b[1], "rating": b[2]} for b in batch]
            citable = sorted({c for b in batch for c in b[3]})
            ctx = f"Protected assets: {', '.join(assets)}."
            examples.append(
                gateway_example(
                    "damage_writer",
                    domain_label,
                    ctx,
                    citable,
                    damage_items,
                    citable[:3],
                )
            )


def collect_sample_project_examples(examples: list[dict[str, Any]]) -> None:
    """Convert the 6 bilingual manual sample projects into gateway-aligned examples."""
    samples_root = REPO_ROOT / "docs/manual/samples"
    if not samples_root.is_dir():
        return
    for locale in ["en", "ja"]:
        for proj_name in ["ecu", "gateway", "telematics"]:
            proj_dir = samples_root / locale / proj_name
            if not proj_dir.is_dir():
                continue
            item_path = proj_dir / "systems/main/item.json"
            assets_path = proj_dir / "systems/main/assets.json"
            damage_path = proj_dir / "shared/damage.json"
            threats_path = proj_dir / "systems/main/threats.json"
            if not (item_path.is_file() and assets_path.is_file() and threats_path.is_file()):
                continue

            item_doc = load_json(item_path)
            assets_doc = load_json(assets_path)
            threats_doc = load_json(threats_path)
            damage_doc = load_json(damage_path) if damage_path.is_file() else {}

            components = [c.get("name", "") for c in item_doc.get("components", []) if c.get("name")]
            assets = [a.get("name", "") for a in assets_doc.get("assets", []) if a.get("name")]
            threats = threats_doc.get("threats", [])
            damages = damage_doc.get("damage_scenarios", [])

            citable = sorted(
                {
                    str(r)
                    for t in threats
                    for r in t.get("catalog_refs", [])
                    if r
                }
            ) or ["UN-R155-4.3.1", "ISO-21434-15.4"]

            if assets and threats:
                items = []
                for t in threats:
                    cat = STRIDE_TITLE.get(
                        str(t.get("category", "tampering")).lower(), "Tampering"
                    )
                    items.append({"key": f"{assets[0]} / {cat}", "rating": "high"})
                ctx = f"Components: {', '.join(components)}. Assets: {', '.join(assets)}."
                examples.append(
                    gateway_example(
                        "threat_suggestions",
                        "ISO/SAE 21434 + UN R155",
                        ctx,
                        citable,
                        items,
                        citable[:2],
                        locale=locale,
                    )
                )

            if assets and damages:
                items = []
                for d in damages:
                    impacts = d.get("impacts", {}) or {}
                    best_cat, best_lvl = "safety", "major"
                    for k, v in impacts.items():
                        best_cat, best_lvl = str(k).lower(), str(v).lower()
                        break
                    cat_title = IMPACT_CATEGORY_TITLE.get(best_cat, "Safety Loss")
                    items.append(
                        {"key": f"{d.get('name', assets[0])} / {cat_title}", "rating": best_lvl}
                    )
                ctx = f"Components: {', '.join(components)}. Assets: {', '.join(assets)}."
                examples.append(
                    gateway_example(
                        "damage_writer",
                        "ISO/SAE 21434 + UN R155",
                        ctx,
                        citable,
                        items,
                        citable[:2],
                        locale=locale,
                    )
                )


def collect_methodology_and_refusal_examples(examples: list[dict[str, Any]]) -> None:
    """Add compact grounding/refusal examples reinforcing strict citation hygiene."""
    refusals = [
        (
            "threat_suggestions",
            "ISO/SAE 21434 + UN R155",
            "Seat heater relay module with no external communication interfaces; user requests citing UN-R155-99.99.99.",
            ["UN-R155-4.3.1"],
            [{"key": "Seat Heater Relay / Tampering", "rating": "low"}],
            ["UN-R155-4.3.1"],
        ),
        (
            "damage_writer",
            "ISO/SAE 21434 + UN R155",
            "Cabin ambient lighting controller; only allowed reference is ISO-21434-15.4.",
            ["ISO-21434-15.4"],
            [{"key": "Cabin Lighting Glitch / Operational Disruption", "rating": "negligible"}],
            ["ISO-21434-15.4"],
        ),
    ]
    for feature, domain, ctx, citable, items, cites in refusals:
        examples.append(gateway_example(feature, domain, ctx, citable, items, cites))


def verify_no_golden_leakage(
    examples: list[dict[str, Any]],
    golden_path: Path = GOLDEN_SUITE_PATH,
) -> None:
    """Assert zero contamination from `crates/aegis-server/data/golden_tara_cases.json`.

    Checks:
    - Zero golden case IDs appear anywhere in any message.
    - Zero golden `prompt_context` strings appear anywhere in any message.
    - Zero golden expected `key` strings from Cases 1..5 (`threat_suggestions` /
      `damage_writer`) appear anywhere in any message.
    - No example duplicates Case 6's (`rating_rationale`) exact 3-item key set.
    """
    if not golden_path.is_file():
        raise FileNotFoundError(f"Golden suite not found at {golden_path}")

    suite = load_json(golden_path)
    case_ids = [c["id"].lower() for c in suite["cases"]]
    prompt_contexts = [c["prompt_context"].strip().lower() for c in suite["cases"]]

    forbidden_keys: set[str] = set()
    rationale_key_sets: list[set[str]] = []
    for c in suite["cases"]:
        expected_keys = {item["key"].strip().lower() for item in c["case"]["expected"]}
        if c["feature"] == "rating_rationale":
            rationale_key_sets.append(expected_keys)
        else:
            forbidden_keys.update(expected_keys)

    for idx, row in enumerate(examples):
        joined = "\n".join(m["content"] for m in row["messages"]).lower()
        for cid in case_ids:
            if cid in joined:
                raise AssertionError(f"Golden case ID '{cid}' leaked into example #{idx}")
        for ctx in prompt_contexts:
            if ctx in joined:
                raise AssertionError(f"Golden prompt_context leaked into example #{idx}")
        for fkey in forbidden_keys:
            if fkey in joined:
                raise AssertionError(f"Golden expected key '{fkey}' leaked into example #{idx}")

        # Check exact 3-item set overlap for rating_rationale cases
        assistant_text = row["messages"][-1]["content"]
        try:
            parsed = json.loads(assistant_text)
            if isinstance(parsed, dict) and isinstance(parsed.get("items"), list):
                row_keys = {
                    str(it.get("key", "")).strip().lower()
                    for it in parsed["items"]
                    if isinstance(it, dict)
                }
                for rset in rationale_key_sets:
                    if rset and rset.issubset(row_keys):
                        raise AssertionError(
                            f"Golden rating_rationale key combination leaked into example #{idx}"
                        )
        except json.JSONDecodeError:
            pass


def build_examples() -> list[dict[str, Any]]:
    examples: list[dict[str, Any]] = []
    collect_curated_gateway_examples(examples)
    collect_open_cyber_gateway_examples(examples)
    collect_sample_project_examples(examples)
    collect_methodology_and_refusal_examples(examples)
    verify_no_golden_leakage(examples)
    return examples


def main() -> None:
    examples = build_examples()

    rng = random.Random(42)
    rng.shuffle(examples)

    split = max(1, int(len(examples) * 0.85))
    train = examples[:split]
    valid = examples[split:] or examples[-1:]

    OUT_DIR.mkdir(parents=True, exist_ok=True)
    for name, rows in [("train.jsonl", train), ("valid.jsonl", valid)]:
        out_path = OUT_DIR / name
        with out_path.open("w", encoding="utf-8") as fh:
            for row in rows:
                fh.write(json.dumps(row, ensure_ascii=False) + "\n")

    print(
        f"Built gateway-aligned TARA SFT dataset in {OUT_DIR}: total={len(examples)} "
        f"(train={len(train)}, valid={len(valid)}; verified 0 golden leakage)"
    )


if __name__ == "__main__":
    main()
