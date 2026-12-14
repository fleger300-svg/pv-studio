"""Adds the K2 SingleRail systems on hanger bolts (corrugated roofs) to structures.json, and
declares the coverings of the tile-hook systems.

Hanger bolts (« Stockschraube Climber Set ») go through the crest of a corrugated sheet into a
wooden purlin or rafter. Design resistances as printed by K2 Base:
- M10x180, 67 mm screwed into wood, waves 51 mm high (report Schär, Safenwil, 20.10.2026):
  uplift 3.89, pressure 3.02, parallel 0.55 kN;
- M10x200, 40 mm screwed into wood, waves 70 mm high (reports Grieder, Ramlinsburg, and
  Haines, Richterswil, 2026): uplift 2.32, pressure 1.81, parallel 0.44 kN.
The axial values follow the screw-in depth (3.89 / 67 = 2.32 / 40 = 0.058 kN/mm) and the
parallel one the lever arm, wave height + 28 mm adapter plate (0.55 x 79 = 0.44 x 98 = 43 N.m):
another roof needs its own values.

Quantities (report Schär): one Climber Set per fixation, SingleRail 36 for both layers in
4.80 m bars (1 cm lost per cut), a SingleRail Climber Set 36/50 per crossing, rail connectors,
MC / EC clamps. Mass of the system per module: 6.4 kg (report Schär). Ids are fixed (uuid v8
from the model name): re-running gives the same file.

    python crates/pv-library/catalog/gen_hangerbolt.py
"""

import json
import pathlib

from gen_basicclip import CLAMP_EC, CLAMP_MC, PATH, component, part, rule, seed

SINGLE_RAIL = seed(0x0102)
CLIMBER = seed(0x0103)
SINGLE_RAIL_OPTION = seed(0x010D)
RAIL_CONNECTOR = "deb4d094-e8c3-82d1-9544-cb4e76fb9788"

# (model, article, mass kg, uplift, pressure, parallel, note)
BOLTS = [
    ("Stockschraube Climber Set M10x180", "2003272", 0.222, 3.89, 3.02, 0.55, "67 mm in wood, waves 51 mm"),
    ("Stockschraube Climber Set M10x200", "2003273", 0.235, 2.32, 1.81, 0.44, "40 mm in wood, waves 70 mm"),
]

HOOK_COVERINGS = ["tiles", "slates", "other"]


def system(bolt, note):
    bars = {"kind": "railBars", "stock_length_m": 4.8, "kerf_m": 0.01}
    joint = {"kind": "railJoint", "stock_length_m": 4.8}
    model = bolt["model"].replace("Stockschraube Climber Set", "SingleRail 36 Stockschraube")
    return component(
        f"{model} ({note}) 2 layers",
        "",
        {
            "family": "mountingSystem",
            "structure": {
                "kind": "crossRail",
                "top_rail": SINGLE_RAIL,
                "bottom_rail": SINGLE_RAIL,
                "checked_fixation": bolt["id"],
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
                "maxBlockLengthUM": 17.6,
                "maxBlockLengthVM": 17.6,
                "minDistanceToOtherArraysM": 0,
                "rails": {
                    "layers": "two",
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
                "systemMassPerModuleKg": 6.4,
                "loadedAreaM2": 10,
                "psi0Snow": None,
                "cp": {"kind": "standard"},
            },
            "parts": [
                rule(bolt["id"], {"kind": "fixation"}),
                rule(SINGLE_RAIL, {**bars, "layer": "top"}),
                rule(RAIL_CONNECTOR, {**joint, "layer": "top"}),
                rule(SINGLE_RAIL, {**bars, "layer": "bottom"}),
                rule(RAIL_CONNECTOR, {**joint, "layer": "bottom"}),
                rule(CLIMBER, {"kind": "climber"}),
                rule(CLAMP_MC, {"kind": "topRailInnerJoint"}),
                rule(CLAMP_EC, {"kind": "topRailEnd"}),
            ],
            "compatibility": {
                "supports": ["rafters"],
                "moduleLength": None,
                "moduleWidth": None,
                "coverings": ["corrugatedFibreCement"],
            },
            "approval": None,
            "railOptions": [SINGLE_RAIL_OPTION],
        },
    )


def main():
    data = json.loads(PATH.read_text(encoding="utf-8"))
    new, systems = [], []
    for model, article, mass, uplift, pressure, parallel, note in BOLTS:
        capacity = {"upliftKn": uplift, "pressureKn": pressure, "parallelKn": parallel}
        bolt = part(model, article, mass, 1, {"kind": "fixation", "capacity": capacity})
        new.append(bolt)
        systems.append(system(bolt, note))
    ids = {c["id"] for c in new + systems}
    kept = [c for c in data["components"] if c["id"] not in ids]
    for c in kept:
        spec = c["spec"]
        if spec["family"] == "mountingSystem" and "SingleHook" in c["model"]:
            spec["compatibility"]["coverings"] = HOOK_COVERINGS
    parts = [c for c in kept if c["spec"]["family"] != "mountingSystem"]
    others = [c for c in kept if c["spec"]["family"] == "mountingSystem"]
    data["components"] = parts + new + others + systems
    data["_about"] = (
        "K2 SingleRail on tile hooks (1 and 2 layers): article data and design resistances as "
        "printed in K2 Base reports, quantity rules checked on 112 roof zones. K2 BasicRail 22 on "
        "BasicClips (trapezoidal sheets): resistances of the DIBt approval Z-14.4-603 / 1.33, "
        "quantity rules of the K2 Base report Feller (gen_basicclip.py). K2 SingleRail on hanger "
        "bolts (corrugated roofs on purlins or rafters): resistances and quantities of the K2 "
        "Base reports Schär, Grieder and Haines (gen_hangerbolt.py). Unverified until reviewed. "
        "No prices."
    )
    PATH.write_text(json.dumps(data, indent=1, ensure_ascii=False) + "\n", encoding="utf-8", newline="\n")
    print(f"{len(new)} parts, {len(systems)} systems")


if __name__ == "__main__":
    main()
