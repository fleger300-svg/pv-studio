"""Adds the datasheets of the Tech Team folder (SharePoint "02. Engineering/3. Datasheet's",
read 16.12.2026) that the catalogue did not cover yet: Fronius Tauro, Sungrow PowerKeeper
ST050-250CF, LONGi Hi-MO X10 Anti-Glare, Swisspearl Sunskin Facade Flat, fall protection
(FPS Concept table, ABS-Lock SYS-K2), carports and other brands' mounting systems.

Every value is as printed in the data sheet named in `datasheetRef`; nothing is estimated.
Prices printed in some files (FPS table) are left out: the catalogue carries no prices.
Mounting systems without the manufacturer's wind data enter as `mountingStructure`
equipment (reference data), never as systems the statics would compute.

Ids are fixed (uuid v8 from manufacturer and model): re-running gives the same files.

    python crates/pv-library/catalog/gen_sharepoint_2026_12.py
"""

import hashlib
import json
import pathlib
import uuid

DIR = pathlib.Path(__file__).parent


def fixed_id(name):
    b = bytearray(hashlib.sha256(("pv-studio catalogue " + name).encode()).digest()[:16])
    b[6] = (b[6] & 0x0F) | 0x80  # version 8
    b[8] = (b[8] & 0x3F) | 0x80  # RFC 4122 variant
    return str(uuid.UUID(bytes=bytes(b)))


def component(manufacturer, model, spec, article=""):
    return {
        "id": fixed_id(manufacturer + " " + model),
        "revision": 1,
        "manufacturer": manufacturer,
        "model": model,
        "articleNo": article,
        "label": f"{manufacturer} {model}",
        "descriptions": {},
        "source": "import",
        "verified": False,
        "spec": spec,
    }


def details(ref, notes, **extra):
    d = {"communication": extra.pop("communication", []), "datasheetRef": ref, "notes": notes}
    d.update(extra)
    return d


def prop(name, value, unit=None):
    if isinstance(value, str):
        return {"name": name, "value": {"kind": "text", "value": value}}
    return {"name": name, "value": {"kind": "number", "value": value, "unit": unit or ""}}


def equipment(manufacturer, model, kind, props, ref, notes, compatible=(), **extra):
    return component(
        manufacturer,
        model,
        {
            "family": "equipment",
            "kind": kind,
            "properties": props,
            "compatibleWith": list(compatible),
            "details": details(ref, notes, **extra),
        },
    )


# --- Inverters ------------------------------------------------------------------------------

TAURO_REF = "krannich_inv_fronius_tauro_eco_50_3_p_99_3_p_100_3_p__datasheet_V06_2024_07_eng.pdf"


def tauro(model, power, mass, euro, trackers, idc, isc, umin, ustart, mppt_min, mppt_max, pdc):
    return component(
        "Fronius",
        model,
        {
            "family": "inverter",
            "kind": "string",
            "ac": {
                "phases": 3,
                "nominalPowerW": power,
                "maxApparentPowerVa": power,
                "nominalVoltageV": 400,
                "maxCurrentA": round(power / 400 / 3**0.5, 1),
            },
            "dc": {
                "maxVoltageV": 1000,
                "startVoltageV": ustart,
                "minVoltageV": umin,
                "mpptMinV": mppt_min,
                "mpptMaxV": mppt_max,
                "maxPowerW": pdc,
                "maxPowerBasis": "max_pv_generator_wp",
                "maxCurrentTotalA": idc,
                "maxShortCircuitCurrentTotalA": isc,
                "trackers": trackers,
            },
            "optimizerRequired": False,
            "compatibleOptimizers": [],
            "maxEfficiencyPct": 98.5,
            "euroEfficiencyPct": euro,
            "details": details(
                TAURO_REF,
                [
                    "Fiche Krannich V06 2024-07 : Tauro (3 MPPT) et Tauro ECO (1 MPPT, 2 entrées PV).",
                    "Courant AC imprimé : 72.5 A (50 kW) / 144.9 A (100 kW) à 400 V.",
                    "Raccordement AC 35–240 mm² (50 kW) ou 70–240 mm² (99.99/100 kW), Al et Cu ; DC 25–95 mm².",
                    "Plage MPP utile ECO : 580 V (à 230 V réseau réel) ; recommandation de dimensionnement Umpp min 600 V.",
                    "Consommation de nuit < 16 W ; installation intérieure et extérieure (soleil direct admis).",
                ],
                series="Tauro",
                ipRating="IP65",
                massKg=mass,
                dimensionsMm=[1109, 755, 346],
                operatingTempMinC=-40,
                operatingTempMaxC=65,
                communication=["Fronius Solar.web", "Modbus"],
            ),
        },
    )


INVERTERS = [
    tauro(
        "Tauro 50-3-P",
        50000,
        92,
        98.3,
        [
            {"inputs": 1, "maxCurrentA": 36, "maxShortCircuitCurrentA": 72},
            {"inputs": 1, "maxCurrentA": 36, "maxShortCircuitCurrentA": 72},
            {"inputs": 1, "maxCurrentA": 72, "maxShortCircuitCurrentA": 125},
        ],
        134,
        240,
        200,
        200,
        400,
        870,
        75000,
    ),
    tauro(
        "Tauro ECO 50-3-P",
        50000,
        74,
        98.2,
        [{"inputs": 2, "maxCurrentA": 87.5, "maxShortCircuitCurrentA": 178}],
        87.5,
        178,
        580,
        650,
        580,
        930,
        75000,
    ),
    tauro(
        "Tauro ECO 99-3-P",
        99990,
        103,
        98.2,
        [{"inputs": 2, "maxCurrentA": 175, "maxShortCircuitCurrentA": 250}],
        175,
        250,
        580,
        650,
        580,
        930,
        150000,
    ),
    tauro(
        "Tauro ECO 100-3-P",
        100000,
        103,
        98.2,
        [{"inputs": 2, "maxCurrentA": 175, "maxShortCircuitCurrentA": 250}],
        175,
        250,
        580,
        650,
        580,
        930,
        150000,
    ),
]

# --- Batteries ------------------------------------------------------------------------------

BATTERIES = [
    component(
        "Sungrow",
        "PowerKeeper ST050-250CF",
        {
            "family": "battery",
            "chemistry": "LFP",
            "coupling": "dc",
            "moduleModel": "STC12.5",
            "moduleUsableKwh": 12.48,
            "moduleNominalKwh": 12.48,
            "minModules": 4,
            "maxModulesPerStack": 5,
            "maxStacks": 4,
            "power": {"kind": "currentLimited", "max_current_a": 162.5},
            "configurations": [
                {"modules": 4, "usableKwh": 49.9},
                {"modules": 5, "usableKwh": 62.4},
                {"modules": 6, "usableKwh": 74.9},
                {"modules": 8, "usableKwh": 99.8},
                {"modules": 12, "usableKwh": 149.8},
                {"modules": 16, "usableKwh": 199.7},
                {"modules": 20, "usableKwh": 249.6},
            ],
            "depthOfDischargePct": 100,
            "location": "both",
            "massKgPerModule": 90,
            "compatibleInverters": ["Sungrow SH50CX", "Sungrow SH80CX", "Sungrow SH125CX"],
            "details": details(
                "EN_DS_ST050-250CF_Datasheet_V4_EN.pdf",
                [
                    "Fiche « Preliminary » V4 : PowerKeeper modulaire C&I, packs STC12.5 de 12.48 kWh (LFP 3.2 V), tension pack 32.4–43.8 V.",
                    "Piles de 3 à 5 packs (37.4 / 49.9 / 62.4 kWh ; 340 / 430 / 520 kg ; 800 × 1297…1837 × 405 mm). Une pile de 3 packs ne fonctionne pas seule : minimum 49.9 kWh.",
                    "Configurations types ST050CF…ST250CF imprimées (49.9 à 249.6 kWh) ; jusqu'à 4 × 250 kWh avec boîtiers de jonction SJC160-02 (1000 Vdc, 162.5 A par entrée, 200 A en sortie).",
                    "Capacité utile = nominale (25 °C, 0.25 C). Courant nominal charge/décharge 162.5 A.",
                    "Couplage DC aux onduleurs hybrides SH-CX (même dossier « New sungrow products 2026-2027 ») : compatibilité non imprimée sur la fiche, à confirmer.",
                    "Extinction aérosol, détecteur de fumée, soupape d'explosion ; IP66, C5 ; 60 dB(A) à 1 m ; altitude max. 3000 m.",
                ],
                ipRating="IP66",
                dimensionsMm=[800, 270, 405],
                operatingTempMinC=-20,
                operatingTempMaxC=55,
            ),
        },
    ),
]

# --- Modules --------------------------------------------------------------------------------

ANTI_GLARE = [
    # pmax, voc, isc, vmp, imp, efficiency
    (475, 40.18, 15.03, 33.16, 14.33, 23.3),
    (480, 40.29, 15.13, 33.28, 14.43, 23.5),
    (485, 40.40, 15.23, 33.40, 14.53, 23.8),
    (490, 40.52, 15.33, 33.51, 14.63, 24.0),
    (495, 40.64, 15.43, 33.62, 14.73, 24.3),
]


def anti_glare(p, voc, isc, vmp, imp, eff):
    return component(
        "LONGi",
        f"LR7-54HVB-{p}M Anti-Glare",
        {
            "family": "module",
            "lengthM": 1.8,
            "widthM": 1.134,
            "thicknessM": 0.03,
            "massKg": 21.6,
            "electrical": {
                "pmaxW": p,
                "vocV": voc,
                "iscA": isc,
                "vmppV": vmp,
                "imppA": imp,
                "tempCoeffPmaxPctPerK": -0.26,
                "tempCoeffVocPctPerK": -0.2,
                "tempCoeffIscPctPerK": 0.05,
                "maxSystemVoltageV": 1500,
            },
            "details": {
                "kind": "framed",
                "series": "Hi-MO X10 EcoLife Anti-Glare (LR7-54HVB)",
                "cellType": "n-type BC (TaiRay wafer)",
                "cellCount": 108,
                "bifacial": False,
                "efficiencyPct": eff,
                "maxSeriesFuseA": 25,
                "nominalOperatingTempC": 45,
                "operatingTempMinC": -40,
                "operatingTempMaxC": 85,
                "testLoadFrontPa": 5400,
                "testLoadBackPa": 2400,
                "hailClass": "VKF HW4 (40 mm)",
                "fireClass": "IEC Class C",
                "warrantyProductYears": 30,
                "warrantyPowerYears": 30,
                "degradationFirstYearPct": 1,
                "degradationAnnualPct": 0.35,
                "datasheetRef": "DB_EN_LONGi_EcoLife_Anti-Glare_LR7-54HVB_475-495M.pdf",
                "notes": [
                    "Variante anti-éblouissement : verre haute transparence à faible réflexion, pour aéroports, routes et voisinage sensible.",
                    "Valeurs électriques identiques au Hi-MO X10 LR7-54HVB du même nom (fiche BGV02 20250916) ; cadre noir anodisé.",
                    "Garantie puissance : 99 % an 1, 88.85 % à 30 ans.",
                ],
            },
        },
    )


FACADE_FLAT = [
    # format, length, cells, pmax, voc, isc, vmp, imp, set mass (horizontal)
    ("XL", 1.94, 80, 305, 28.68, 12.75, 24.93, 12.23, 31.6),
    ("L", 1.38, 56, 215, 20.08, 12.75, 17.45, 12.23, 22.0),
    ("M", 1.01, 40, 150, 14.34, 12.75, 12.18, 12.23, 17.7),
]


def facade_flat(fmt, length, cells, p, voc, isc, vmp, imp, mass):
    return component(
        "Swisspearl",
        f"Sunskin Facade Flat {fmt} Black SB 261",
        {
            "family": "module",
            "lengthM": length,
            "widthM": 0.78,
            "thicknessM": 0.0091,
            "massKg": mass,
            "electrical": {
                "pmaxW": p,
                "vocV": voc,
                "iscA": isc,
                "vmppV": vmp,
                "imppA": imp,
                "tempCoeffPmaxPctPerK": -0.32,
                "tempCoeffVocPctPerK": -0.25,
                "tempCoeffIscPctPerK": 0.045,
                "maxSystemVoltageV": 1000,
            },
            "details": {
                "kind": "integratedRoof",
                "series": "Sunskin Facade Flat (couleur satinée)",
                "cellType": "M10 TOPCon demi-cellule 182 x 91 mm",
                "cellCount": cells,
                "efficiencyPct": round(p / (length * 0.78) / 10, 1),
                "maxSeriesFuseA": 15,
                "datasheetRef": "Datenblatt Sunskin Facade Flat TC_farbig sat_fr.pdf",
                "notes": [
                    "Module de façade sans cadre (verre avant satiné), posé sur le système invisible Sigma 8 pro, à la verticale ou à l'horizontale.",
                    "Couleur Black SB 261 ; la fiche imprime aussi Black SM 262, Anthracite, Amber, Sandstone, Jade, Crystal, Azurite, Granite (puissances plus basses) : à créer au besoin.",
                    f"Masse = set de modules sous-construction incluse, pose horizontale ({mass} kg) ; la pose verticale pèse un peu plus.",
                    "Coefficients de température imprimés décalés dans le texte : rapprochés de ceux de la Sunskin Roof Lap (même cellule).",
                    "Rendement calculé sur 780 mm de largeur extérieure (non imprimé).",
                ],
            },
        },
    )


MODULES = [anti_glare(*v) for v in ANTI_GLARE] + [facade_flat(*v) for v in FACADE_FLAT]

# --- Fall protection ------------------------------------------------------------------------

FPS = "1. Tableau produits.pdf"
FPS_NOTE = "Tableau FPS Concept (fourniture et pose) ; prix non repris dans le catalogue."


def safety(manufacturer, model, use, description, spacing=None, remark=None, ref=FPS, notes=()):
    props = [prop("use", use), prop("description", description)]
    if spacing:
        props.append(prop("max_spacing", spacing))
    if remark:
        props.append(prop("remark", remark))
    return equipment(manufacturer, model, "safetyLine", props, ref, [FPS_NOTE, *notes] if ref == FPS else list(notes))


SAFETY = [
    safety("Innotech", "SOPV-EAP", "sur châssis solaire K2", "Point d'ancrage individuel bridé sur châssis solaire K2", "5 m (hauteur < 6.25 m) / 7.50 m (hauteur > 6.25 m)", "Espace minimum de 15 cm et attestation du lestage à vos soins"),
    safety("Grün", "Toplight", "point lesté, toiture plate", "Point d'ancrage individuel lesté par gravier", "8 m pour ligne de vie", "Lestage de 80 kg/m² minimum, soit 5 cm de gravier ou 8 cm de substrat"),
    safety("Grün", "Greenline GES-3", "ligne de vie", "Kit de tendeurs d'extrémité de ligne de vie", None, "Valable pour ligne de vie Grün de 200 m maximum", ref="GREENLINE GES_3_GES_3-L_FR.pdf", notes=[FPS_NOTE]),
    safety("Grün", "GREENLINE", "ligne de vie", "Câble de ligne de vie Grün en acier inoxydable, diamètre 8 mm (au mètre linéaire)"),
    safety("Grün", "GZH-X", "ligne de vie", "Interface intermédiaire pour ligne de vie Grün (non surpassable)"),
    safety("Grün", "SEILUMLENKROLLE GSR", "ligne de vie", "Interface d'angle pour ligne de vie Grün (non surpassable)"),
    safety("Grün", "SDW-FLEX", "toiture bac acier", "Platine d'ancrage réglable", "10 m pour ligne de vie", "Entraxe compris entre 250 mm et 417 mm", ref="SDW FLEX_FR.pdf", notes=[FPS_NOTE, "Dispositif d'ancrage DIN EN 795:2012 type A et CEN/TS 16415:2017 type A, jusqu'à 4 personnes ; acier inoxydable A2, encombrement en hauteur ~100 mm."]),
    safety("Grün", "I-Klemme 250", "toiture placage (joint debout)", "Support de sécurité réglable, à pincer sur les joints du placage zinc", "6 m pour ligne de vie", "Entraxe placage compris entre 320 et 640 mm", ref="I-KLEMME 250_FR.pdf", notes=[FPS_NOTE]),
    safety("Grün", "EAP", "anneau", "Anneau d'accrochage certifié pour potelet Grün"),
    safety("Grün", "TOPGRÜN Light", "point lesté, toiture plate", "Dispositif d'ancrage lesté, posé sans percer l'étanchéité", None, None, ref="TOPGRÜN Light_FR.pdf", notes=["Notice de montage Grün ; lestage et implantation selon la notice."]),
    safety("Cleas", "Makalisse MAK-AUTOP", "toiture plate", "Garde-corps autoportants (droits ou inclinés à 15° ou 25°)", "1.50 m (norme EN 14122-3:2016)", "Emprise au sol de 150 cm"),
    safety("Cleas", "Makalisse MAK-DOM avec portillon", "toiture plate", "Garde-corps autoportants pour protection accès toiture par coupole, avec portillon", "1.50 m (norme EN 14122-3:2016)", "Emprise au sol de 60 cm"),
    safety("Cleas", "Makalisse MAK-DOM sans portillon", "toiture plate", "Garde-corps autoportants pour protection de coupole, sans portillon", "1.50 m (norme EN 14122-3:2016)", "Emprise au sol de 60 cm"),
    safety("GLAROMAT", "GLARO SL/F", "tuile (toiture en pente)", "Crochet de sécurité pour tuile mécanique / emboîtable", "5 m", "Percement de 100 mm minimum dans le chevron"),
    safety("GLAROMAT", "GLARO SL/BS", "tuile (toiture en pente)", "Crochet de sécurité pour tuile plate", "5 m", "Percement de 100 mm minimum dans le chevron"),
    safety(
        "ABS Safety",
        "ABS-Lock SYS-K2",
        "sur rails K2",
        "Point d'ancrage individuel fixé sur les rails du système K2",
        None,
        None,
        ref="ABS-Lock-SYS-K2-MoA-288.pdf",
        notes=[
            "Notice MoA 288-04 : DIN EN 795:2012 et DIN CEN/TS 16415:2017, agrément Z-14.9-688 ; documentation photo du montage obligatoire.",
        ],
    ),
]

# --- Carports -------------------------------------------------------------------------------

CARPORTS = [
    equipment(
        "K2 Systems",
        "Single Carport S520-H3",
        "carport",
        [
            prop("layout", "une rangée de places, poteaux d'un seul côté (porte-à-faux)"),
            prop("modules_across", "3 en paysage"),
            prop("roof_width_mm", "5197 - 5437"),
            prop("module_length_mm", "1720 - 1800"),
            prop("module_width_mm", "1060 - 1303"),
            prop("tilt_deg", 10, "deg"),
            prop("clearance_mm", "2109 sous le bord bas ; 2696 sous le bord haut"),
            prop("length", "selon projet, max. 100 m"),
            prop("foundation", "fondations béton, vis M20x100 10.9"),
        ],
        "k2_13-100-00_ds_0000000_Single Carport SystemData sheet.pdf",
        ["Dessin K2 13-100-00 (16.10.2024) : Carport Support/Bar S520-H3, pannes Sigma, connecteurs, embouts et plaques de contreventement."],
    ),
    equipment(
        "K2 Systems",
        "Double Carport Y520-H3",
        "carport",
        [
            prop("layout", "deux rangées de places dos à dos, poteaux centraux (forme en Y)"),
            prop("modules_across", "6 en paysage"),
            prop("roof_width_mm", "10395 - 10643"),
            prop("module_length_mm", "1720 - 1800"),
            prop("module_width_mm", "1060 - 1303"),
            prop("tilt_deg", 10, "deg"),
            prop("clearance_mm", "3604 sous la poutre ; 4240 - 4262 au bord haut"),
            prop("length", "selon projet, max. 100 m"),
            prop("foundation", "fondations béton"),
        ],
        "k2_13-101-00_ds_0000000_Douple Carport SystemData sheet.pdf",
        ["Dessin K2 13-101-00 (08.07.2024) : Carport Support/Bar Y520-H3, pannes Sigma, connecteurs, embouts et plaques de contreventement."],
    ),
    equipment(
        "PMT",
        "Carport Double",
        "carport",
        [
            prop("layout", "double rangée, construction en V sur pieux battus (sans fondation)"),
            prop("parking_spaces", "à partir de 50 places"),
            prop("roof_depth", "12.60 m à 13.0 m, longueur variable"),
            prop("load", "10 kN par voiture jusqu'à 3.0 t (choc)"),
            prop("statics", "Eurocode et annexes nationales"),
        ],
        "PMT Carport Double Produktdatenblatt (2).pdf",
        ["Valeurs indicatives du fabricant ; dimensionnement individuel toujours nécessaire. Options : évacuation des eaux, arrêt de neige, bornes de recharge."],
    ),
    equipment(
        "Premium Solarglas",
        "Solarcarport Reihenanlage",
        "carport",
        [
            prop("structure", "aluminium / acier thermolaqué"),
            prop("roof", "verre feuilleté VSG 10 mm avec cellules, ou modules en surimposition"),
            prop("snow_zone", "1 (jusqu'à 1.25 kN/m²) à 3 (jusqu'à 1.50 kN/m²)"),
            prop("depth", "5.15 / 5.85 / 5.35 m selon variante"),
        ],
        "Solarcarport Reihenanlage 2024 (2).pdf",
        ["Brochure : variantes 21 × 205 W, 24 × 205 W (verre-verre) et 15 × 370 W (modules cadrés) ; garantie 30 ans sur le verre solaire. Valeurs non contrôlées en détail."],
    ),
]

# --- Mounting systems kept as references ----------------------------------------------------


def mounting(manufacturer, model, props, ref, notes):
    return equipment(manufacturer, model, "mountingStructure", props, ref, notes)


def roof(kind):
    return prop("roof", kind)


MOUNTING = [
    mounting(
        "K2 Systems",
        "S-Dome 6.10 Classic",
        [
            roof("toit plat, orientation sud"),
            prop("tilt_deg", "8.3 - 10.4"),
            prop("low_edge_mm", 68, "mm"),
            prop("high_edge_mm", "270 - 287"),
            prop("module_length_mm", "1448 - 2390"),
            prop("module_width_mm", "950 - 1170"),
            prop("row_spacing_mm", "1150 - 2000"),
            prop("block_size", "max. 12 m × 15 m"),
            prop("parts", "Dome 6.10 Peak, Dome 6.10 SD, Dome Mat S 380, DomeClamp EC/MC, BasicRail 22, S-Dome 6.10 Windbreaker, MK2"),
        ],
        "System data sheet_S-Dome 6.10 Classic.pdf",
        ["Fiche K2 07-482-05 (05.05.2023). Statique : rapport K2 Base du projet (données de soufflerie non publiées) ; la hauteur de coupe des plans est déjà connue de l'outil."],
    ),
    mounting(
        "K2 Systems",
        "Dome Zero",
        [
            roof("toit plat, modules à plat (0°)"),
            prop("module_underside_mm", 93, "mm"),
            prop("module_top_mm", "123 - 143"),
            prop("module_length_mm", "1640 - 2390"),
            prop("module_width_mm", "950 - 1305"),
            prop("module_gap_mm", "18 - 250"),
            prop("block_size", "max. 16 m × 12 m"),
            prop("parts", "BasicRail 2.25 / 3.3 / 4.4 / 5.5 m, Dome Zero Peak, Dome Mat S 380, DomeClamp EC/MC, Dome FlatConnector"),
        ],
        "System data sheet_Dome Zero.pdf",
        ["Fiche K2 07-350-04 (19.04.2023) ; module au ras de l'extrémité du rail."],
    ),
    mounting(
        "K2 Systems",
        "D-Dome 6.10 Classic LS",
        [
            roof("toit plat, est-ouest, modules sur le grand côté"),
            prop("tilt_deg", "8.3 - 10"),
            prop("module_length_mm", "approx. 1562 - 2390"),
            prop("eave_gap_mm", "approx. 140 - 450"),
            prop("parts", "Dome 6.10 Peak, SingleRail 36 light, DomeClamp, MK2"),
        ],
        "System data sheet_D-Dome 6.10 Classic LS.pdf",
        ["Variante LS du D-Dome (sur SingleRail 36 light) ; le D-Dome Classic sur BasicRail 22 est le système calculé de la bibliothèque."],
    ),
    mounting(
        "K2 Systems",
        "D-Dome 6.10 Classic on PE-Plate",
        [
            roof("toit plat, est-ouest, sur plaques PE"),
            prop("tilt_deg", "8.3 - 10"),
            prop("ridge_mm", "approx. 2086 - 2843"),
            prop("parts", "Dome 6.10 Peak, BasicRail 22, PE-Plate, MK2, CableManager"),
        ],
        "System data sheet_D-Dome 6.10 Classic_PE.pdf",
        ["Variante du D-Dome posée sur plaques PE (répartition de charge)."],
    ),
    mounting(
        "K2 Systems",
        "GreenRoof 10° S-Form",
        [
            roof("toiture végétalisée, sud"),
            prop("tilt_deg", 10, "deg"),
            prop("module_width_mm", "950 - 1350 (paysage)"),
            prop("beam_length_mm", 1000, "mm"),
            prop("parts", "GreenRoof Foot, GreenRoof Brace 332 / 480 / 831.5, GreenRoof Beam 1000, TiltUp Vento Foot"),
        ],
        "0000000_GreenRoof 10 S-Form Landscape_ds.pdf",
        ["Fiche K2 07-289-02 (13.12.2023) ; lestage par le substrat selon rapport K2."],
    ),
    mounting(
        "K2 Systems",
        "GreenRoof 10° A-Form",
        [
            roof("toiture végétalisée, est-ouest"),
            prop("tilt_deg", 10, "deg"),
            prop("module_width_mm", "950 - 1350 (paysage)"),
            prop("block_size", "max. 16 m"),
        ],
        "greenroof_vento_data_sheet.pdf",
        ["Fiche K2 07-290-02 (13.12.2023)."],
    ),
    mounting(
        "K2 Systems",
        "GreenRoof 15° V-Form",
        [
            roof("toiture végétalisée"),
            prop("tilt_deg", 15, "deg"),
            prop("module_width_mm", "950 - 1350 (paysage)"),
            prop("parts", "GreenRoof Foot, GreenRoof Brace 332 / 558 / 831.5, GreenRoof Beam 1000"),
        ],
        "0000000_GreenRoof 15 V-Form Landscape_ds.pdf",
        ["Fiche K2 07-297-02 (18.12.2023)."],
    ),
    mounting(
        "K2 Systems",
        "TiltUp Vento",
        [
            roof("toit plat, sud, lesté"),
            prop("orientation", "paysage (une rangée, AddOn) ou portrait"),
            prop("edge_distance_mm", 600, "mm"),
        ],
        "TiltUp-Vento-assembly-en.pdf",
        ["Notice de montage : lestage selon le rapport statique K2 du projet (zone intérieure à lestage réduit)."],
    ),
    mounting(
        "K2 Systems",
        "MultiAngle",
        [
            roof("toit plat (pente ≤ 5°) ou sol, angle libre"),
            prop("tilt", "réglable en coupant les jambes (table de la notice)"),
            prop("edge_distance_mm", 500, "mm"),
            prop("thermal_separation", "tous les 24.4 m max."),
        ],
        "MA_MultiAngle_en.pdf",
        ["Fixation mécanique obligatoire au-delà de 3° de pente de toit ; couple des pinces 16 Nm."],
    ),
    mounting(
        "K2 Systems",
        "GS-Rack",
        [roof("sol / toit plat, structure triangulée (pente 1 / pente 2)")],
        "GS-Rack-assembly-fr-v1-ta2.pdf",
        ["Notice de montage FR v1 ; charges de neige et de vent par configuration dans la notice."],
    ),
    mounting(
        "K2 Systems",
        "WallPV CarrierRail + InsertionRail 2.0",
        [
            roof("façade"),
            prop("module_frame_mm", "30 / 40"),
            prop("insertion_rail_distance", "longueur module + 13.5 mm"),
            prop("cross_connector_distance", "longueur module − 108 mm"),
        ],
        "System data sheet_CarrierRail und InsertionRail 2.0_Portrait.pdf",
        ["Fiche K2 14-024-01 (24.05.2024), portrait ; variante paysage dans le même dossier. Fixation selon ETA-10/200 (TerraGrif optionnel)."],
    ),
    mounting(
        "K2 Systems",
        "WallPV FacadeRail + InsertionRail 2.0",
        [
            roof("façade"),
            prop("module_frame_mm", "30 / 40"),
            prop("insertion_rail_distance", "longueur module + 13.5 mm"),
        ],
        "System data sheet_Fassade K2 FacadeRail und InsertionRail_Portrait.pdf",
        ["Fiche K2 (24.05.2024), portrait ; variante paysage dans le même dossier."],
    ),
    mounting(
        "K2 Systems",
        "WallPV MultiRail + Facade Clamp",
        [
            roof("façade"),
            prop("module_frame_mm", "30 - 40"),
            prop("module_support_distance", "largeur module + 23.6 mm"),
            prop("parts", "MultiRail 25 L, K2 Facade Module Support, K2 Facade Clamp MC 25-40 Set, MK2"),
        ],
        "System Data sheet_MultiRail und K2 Fasade Clamp.pdf",
        ["Fiche K2 (05.06.2024)."],
    ),
    mounting(
        "K2 Systems",
        "WallPV MultiRail W",
        [
            roof("façade, modules inclinés à 15°"),
            prop("tilt_deg", 15, "deg"),
            prop("block_size", "max. 21 m"),
            prop("parts", "MultiRail W, RDS-CA, InsertionRail 2.0, MK2"),
        ],
        "System data sheet_Fassade K2 MultiRail W_Portrait_Systemdatenblatt.pdf",
        ["Fiche K2 WallPV MultiRail W, portrait ; variante paysage dans le même dossier."],
    ),
    mounting(
        "novotegra",
        "Toit plat III Est-Ouest",
        [
            roof("toit plat, est-ouest, lesté"),
            prop("tilt_deg", 10, "deg"),
            prop("orientation", "paysage"),
            prop("module_frame_mm", "30 - 42"),
            prop("parts", "élément de base est-ouest, support de module 10°, kit de connecteurs est-ouest, bac de lestage 530 mm, rallonges de rail de lestage 650 / 1150 mm"),
        ],
        "Fiche-technique-Toit-plat-III-Est-Ouest-novotegra.pdf",
        ["Fiche technique février 2023 ; aérodynamique testée en soufflerie, lestage selon l'outil de calcul du fabricant."],
    ),
    mounting(
        "novotegra",
        "Green Roof",
        [
            roof("toiture végétalisée, est-ouest (papillon) ou sud"),
            prop("tilt_deg", 10, "deg"),
            prop("orientation", "portrait"),
            prop("module_frame_mm", "30 - 42 et 43 - 52"),
            prop("parts", "plaque de substrat 1550 × 1550 × 52 mm (et 1/2), supports de module haut/bas M12, pinces"),
        ],
        "data-sheet-green-roof-novotegra.pdf",
        ["Fiche février 2023 ; lestage par le substrat sur les plaques."],
    ),
    mounting(
        "novotegra",
        "Système façade",
        [
            roof("façade (murs massifs : brique, béton)"),
            prop("insertion_rail_height_mm", "30 - 50"),
            prop("orientation", "module vertical ou transversal"),
        ],
        "DB_FR_novotegra_Fassadensystem.pdf",
        ["Rails d'insertion, modules montés flottants et sans tension."],
    ),
    mounting(
        "Contec",
        "greenlight",
        [
            roof("toiture végétalisée (pente ≤ 5°)"),
            prop("orientation", "paysage ou portrait, sud ou est-ouest"),
            prop("approved_snow_load", "≥ 4.04 kN/m² (version standard)"),
            prop("approved_wind_load", "≥ 2.40 kN/m² (version standard)"),
            prop("material", "aluminium EN AW-6063"),
        ],
        "Data_sheet_Contec.greenlight.pdf",
        ["Un module par sous-structure ; surcharge et entraxe des platines à calculer obligatoirement."],
    ),
    mounting(
        "Contec",
        "greenlight on top",
        [
            roof("toiture végétalisée ou gravier (pente ≤ 5°)"),
            prop("tilt", "10°, 15° ou 20° (réglable)"),
            prop("orientation", "paysage ou portrait, sud ou est-ouest"),
            prop("mass_per_unit_kg", 9.3, "kg"),
        ],
        "Data_sheet_Contec.greenlight_on_top.pdf",
        ["Masse 9.3 kg par unité, sans lest ni module (paysage) ; lestage par dalles de jardin 50 × 50 cm (non fournies)."],
    ),
    mounting(
        "Enerack",
        "Green Roof PV System",
        [
            roof("toiture végétalisée"),
            prop("orientation", "portrait"),
            prop("design_loads", "vent 35 m/s ; neige 1.5 kN/m²"),
        ],
        "Green Roof PV System.pdf",
        ["Plans du fabricant ; charges de dimensionnement imprimées, à vérifier pour la Suisse (SIA 261)."],
    ),
    mounting(
        "trienergy (Lorenz)",
        "Gründach / Flachdach",
        [
            roof("toiture végétalisée, est-ouest"),
            prop("tilt_deg", 10, "deg"),
            prop("module_frame_mm", "30 - 42"),
            prop("module_width_mm", "985 - 1134 (paysage)"),
            prop("module_length_mm", "1630 - 1780 ou 2000 - 2150"),
            prop("roof_clearance_mm", 325, "mm"),
            prop("ballast", "pavés 200 × 100 × 60 mm (2.6 kg) ou dalles 300 × 300 × 50 mm (10.4 kg) ; variante lourde avec profils de lest"),
            prop("loads", "vent zones 1-4 (EN 1991-1-4), neige zones 1-3"),
        ],
        "63_250102_trienergy_solutions_ag_gruendach_flachdach_v2_0_de (4).pdf",
        ["Fiches articles Lorenz dans le même dossier (Grundset aero 301010200/301010220, Grundprofil 1000/1250/1450, adaptateur toiture végétalisée 301010500/301010510, pied aero 301010120, Grundset 1650 301010240) ; agrément pinces DIBt Z-14.4-703."],
    ),
    mounting(
        "PMT",
        "EVO GREEN",
        [roof("toiture végétalisée, est-ouest ou sud"), prop("orientation", "portrait (Ost-West)")],
        "PMT_EVO-GREEN_DB-1_DE.pdf",
        ["Fiches PMT EVO GREEN DB-1/DB-2 et fiche portrait est-ouest dans le même dossier ; données détaillées dans les dessins."],
    ),
    mounting(
        "Sunbeam",
        "Supra",
        [roof("toit plat, est-ouest"), prop("configurations", "selon longueur et largeur de module (table du fabricant)")],
        "Sunbeam-Supra-configurations-EN-2024.pdf",
        ["Table des configurations 2024 et guide d'installation est-ouest dans le même dossier."],
    ),
    mounting(
        "ZinCo",
        "SB PowerGreen easy UP",
        [
            roof("toiture végétalisée (rénovation)"),
            prop("tilt_deg", 15, "deg"),
            prop("orientation", "est-ouest ou sud, portrait"),
            prop("module_height", "bas ~35 cm (avec 10 cm de substrat), haut ~65 cm"),
            prop("support_mass_kg", 3.1, "kg"),
            prop("rail_mass", "~0.95 - 1.0 kg/m (aluminium)"),
        ],
        "ZinCo AG_PDB_Zinco_Powergreen_easy_UP_f.pdf",
        ["Fiche produit version 03/2026 ; support « Solo » SD250GD-ZM (Magnelis) ~6.6 kg ; plan de lestage fourni par ZinCo."],
    ),
    mounting(
        "Soprema",
        "Soprasolar Fix Evo",
        [roof("toit plat sur étanchéité Soprema (bitume)"), prop("max_module", "1850 × 1150 mm ou 2000 × 1150 mm selon isolant")],
        "soprasolar-fix-evo-tan-gp-soprasolar-fix- (1).pdf",
        ["Rails fixés à l'étanchéité ; épaisseurs d'isolant admises par variante dans la fiche."],
    ),
    mounting(
        "Soprema",
        "Soprasolar Flex Bitume",
        [roof("toit plat, étanchéité bitume"), prop("modules", "modules souples ou semi-rigides collés")],
        "soprasolar-flex-bitume.pdf",
        ["Notice de pose ATEx : modules collés sur l'étanchéité, sans structure."],
    ),
    mounting(
        "Soprema",
        "Soprasolar Flex TPO",
        [roof("toit plat, étanchéité TPO"), prop("modules", "modules souples ou semi-rigides collés")],
        "Soprasolar-flex-tpo (1).pdf",
        ["Notice de pose ATEx : modules collés sur l'étanchéité, sans structure."],
    ),
    mounting(
        "JM Solar (Jinmega)",
        "Distributed Mounting Systems",
        [roof("toits plats (horizontal, est-ouest), tuiles, tôle, façade (90°)"), prop("tilt", "20° - 35° (support incliné)")],
        "Jinmega Solar Distributed Mounting System2026.pdf",
        ["Catalogue 2026 de la gamme ; aucune donnée de dimensionnement par produit."],
    ),
    mounting(
        "Arres",
        "Arres 3.2 (intégré)",
        [roof("toiture en pente, système intégré (remplace la couverture)"), prop("snow_guard", "pare-neige Arres optionnel")],
        "MA_FR_Arres 3.2.pdf",
        ["Notice de montage FR et détails (gouttière, faîtage, répartition Premium L, module factice) dans le même dossier."],
    ),
    mounting(
        "Solrif",
        "Solrif (cadre d'intégration)",
        [roof("toiture en pente, intégré"), prop("modules", "aleo LEO SOL S84 (Solrif)")],
        "Material for Integrated Projects.pdf",
        ["Détails de raccord (noue, faîtage, rive, fenêtres Velux/Roto, égout) et aide de planification aleo dans le même dossier."],
    ),
    mounting(
        "K2 Systems",
        "Crochets pour tuiles Matrix (Eturnity)",
        [roof("toiture en tuiles"), prop("hooks", "SingleHook 3S/4S, SolidHook 3S+/4S+, SingleHook 2 / 1.1 / Alpin / FlatTile / Vario, SolidHook Vario / Flat Tile / slate")],
        "Matrix-tiles-roof-hooks-en (1).pdf",
        ["Matrice K2 tuile → crochet compatible ; tableau Eturnity « Matrix Tile - Mounting system (until 700 m) » dans le même dossier."],
    ),
]

FILES = {
    "inverters.json": INVERTERS,
    "batteries.json": BATTERIES,
    "modules.json": MODULES,
    "equipment.json": SAFETY + CARPORTS + MOUNTING,
}


def main():
    for name, new in FILES.items():
        path = DIR / name
        data = json.loads(path.read_text(encoding="utf-8"))
        ids = {c["id"] for c in new}
        data["components"] = [c for c in data["components"] if c["id"] not in ids] + new
        path.write_text(json.dumps(data, indent=1, ensure_ascii=False) + "\n", encoding="utf-8", newline="\n")
        print(f"{name}: +{len(new)}")


if __name__ == "__main__":
    main()
