"""Adds the K2 D-Dome 6.10 Classic LS on BasicRail 22 fixed by BasicClips (no ballast) to
structures.json.

Read from the K2 Base report STEP Orbe (3.2.121.1, 16.12.2026), zone 1: 504 modules
LR7-60HVH-545M, trapezoidal steel sheet S235 0.50 mm, crests 207 mm apart, module tilt 7.6°,
mounting system 4.10 kg per module. Quantity rules, all checked against its article list:

- every pair stands alone (no middle clamp): Peak = SD = 2 per module, DomeClamp EC = MK2 =
  M8x20 = 4 per module (1008 / 1008 / 2016 / 2016 / 2016);
- each row of a block has its own two BasicRail 22 (248 rails = 248 BasicLocks), bought in
  4.80 m bars, a Dome FlatConnector per joint (242);
- a BasicClip on the first and last crest under each rail and on every 4th crest between,
  plus one per rail joint (1881 + 242 = 2123 counted, K2 2131: the plans place some rails over
  one more crest); 2 screws 6x38 per clip.

The clip spacing (every 4th crest) is the one K2 drew for this roof (wind 0.9 kN/m², 8 m, CC2,
utilisation 76 % in suction): the K2 report of each project must confirm it. Ids are fixed
(uuid v8 from the model name): re-running gives the same file.

    python crates/pv-library/catalog/gen_ddome_clip.py
"""

import hashlib
import json
import pathlib
import uuid

PATH = pathlib.Path(__file__).with_name("structures.json")


def seed(n):
    return str(uuid.UUID(int=0x0193_0000_0000_7000_8000_0000_0000_0000 | n))


# Parts of the base catalogue (pv_model::component::presets).
PEAK = seed(0x0106)
SD = seed(0x0107)
CLAMP_EC = seed(0x0109)
MK2 = seed(0x010A)
BOLT = seed(0x010B)
BASIC_RAIL = seed(0x010E)
BASIC_RAIL_240 = seed(0x010F)
BASIC_RAIL_595 = seed(0x0110)
FLAT_CONNECTOR = seed(0x0111)


def fixed_id(name):
    b = bytearray(hashlib.sha256(("pv-studio catalogue " + name).encode()).digest()[:16])
    b[6] = (b[6] & 0x0F) | 0x80  # version 8
    b[8] = (b[8] & 0x3F) | 0x80  # RFC 4122 variant
    return str(uuid.UUID(bytes=bytes(b)))


# Parts of gen_basicclip.py (the clip on steel 0.50 mm, as at Orbe).
CLIP = fixed_id("BasicClip, steel 0.50 mm")
SCREW = fixed_id("Thread-forming metal screw 6x38")
LOCK = fixed_id("BasicRail BasicLock 22 Set")

MODEL = "D-Dome 6.10 Classic LS (BasicRail) on BasicClip"


def rule(part_id, driver, per=1):
    return {"part": part_id, "driver": driver, "per": per}


def system():
    bars = {"kind": "railBars", "layer": "bottom", "stock_length_m": 4.8, "kerf_m": 0.01}
    joint = {"kind": "railJoint", "layer": "bottom", "stock_length_m": 4.8}
    module = {"kind": "module"}
    return {
        "id": fixed_id(MODEL),
        "revision": 1,
        "manufacturer": "K2 Systems",
        "model": MODEL,
        "articleNo": "",
        "label": "K2 Systems " + MODEL,
        "descriptions": {},
        "source": "import",
        "verified": False,
        "spec": {
            "family": "mountingSystem",
            "structure": {
                "kind": "crestClipped",
                "clips": {
                    "moduleTiltDeg": 7.6,
                    "everyCrests": 4,
                    "source": "K2 Base report STEP Orbe, 16.12.2026",
                },
            },
            "defaults": {
                "boundaryUv": [],
                "moduleGapUM": 0,
                "moduleGapVM": 0,
                "block": None,
                "edgeSetbackM": 0,
                "edgeSetbacks": [],
                "obstacleClearanceM": 0,
                "rowPitchM": None,
                "anchor": "lowerLeft",
                "expansionJoints": [],
                "maxBlockLengthUM": None,
                "maxBlockLengthVM": None,
                "minDistanceToOtherArraysM": 0,
                "rails": None,
                "pairedWith": None,
            },
            "statics": {
                "systemMassPerModuleKg": 4.1,
                "loadedAreaM2": 10,
                "psi0Snow": None,
                "cp": {"kind": "standard"},
            },
            "parts": [
                rule(PEAK, module, 2),
                rule(MK2, module, 4),
                rule(BOLT, module, 4),
                rule(SD, module, 2),
                rule(BASIC_RAIL, bars),
                rule(FLAT_CONNECTOR, joint),
                rule(CLIP, {"kind": "fixation"}),
                rule(CLIP, joint),
                rule(SCREW, {"kind": "fixation"}, 2),
                rule(SCREW, joint, 2),
                rule(CLAMP_EC, module, 4),
                rule(LOCK, {"kind": "railPiece", "layer": "bottom"}),
            ],
            "compatibility": {
                "supports": ["rafters"],
                "moduleLength": None,
                "moduleWidth": None,
                "coverings": ["trapezoidalSheet"],
            },
            "approval": None,
            "railOptions": [BASIC_RAIL_240, BASIC_RAIL_595],
            "section": {
                "baseHeightM": 0.022,
                "lowEdgeM": 0.068,
                "source": "K2 data sheet D-Dome 6.10 Classic 07-481-08",
            },
        },
    }


def main():
    data = json.loads(PATH.read_text(encoding="utf-8"))
    ids = {c["id"] for c in data["components"]}
    for needed in (CLIP, SCREW, LOCK):
        assert needed in ids, "run gen_basicclip.py first"
    new = system()
    data["components"] = [c for c in data["components"] if c["id"] != new["id"]] + [new]
    if "D-Dome" not in data["_about"]:
        data["_about"] += (
            " K2 D-Dome 6.10 Classic LS on BasicRail 22 fixed by BasicClips (no ballast): "
            "K2 Base report STEP Orbe (gen_ddome_clip.py)."
        )
    PATH.write_text(json.dumps(data, indent=1, ensure_ascii=False) + "\n", encoding="utf-8", newline="\n")
    print("1 system")


if __name__ == "__main__":
    main()
