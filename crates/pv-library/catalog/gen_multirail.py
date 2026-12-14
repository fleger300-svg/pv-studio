"""Adds the K2 MultiRail system (trapezoidal sheets, short rails under the clamps) to
structures.json.

Source: K2 Base report Ström (La Chaux-de-Fonds, 27.10.2026, steel S235 0.80 mm, crests 300 mm
apart): a MultiRail 15 under each module clamp ("2 x 150/3": two clamps per module edge, 150 mm
rail, 3 screws), screwed with 3 thread-forming metal screws 6x25 (1.11 kN uplift, 0.95 kN shear
each; pressure not checked), the force of a clamp being half a module each side. Material list
of that report to the unit: 168 MultiRail 15 and 504 screws for 112 MC + 56 EC. System weight
0.70 kg per module, as K2 Base prints it. Only that sheet is known: other sheets need their K2
values. Ids are fixed (uuid v8 from the model name): re-running gives the same file.

    python crates/pv-library/catalog/gen_multirail.py
"""

import json
import pathlib

from gen_basicclip import ABOUT, CLAMP_EC, CLAMP_MC, component, part, rule

PATH = pathlib.Path(__file__).with_name("structures.json")

SECTION = {
    "name": "K2 MultiRail",
    "areaCm2": 2.16,
    "iyCm4": 2.66,
    "izCm4": 4.74,
    "wyCm3": 1.65,
    "wzCm3": 2.43,
    # Not printed by K2 Base (the short rails do not span): those of SingleRail 36.
    "f0Mpa": 200.0,
    "gammaM1": 1.1,
    "eMpa": 70000.0,
    "deflectionLimitM": 0.011925,
}

RAIL = part("MultiRail 15", "2004868", 0.0887, 1,
            {"kind": "rail", "stock_length_m": 0.15, "section": SECTION})
SCREW = part("Thread-forming metal screw 6x25, steel 0.80 mm", "1005207", 0.006, 1, {
    "kind": "fixation",
    "capacity": {"upliftKn": 1.11, "pressureKn": 1.11, "parallelKn": 0.95, "combined": True},
})

SYSTEM = component(
    "MultiRail 15, steel 0.80 mm",
    "",
    {
        "family": "mountingSystem",
        "structure": {
            "kind": "crossRail",
            "top_rail": RAIL["id"],
            "bottom_rail": RAIL["id"],
            "checked_fixation": SCREW["id"],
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
                "topOverhangM": 0.0,
                "bottomSpacingM": 1,
                "minSupportOverhangM": 0.06,
                "spacingStepM": 0.01,
                "bottomInsetM": 0.275,
                "fixationEdgeM": 0.0,
                "maxCantileverM": None,
                "atClamps": True,
            },
            "pairedWith": None,
        },
        "statics": {
            "systemMassPerModuleKg": 0.7,
            "loadedAreaM2": 10,
            "psi0Snow": None,
            "cp": {"kind": "standard"},
        },
        "parts": [
            rule(RAIL["id"], {"kind": "fixation"}),
            rule(SCREW["id"], {"kind": "fixation"}, 3),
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
        "railOptions": [],
    },
)


def main():
    data = json.loads(PATH.read_text(encoding="utf-8"))
    new = [RAIL, SCREW]
    ids = {c["id"] for c in new + [SYSTEM]}
    kept = [c for c in data["components"] if c["id"] not in ids]
    parts = [c for c in kept if c["spec"]["family"] != "mountingSystem"]
    others = [c for c in kept if c["spec"]["family"] == "mountingSystem"]
    data["components"] = parts + new + others + [SYSTEM]
    data["_about"] = ABOUT
    PATH.write_text(json.dumps(data, indent=1, ensure_ascii=False) + "\n", encoding="utf-8", newline="\n")
    print(f"{len(new)} parts, 1 system")


if __name__ == "__main__":
    main()
