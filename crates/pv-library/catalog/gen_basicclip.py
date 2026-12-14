"""Adds the K2 BasicRail + BasicClip systems (trapezoidal sheets) to structures.json.

Design resistances per clip (2 screws 6x38, BS = drilling screws JT3-2-6.0 / JT3-X-2-6.0):
characteristic values of the DIBt approval Z-14.4-603 of 31.03.2026, annex 6, divided by
gamma_M = 1.33 (annex 7), one-layer substructure. Aluminium 0.50 mm has no shear value in the
approval; that system uses the values K2 Base printed for it (report Feller, Lutry, 04.06.2026:
0.49 / 1.31 kN). Uplift and shear are checked together (annex 7), pressure bears on the sheet.

Quantities (K2 Base report Feller): a clip per fixation plus one on the nearest crest on each side
of a rail joint, 2 screws per clip, a BasicConnector per joint, a BasicLock per rail, BasicRail
22 bars with 1 cm lost per cut. Ids are fixed (uuid v8 from the model name): re-running gives the
same file.

    python crates/pv-library/catalog/gen_basicclip.py
"""

import hashlib
import json
import pathlib
import uuid

PATH = pathlib.Path(__file__).with_name("structures.json")
GAMMA_M = 1.33


def seed(n):
    return str(uuid.UUID(int=0x0193_0000_0000_7000_8000_0000_0000_0000 | n))


BASIC_RAIL = seed(0x010E)
BASIC_RAIL_240 = seed(0x010F)
BASIC_RAIL_595 = seed(0x0110)
CLAMP_MC = seed(0x0104)
CLAMP_EC = seed(0x0105)


ABOUT = (
    "K2 SingleRail on tile hooks (1 and 2 layers): article data and design resistances as "
    "printed in K2 Base reports, quantity rules checked on 112 roof zones; system self-weight "
    "3.5 kg (1 layer) / 5.3 kg (2 layers) per module, the constant K2 Base prints in 69 of 70 "
    "reports. K2 BasicRail 22 on BasicClips (trapezoidal sheets): resistances of the DIBt "
    "approval Z-14.4-603 / 1.33, quantity rules of the K2 Base report Feller (gen_basicclip.py). "
    "K2 SingleRail on hanger bolts (corrugated roofs on purlins or rafters): resistances and "
    "quantities of the K2 Base reports Schär, Grieder and Haines (gen_hangerbolt.py). K2 "
    "MultiRail 15 under each clamp (trapezoidal steel sheet 0.80 mm): K2 Base report Ström "
    "(gen_multirail.py). Unverified until reviewed. No prices."
)


def fixed_id(name):
    b = bytearray(hashlib.sha256(("pv-studio catalogue " + name).encode()).digest()[:16])
    b[6] = (b[6] & 0x0F) | 0x80  # version 8
    b[8] = (b[8] & 0x3F) | 0x80  # RFC 4122 variant
    return str(uuid.UUID(bytes=bytes(b)))


def component(model, article, spec):
    return {
        "id": fixed_id(model),
        "revision": 1,
        "manufacturer": "K2 Systems",
        "model": model,
        "articleNo": article,
        "label": "K2 Systems " + model,
        "descriptions": {},
        "source": "import",
        "verified": False,
        "spec": spec,
    }


def part(model, article, mass, pack, kind):
    return component(
        model,
        article,
        {"family": "mountingPart", "unitMassKg": mass, "packQty": pack, "kind": kind},
    )


# (sheet, NH,Rk, VH,Rk) in kN; None = design values given directly (K2 Base).
SHEETS = [
    ("steel 0.50 mm", 1.38, 1.28),
    ("steel 0.55 mm", 1.50, 1.28),
    ("steel 0.63 mm or more", 1.61, 2.95),
    ("aluminium 0.50 mm", None, None),
    ("aluminium 0.70 mm", 0.86, 1.74),
    ("aluminium 0.80 mm", 1.00, 2.14),
    ("aluminium 0.90 mm", 1.16, 2.55),
    ("aluminium 1.00 mm", 1.36, 2.95),
]

SCREW = part("Thread-forming metal screw 6x38", "2003525", 0.0111, 1, {"kind": "other"})
CONNECTOR = part("BasicRail BasicConnector Set", "1003571", 0.05, 1, {"kind": "splice"})
LOCK = part("BasicRail BasicLock 22 Set", "1003558", 0.05, 1, {"kind": "other"})


def rule(part_id, driver, per=1):
    return {"part": part_id, "driver": driver, "per": per}


def system(sheet, clip):
    bars = {"kind": "railBars", "layer": "bottom", "stock_length_m": 4.8, "kerf_m": 0.01}
    joint = {"kind": "railJoint", "layer": "bottom", "stock_length_m": 4.8}
    return component(
        f"BasicRail 22 BasicClip, {sheet}",
        "",
        {
            "family": "mountingSystem",
            "structure": {
                "kind": "crossRail",
                "top_rail": BASIC_RAIL,
                "bottom_rail": BASIC_RAIL,
                "checked_fixation": clip["id"],
            },
            "defaults": {
                "boundaryUv": [],
                "moduleGapUM": 0.02,
                "moduleGapVM": 0.02,
                "block": None,
                "edgeSetbackM": 0,
                "edgeSetbacks": [],
                "obstacleClearanceM": 0.3,
                "rowPitchM": None,
                "anchor": "lowerLeft",
                "expansionJoints": [],
                "maxBlockLengthUM": None,
                "maxBlockLengthVM": None,
                "minDistanceToOtherArraysM": 0,
                "rails": {
                    "layers": "one",
                    "perColumn": 2,
                    "topInsetM": 0.4,
                    "topOverhangM": 0.05,
                    "bottomSpacingM": 1,
                    "minSupportOverhangM": 0.06,
                    "spacingStepM": 0.01,
                    "bottomInsetM": 0.275,
                    "fixationEdgeM": 0.05,
                    "maxCantileverM": None,
                },
                "pairedWith": None,
            },
            "statics": {
                "systemMassPerModuleKg": 2.0,
                "loadedAreaM2": 10,
                "psi0Snow": None,
                "cp": {"kind": "standard"},
            },
            "parts": [
                rule(clip["id"], {"kind": "fixation"}),
                rule(clip["id"], joint, 2),
                rule(SCREW["id"], {"kind": "fixation"}, 2),
                rule(SCREW["id"], joint, 4),
                rule(BASIC_RAIL, bars),
                rule(CONNECTOR["id"], joint),
                rule(LOCK["id"], {"kind": "railPiece", "layer": "bottom"}),
                rule(CLAMP_MC, {"kind": "topRailInnerJoint"}),
                rule(CLAMP_EC, {"kind": "topRailEnd"}),
            ],
            "compatibility": {
                "supports": ["rafters"],
                "moduleLength": None,
                "moduleWidth": None,
                "coverings": ["trapezoidalSheet"],
            },
            "approval": None,
            "railOptions": [BASIC_RAIL_240, BASIC_RAIL_595],
        },
    )


def main():
    data = json.loads(PATH.read_text(encoding="utf-8"))
    new = [SCREW, CONNECTOR, LOCK]
    systems = []
    for sheet, n_rk, v_rk in SHEETS:
        if n_rk is None:
            uplift, parallel = 0.49, 1.31
        else:
            uplift, parallel = round(n_rk / GAMMA_M, 2), round(v_rk / GAMMA_M, 2)
        capacity = {
            "upliftKn": uplift,
            "pressureKn": uplift,
            "parallelKn": parallel,
            "combined": True,
        }
        clip = part(f"BasicClip, {sheet}", "1001164", 0.0306, 1,
                    {"kind": "fixation", "capacity": capacity})
        new.append(clip)
        systems.append(system(sheet, clip))
    ids = {c["id"] for c in new + systems}
    kept = [c for c in data["components"] if c["id"] not in ids]
    parts = [c for c in kept if c["spec"]["family"] != "mountingSystem"]
    others = [c for c in kept if c["spec"]["family"] == "mountingSystem"]
    data["components"] = parts + new + others + systems
    data["_about"] = ABOUT
    PATH.write_text(json.dumps(data, indent=1, ensure_ascii=False) + "\n", encoding="utf-8", newline="\n")
    print(f"{len(new)} parts, {len(systems)} systems")


if __name__ == "__main__":
    main()
