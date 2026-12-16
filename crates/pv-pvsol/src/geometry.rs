//! `Visu3D/GeometrischeDaten.xml`: the PV*SOL 3-D scene.
//!
//! **World frame.** PV*SOL's scene is left-handed: `X` west, `Y` up, `Z` south (checked on
//! project A: the roof faces facing 190Â° lie on the `+Z` side of their ridge, and the open
//! map area is rotated by 180Â° from map coordinates east/north). Here every point is
//! converted to PV Studio's ENU: `east = âˆ’X`, `north = âˆ’Z`, `up = Y`.
//!
//! **Module formations** (`AnwObjTyp` 33) lie in the plane of a roof face. `Position` is
//! the formation's lower-left corner (world), `PosAufBezugsFL` the same corner in the face's
//! own `(u, v)` frame â€” `u` along the eave to the right of a viewer looking up the slope,
//! `v` up the slope, exactly PV Studio's roof frame. `Rotation`: compass azimuth the modules
//! face, and zenith angle of the plane (`tilt = 90Â° âˆ’ zenith`). Modules sit on a grid of
//! `AnzModuleSp` rows (`Zeile`, 0 at the eave) Ã— `AnzModuleZe` columns (`Spalte`, 0 on the
//! left), separated by `AbstandModule`; the reference module (`SignaturRefModul`, an object
//! of type 37) gives the module's size along the row (`Ebene1/BreiteR`) and up the slope
//! (`Ebene2/Hoehe`). Checked against the cable points of `Kabel.xml`, which carry module
//! centres in face coordinates.
//!
//! **Parametric buildings** (`AnwObjTyp` 15, `VarHaus`): storeys (`Etage`, type 91) are
//! boxes `BreiteR Ã— TiefeR Ã— Hoehe` whose `Position` is a footprint corner, rotated by the
//! building's azimuth; the roof storey (type 92) is not decoded (the roof faces come from the
//! formations on them).
//!
//! **Module row formations** (type 38, racks on flat roofs): see [`RowFormation`].
//!
//! **Shading objects** ([`SceneObject`]) come in four layouts: parametric buildings
//! (`VarHaus`, types 15, 16, 18, 67), outlines extruded by a height (`HuellFlaechenObj`:
//! free buildings, parapets â€” the outline is in the object's frame rotated by its azimuth,
//! from its `Position`), trees (`Baum`: trunk, crown, crown shading by month) and flat
//! 3-D polygons (`Polygon3D`: corners in the plane of the object, `PosAufBezugsFL` being
//! `Position`); any other object with a `ZweifacheSkalierung` is a box `BreiteR Ã— TiefeR Ã—
//! Hoehe` from its corner (chimneys, vent pipes, party walls). Saw-tooth roofs (type 77)
//! that carry no modules shade as wedges, one per tooth (see `saw_tooth`).
//!
//! **Dormers** (`Gaube`, types 40 shed, 42 triangular, 43 gable) stand on a roof face and
//! have two parts in the object's frame: a storey (type 91, a box `BreiteR Ã— TiefeR Ã— Hoehe`
//! of `Ebene2` from its corner, its front wall at the corner, its depth going into the main
//! roof) and a roof (type 92) joining the rectangle `Ebene1` (`BreiteR Ã— TiefeR`, at the top
//! of the storey) to the rectangle of `Ebene2`, `Hoehe` higher, offset by `BreiteL`/`TiefeL`,
//! `BreiteR Ã— TiefeR` in size (a ridge is a rectangle of no width; it may reach back past the
//! storey, into the main roof).

use std::collections::BTreeMap;

use crate::guid;
use crate::xml::Node;
use crate::ReadError;

/// A point in PV Studio's ENU frame [m].
pub type Enu = [f64; 3];

/// Converts a PV*SOL scene position to ENU.
#[must_use]
pub fn to_enu(n: &Node) -> Option<Enu> {
    Some([-n.f64_at("X")?, -n.f64_at("Z")?, n.f64_at("Y")?])
}

/// Which face of which reference object a formation lies on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FaceKey {
    pub object: i32,
    pub sub_object: i32,
    pub face: i32,
}

/// One module of a formation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormationModule {
    /// Normalised GUID (key of the wiring file).
    pub id: String,
    /// Row from the eave (`Zeile`).
    pub row: u32,
    /// Column from the left (`Spalte`).
    pub col: u32,
}

/// A module formation in a roof plane.
#[derive(Debug, Clone, PartialEq)]
pub struct Formation {
    pub id: String,
    pub name: String,
    pub face: FaceKey,
    /// Lower-left corner, world ENU.
    pub corner: Enu,
    /// The same corner in the face's `(u, v)` frame.
    pub corner_uv: [f64; 2],
    pub azimuth_deg: f64,
    pub tilt_deg: f64,
    pub rows: u32,
    pub cols: u32,
    /// Module size along the row (`u`) and up the slope (`v`) [m].
    pub module_u_m: f64,
    pub module_v_m: f64,
    /// Clear gaps between modules along `u` / `v` [m].
    pub gap_u_m: f64,
    pub gap_v_m: f64,
    /// PV*SOL database id of the module type (normalised; key into `DB.json`).
    pub module_type: String,
    pub modules: Vec<FormationModule>,
}

impl Formation {
    /// Centre of a module in face coordinates.
    #[must_use]
    pub fn module_centre_uv(&self, row: u32, col: u32) -> [f64; 2] {
        [
            self.corner_uv[0]
                + f64::from(col) * (self.module_u_m + self.gap_u_m)
                + self.module_u_m / 2.0,
            self.corner_uv[1]
                + f64::from(row) * (self.module_v_m + self.gap_v_m)
                + self.module_v_m / 2.0,
        ]
    }

    /// World position of the face's `(u, v) = (0, 0)` implied by this formation.
    #[must_use]
    pub fn face_origin(&self) -> Enu {
        let f = pv_model::RoofFrame::new([0.0; 3], self.tilt_deg, self.azimuth_deg);
        let [u, v] = self.corner_uv;
        [
            self.corner[0] - u * f.axis_u[0] - v * f.axis_v[0],
            self.corner[1] - u * f.axis_u[1] - v * f.axis_v[1],
            self.corner[2] - u * f.axis_u[2] - v * f.axis_v[2],
        ]
    }
}

/// A parametric building (type 15): its storeys' footprint and heights.
#[derive(Debug, Clone, PartialEq)]
pub struct VarBuilding {
    pub name: String,
    /// Index among the scene's reference objects (what formations refer to).
    pub reference_index: i32,
    /// Footprint corners at ground level, ENU (counter-clockwise).
    pub footprint: Vec<[f64; 2]>,
    pub ground_m: f64,
    /// Total height of the full storeys (the eave).
    pub eave_height_m: f64,
}

/// The shape of a [`SceneObject`], ENU.
#[derive(Debug, Clone, PartialEq)]
pub enum SceneShape {
    /// An outline extruded upwards from `base_m`.
    Prism {
        outline: Vec<[f64; 2]>,
        base_m: f64,
        height_m: f64,
    },
    /// A flat polygon.
    Polygon(Vec<Enu>),
    /// A tree: trunk and crown on the foot `centre`.
    Tree {
        centre: [f64; 2],
        base_m: f64,
        height_m: f64,
        crown_diameter_m: f64,
        crown_height_m: f64,
        trunk_diameter_m: f64,
        /// Share of the light the crown stops, January to December.
        opacity_by_month: Vec<f64>,
    },
    /// A dormer: its storey (an outline extruded upwards, absent when it has no height) and
    /// its roof's faces (flat polygons).
    Dormer {
        storey: Option<(Vec<[f64; 2]>, f64, f64)>,
        roof: Vec<Vec<Enu>>,
    },
}

/// A shading object of the scene: a tree, a free building, a chimney, a wall, a polygon.
#[derive(Debug, Clone, PartialEq)]
pub struct SceneObject {
    /// PV*SOL object type (`AnwObjTyp`).
    pub kind: u32,
    pub name: String,
    /// Its index among the reference objects, when it is one (formations may lie on it).
    pub reference_index: Option<i32>,
    /// The reference object it stands on (0: the terrain).
    pub on_object: i32,
    pub shape: SceneShape,
}

/// An object of the scene the importer does not use, by type and name (reported).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OtherObject {
    pub kind: u32,
    pub name: String,
}

/// The decoded scene.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Scene {
    pub formations: Vec<Formation>,
    pub buildings: Vec<VarBuilding>,
    /// Module row formations (racks on flat roofs).
    pub row_formations: Vec<RowFormation>,
    /// Shading objects (decoded); the type-15 parametric buildings are in `buildings` too.
    pub objects: Vec<SceneObject>,
    pub others: Vec<OtherObject>,
    /// The map section (aerial image and height map), when the project has one.
    pub map: Option<MapSection>,
    /// Compass direction of the `u` axis of the faces' own `(u, v)` frames (`v` is `u`
    /// turned 90Â° anticlockwise seen from above), fitted on the objects placed on each face;
    /// only faces with objects far enough apart.
    pub face_frames: BTreeMap<FaceKey, f64>,
}

/// The rectangular map section of the scene (`AnwObjTyp` 65): what `HeightMap.bin` covers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MapSection {
    /// ENU of the `Position` corner (south-west for the usual 180Â° rotation).
    pub corner: [f64; 2],
    /// Extent along the map's width (east) and depth (north) [m].
    pub width_m: f64,
    pub depth_m: f64,
    pub rotation_deg: f64,
}

impl Scene {
    /// Modules over all decoded formations.
    #[must_use]
    pub fn module_count(&self) -> usize {
        self.formations.iter().map(|f| f.modules.len()).sum()
    }
}

/// Object types that carry no physical geometry (selection, edge distances, map area,
/// terrain, horizon, module reference objects, barred areas) or cast no shadow (roof and
/// facade windows lie in their surface).
const NON_PHYSICAL: [u32; 10] = [0, 4, 37, 47, 48, 65, 79, 87, 97, 100];

/// How deep a fixture on a roof reaches into it: its base is the corner it is placed by,
/// the other corners may lie lower on a pitched roof [m].
const INTO_ROOF_M: f64 = 3.0;

/// ENU directions of an object's local `+X` and `+Z`.
type Axes = ([f64; 2], [f64; 2]);

/// The horizontal frame of an object rotated by `azimuth_deg`: ENU directions of PV*SOL's
/// local `+X` (west) and `+Z` (south).
fn local_axes(azimuth_deg: f64) -> Axes {
    let az = azimuth_deg.to_radians();
    ([-az.cos(), az.sin()], [-az.sin(), -az.cos()])
}

/// ENU of local `(x, z)` from the corner `p0`.
fn local_point(p0: [f64; 2], axes: ([f64; 2], [f64; 2]), x: f64, z: f64) -> [f64; 2] {
    let (ax, az) = axes;
    [p0[0] + x * ax[0] + z * az[0], p0[1] + x * ax[1] + z * az[1]]
}

fn shape_of(o: &Node, on_object: i32) -> Option<SceneShape> {
    let sd = o.child("StandardDaten")?;
    let pos = to_enu(sd.child("Position")?)?;
    let azimuth = sd.f64_at("Rotation/AzimutWinkel").unwrap_or(0.0);
    let axes = local_axes(azimuth);
    let p0 = [pos[0], pos[1]];
    let spez = o.child("SpezifDaten");
    if let Some(t) = spez.and_then(|s| s.child("Baum")) {
        let height = t.f64_at("BaumHoehe")?;
        let months = [
            "Jan", "Feb", "Mar", "Apr", "Mai", "Jun", "Jul", "Aug", "Sep", "Okt", "Nov", "Dez",
        ];
        let opacity: Vec<f64> = months
            .iter()
            .filter_map(|m| t.f64_at(&format!("KronenAbschGrad_Monat/{m}")))
            .map(|x| x.clamp(0.0, 1.0))
            .collect();
        return (height > 0.0).then(|| SceneShape::Tree {
            centre: p0,
            base_m: pos[2],
            height_m: height,
            crown_diameter_m: t.f64_at("Krone/Durchmesser").unwrap_or(0.0).max(0.0),
            crown_height_m: t.f64_at("Krone/Hoehe").unwrap_or(0.0).clamp(0.0, height),
            trunk_diameter_m: t.f64_at("StammDurchmesser").unwrap_or(0.3).clamp(0.05, 1.0),
            opacity_by_month: if opacity.len() == 12 {
                opacity
            } else {
                vec![1.0; 12]
            },
        });
    }
    if let Some(p) = spez.and_then(|s| s.child("Polygon3D")) {
        let tilt = (90.0 - sd.f64_at("Rotation/ZenitWinkel").unwrap_or(90.0)).clamp(-90.0, 90.0);
        let fr = pv_model::RoofFrame::new(pos, tilt, azimuth);
        let (px, py) = (
            sd.f64_at("PosAufBezugsFL/X").unwrap_or(0.0),
            sd.f64_at("PosAufBezugsFL/Y").unwrap_or(0.0),
        );
        let points: Vec<Enu> = p
            .children("EckPunkte2D")
            .filter_map(|q| Some(fr.to_world(q.f64_at("X")? - px, q.f64_at("Y")? - py, 0.0)))
            .collect();
        return (points.len() >= 3).then_some(SceneShape::Polygon(points));
    }
    if let Some(h) = spez.and_then(|s| s.child("HuellFlaechenObj")) {
        let outline: Vec<[f64; 2]> = h
            .child("BodenPolygon")?
            .children("EckPunkte2D")
            .filter_map(|q| Some(local_point(p0, axes, q.f64_at("X")?, q.f64_at("Y")?)))
            .collect();
        let height = h.f64_at("DeckFlaeche/Hoehe")?;
        return (outline.len() >= 2 && height > 0.0).then_some(SceneShape::Prism {
            outline,
            base_m: pos[2],
            height_m: height,
        });
    }
    // A box: footprint `BreiteR Ã— TiefeR` from the corner, `Hoehe` high.
    let s = sd.child("ZweifacheSkalierung")?;
    let b = s
        .f64_at("Ebene1/BreiteR")
        .or_else(|| s.f64_at("Ebene2/BreiteR"))?;
    let t = s
        .f64_at("Ebene1/TiefeR")
        .or_else(|| s.f64_at("Ebene2/TiefeR"))?;
    let height = s.f64_at("Ebene2/Hoehe")?;
    if !(b > 0.0 && t > 0.0 && height > 0.0) {
        return None;
    }
    let outline = vec![
        p0,
        local_point(p0, axes, b, 0.0),
        local_point(p0, axes, b, t),
        local_point(p0, axes, 0.0, t),
    ];
    // On a building: reach into its roof.
    let sink = if on_object > 0 { INTO_ROOF_M } else { 0.0 };
    Some(SceneShape::Prism {
        outline,
        base_m: pos[2] - sink,
        height_m: height + sink,
    })
}

/// Storeys shallower or lower than this are left out (a triangular dormer has a token
/// storey) [m].
const MIN_STOREY_M: f64 = 0.05;
/// Corners closer than this are merged (a ridge is a rectangle of ~1 mm width) [m].
const MERGE_M: f64 = 0.005;

/// A dormer (`Gaube`): its storey and its roof faces, ENU.
fn dormer(o: &Node) -> Option<SceneShape> {
    let parts: Vec<&Node> = o
        .at("SpezifDaten/Gaube")?
        .children("TeilKoerper")
        .filter_map(|p| p.child("StandardDaten"))
        .collect();
    storey_and_roof(&parts)
}

/// A saw-tooth roof (type 77): one tooth per object, laid out as a dormer under
/// `SpezifDaten/VarHaus` (`Etage` parts) whose roof has no `Ebene1` — its base is the
/// storey's top. The tooth is a wedge: `Ebene2` is its ridge (no depth), at the back
/// (`TiefeL` = the depth) or at the front (`TiefeL` = 0), `Hoehe` above the eave.
fn saw_tooth(o: &Node) -> Option<SceneShape> {
    let parts: Vec<&Node> = o
        .at("SpezifDaten/VarHaus")?
        .children("Etage")
        .filter_map(|p| p.child("StandardDaten"))
        .collect();
    storey_and_roof(&parts)
}

/// The body of a dormer or a saw tooth from its storey (type 91) and roof (type 92) parts.
fn storey_and_roof(parts: &[&Node]) -> Option<SceneShape> {
    let part = |k: f64| {
        parts
            .iter()
            .copied()
            .find(|s| s.f64_at("AnwObjTyp").is_some_and(|x| (x - k).abs() < 0.5))
    };
    // A part's corner (ENU) and horizontal frame.
    let frame = |s: &Node| -> Option<([f64; 2], f64, Axes)> {
        let p = to_enu(s.child("Position")?)?;
        let az = s.f64_at("Rotation/AzimutWinkel").unwrap_or(0.0);
        Some(([p[0], p[1]], p[2], local_axes(az)))
    };
    let storey = part(91.0).and_then(|s| {
        let (p0, base, axes) = frame(s)?;
        let b = s.f64_at("ZweifacheSkalierung/Ebene2/BreiteR")?;
        let t = s.f64_at("ZweifacheSkalierung/Ebene2/TiefeR")?;
        let h = s.f64_at("ZweifacheSkalierung/Ebene2/Hoehe")?;
        (b >= MIN_STOREY_M && t >= MIN_STOREY_M && h >= MIN_STOREY_M).then(|| {
            let mut outline = vec![
                p0,
                local_point(p0, axes, b, 0.0),
                local_point(p0, axes, b, t),
                local_point(p0, axes, 0.0, t),
            ];
            if signed_area(&outline) < 0.0 {
                outline.reverse();
            }
            (outline, base, h)
        })
    });
    let roof = part(92.0)
        .and_then(|r| {
            let (q0, eave, axes) = frame(r)?;
            let s = r.child("ZweifacheSkalierung")?;
            // Without its own base (saw teeth), the roof stands on the storey's top.
            let base = |k: &str| {
                s.f64_at(&format!("Ebene1/{k}"))
                    .or_else(|| part(91.0)?.f64_at(&format!("ZweifacheSkalierung/Ebene2/{k}")))
            };
            let (b, t) = (base("BreiteR")?, base("TiefeR")?);
            let e2 = |k: &str| s.f64_at(&format!("Ebene2/{k}"));
            let (l, tl, w, d, h) = (
                e2("BreiteL")?,
                e2("TiefeL")?,
                e2("BreiteR")?,
                e2("TiefeR")?,
                e2("Hoehe")?,
            );
            if !(b > 0.0 && t >= 0.0 && h > 0.0 && w >= 0.0 && d >= 0.0) {
                return None;
            }
            let at = |x: f64, z: f64, up: f64| -> Enu {
                let p = local_point(q0, axes, x, z);
                [p[0], p[1], eave + up]
            };
            let lo = [
                at(0.0, 0.0, 0.0),
                at(b, 0.0, 0.0),
                at(b, t, 0.0),
                at(0.0, t, 0.0),
            ];
            let hi = [
                at(l, tl, h),
                at(l + w, tl, h),
                at(l + w, tl + d, h),
                at(l, tl + d, h),
            ];
            // The four sides, each joining an edge of the base to the matching edge of the
            // top (planar: the two edges are parallel), and the top.
            let mut faces: Vec<Vec<Enu>> = (0..4)
                .map(|i| {
                    let j = (i + 1) % 4;
                    vec![lo[i], lo[j], hi[j], hi[i]]
                })
                .collect();
            faces.push(hi.to_vec());
            Some(faces.into_iter().filter_map(clean_face).collect::<Vec<_>>())
        })
        .unwrap_or_default();
    (storey.is_some() || !roof.is_empty()).then_some(SceneShape::Dormer { storey, roof })
}

/// Twice the signed area of a horizontal outline (positive counter-clockwise).
fn signed_area(outline: &[[f64; 2]]) -> f64 {
    (0..outline.len())
        .map(|i| {
            let (a, c) = (outline[i], outline[(i + 1) % outline.len()]);
            a[0] * c[1] - c[0] * a[1]
        })
        .sum()
}

/// A face without its merged corners, or `None` when it has no area left.
fn clean_face(face: Vec<Enu>) -> Option<Vec<Enu>> {
    let near = |a: &Enu, b: &Enu| (a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2]) < MERGE_M;
    let mut out: Vec<Enu> = Vec::with_capacity(face.len());
    for p in face {
        if out.last().is_none_or(|q| !near(q, &p)) {
            out.push(p);
        }
    }
    while out.len() > 1 && near(&out[0], &out[out.len() - 1]) {
        out.pop();
    }
    // Area by Newell's normal.
    let n = out.len();
    let mut nrm = [0.0; 3];
    for i in 0..n {
        let (a, b) = (out[i], out[(i + 1) % n]);
        nrm[0] += (a[1] - b[1]) * (a[2] + b[2]);
        nrm[1] += (a[2] - b[2]) * (a[0] + b[0]);
        nrm[2] += (a[0] - b[0]) * (a[1] + b[1]);
    }
    let area = 0.5 * (nrm[0] * nrm[0] + nrm[1] * nrm[1] + nrm[2] * nrm[2]).sqrt();
    (n >= 3 && area > MERGE_M * MERGE_M).then_some(out)
}

fn kind(o: &Node) -> u32 {
    o.f64_at("StandardDaten/AnwObjTyp")
        .map_or(u32::MAX, |k| k.round() as u32)
}

fn face_key(o: &Node) -> FaceKey {
    let i = |k: &str| {
        o.f64_at(&format!("Zuordn_XML/{k}"))
            .map_or(-1, |x| x.round() as i32)
    };
    FaceKey {
        object: i("Index_BezugsObj"),
        sub_object: i("Index_BezugsUnterObj"),
        face: i("Index_BezugsFlaeche"),
    }
}

/// A reference module object: its size (along the row, up the slope) and module type.
struct RefModule {
    id: String,
    along: f64,
    up: f64,
    module_type: String,
}

fn ref_module(o: &Node) -> Option<RefModule> {
    let s = o.at("StandardDaten/ZweifacheSkalierung")?;
    let along = s.f64_at("Ebene1/BreiteR")?;
    let up = s.f64_at("Ebene2/Hoehe")?;
    (along > 0.1 && up > 0.1).then(|| RefModule {
        id: guid::normalise(o.text_at("StandardDaten/SignaturXML").unwrap_or_default()),
        along,
        up,
        module_type: guid::normalise(
            o.text_at("SpezifDaten/BezugsFlaechenObjekt/Modul/Modultyp_GUID_XML")
                .unwrap_or_default(),
        ),
    })
}

fn formation(o: &Node, refs: &[RefModule]) -> Option<Formation> {
    let sd = o.child("StandardDaten")?;
    let f = o.at("SpezifDaten/ModulFormation")?;
    let ref_id = guid::normalise(f.text_at("SignaturRefModul")?);
    let r = refs.iter().find(|r| r.id == ref_id)?;
    let (mu, mv) = (r.along, r.up);
    let modules: Vec<FormationModule> = f
        .children("Module")
        .filter_map(|m| {
            Some(FormationModule {
                id: guid::normalise(m.text_at("SignaturXML")?),
                row: u32::try_from(m.f64_at("Zeile")?.round() as i64).ok()?,
                col: u32::try_from(m.f64_at("Spalte")?.round() as i64).ok()?,
            })
        })
        .collect();
    let zenith = sd.f64_at("Rotation/ZenitWinkel")?;
    Some(Formation {
        id: guid::normalise(sd.text_at("SignaturXML").unwrap_or_default()),
        name: sd.text_at("Bezeichnung").unwrap_or_default().to_owned(),
        face: face_key(o),
        corner: to_enu(sd.child("Position")?)?,
        corner_uv: [
            sd.f64_at("PosAufBezugsFL/X")?,
            sd.f64_at("PosAufBezugsFL/Y")?,
        ],
        azimuth_deg: sd.f64_at("Rotation/AzimutWinkel")?.rem_euclid(360.0),
        tilt_deg: (90.0 - zenith).clamp(0.0, 90.0),
        rows: f.f64_at("AnzModuleSp").map_or(0, |x| x.round() as u32),
        cols: f.f64_at("AnzModuleZe").map_or(0, |x| x.round() as u32),
        module_u_m: mu,
        module_v_m: mv,
        gap_u_m: f.f64_at("AbstandModule/Horizontal").unwrap_or(0.02),
        gap_v_m: f.f64_at("AbstandModule/Vertikal").unwrap_or(0.02),
        module_type: r.module_type.clone(),
        modules,
    })
}

fn var_building(o: &Node, reference_index: i32) -> Option<VarBuilding> {
    let sd = o.child("StandardDaten")?;
    let storeys: Vec<&Node> = o
        .at("SpezifDaten/VarHaus")?
        .children("Etage")
        .filter_map(|e| e.child("StandardDaten"))
        .filter(|s| {
            s.f64_at("AnwObjTyp")
                .is_some_and(|k| (k - 91.0).abs() < 0.5)
        })
        .collect();
    let first = storeys.first()?;
    let corner = to_enu(first.child("Position")?)?;
    let az = first.f64_at("Rotation/AzimutWinkel")?.to_radians();
    let b = first.f64_at("ZweifacheSkalierung/Ebene2/BreiteR")?;
    let t = first.f64_at("ZweifacheSkalierung/Ebene2/TiefeR")?;
    // PV*SOL +X (west) and +Z (south) rotated by the azimuth, in ENU.
    let x = [-az.cos(), az.sin()];
    let z = [-az.sin(), -az.cos()];
    let p0 = [corner[0], corner[1]];
    let mut footprint = vec![
        p0,
        [p0[0] + b * x[0], p0[1] + b * x[1]],
        [p0[0] + b * x[0] + t * z[0], p0[1] + b * x[1] + t * z[1]],
        [p0[0] + t * z[0], p0[1] + t * z[1]],
    ];
    let area2: f64 = (0..4)
        .map(|i| {
            let (a, c) = (footprint[i], footprint[(i + 1) % 4]);
            a[0] * c[1] - c[0] * a[1]
        })
        .sum();
    if area2 < 0.0 {
        footprint.reverse();
    }
    let height: f64 = storeys
        .iter()
        .filter_map(|s| s.f64_at("ZweifacheSkalierung/Ebene2/Hoehe"))
        .sum();
    (b > 0.0 && t > 0.0 && height > 0.0).then(|| VarBuilding {
        name: sd.text_at("Bezeichnung").unwrap_or_default().to_owned(),
        reference_index,
        footprint,
        ground_m: corner[2],
        eave_height_m: height,
    })
}

/// Reads the scene.
///
/// # Errors
/// [`ReadError::Format`] when the scene element is missing.
pub fn parse(doc: &Node) -> Result<Scene, ReadError> {
    let szene = doc.child("Szene").ok_or_else(|| ReadError::Format {
        file: "Visu3D/GeometrischeDaten.xml".into(),
        what: "Szene".into(),
    })?;
    let objects: Vec<&Node> = szene.children("ZeichenObjekt").collect();
    let refs: Vec<RefModule> = objects
        .iter()
        .filter(|o| kind(o) == 37)
        .filter_map(|o| ref_module(o))
        .collect();
    let mut scene = Scene::default();
    // Reference objects (what `Index_BezugsObj` counts): the objects flagged as references,
    // except the terrain.
    let mut reference_index = -1;
    for o in &objects {
        let k = kind(o);
        let is_reference = o
            .f64_at("StandardDaten/IstBezugsObj")
            .is_some_and(|x| x != 0.0)
            && k != 4;
        if is_reference {
            reference_index += 1;
        }
        let name = o
            .text_at("StandardDaten/Bezeichnung")
            .unwrap_or_default()
            .to_owned();
        match k {
            33 => {
                if let Some(f) = formation(o, &refs) {
                    scene.formations.push(f);
                } else {
                    scene.others.push(OtherObject { kind: k, name });
                }
            }
            38 => match row_formation(o) {
                Some(f) => scene.row_formations.push(f),
                None => scene.others.push(OtherObject { kind: k, name }),
            },
            // Parametric buildings (several object types share the layout).
            15 | 16 | 18 | 67 => match var_building(o, reference_index) {
                Some(b) => {
                    scene.objects.push(SceneObject {
                        kind: k,
                        name: name.clone(),
                        reference_index: is_reference.then_some(reference_index),
                        on_object: face_key(o).object,
                        shape: SceneShape::Prism {
                            outline: b.footprint.clone(),
                            base_m: b.ground_m,
                            height_m: b.eave_height_m,
                        },
                    });
                    // (Only type 15 stands for the project's buildings in the import; the
                    // others, as their own foot, would shift the surroundings' heights.)
                    if k == 15 {
                        scene.buildings.push(b);
                    }
                }
                None => scene.others.push(OtherObject { kind: k, name }),
            },
            40 | 42 | 43 => match dormer(o) {
                Some(shape) => scene.objects.push(SceneObject {
                    kind: k,
                    name,
                    reference_index: is_reference.then_some(reference_index),
                    on_object: face_key(o).object,
                    shape,
                }),
                None => scene.others.push(OtherObject { kind: k, name }),
            },
            // Saw-tooth roofs carrying modules are reference objects: their faces come from
            // the formations and their body from the building stand-in, as for any roof
            // (Vidoudez: r 0.99 module by module). The others shade as wedges. Free 3-D
            // objects (type 1) are prisms (`HuellFlaechenObj`, flat tops on the corpus):
            // decoded with the others below.
            77 => match (!is_reference).then(|| saw_tooth(o)).flatten() {
                Some(shape) => scene.objects.push(SceneObject {
                    kind: k,
                    name,
                    reference_index: None,
                    on_object: face_key(o).object,
                    shape,
                }),
                None => scene.others.push(OtherObject { kind: k, name }),
            },
            65 => {
                let sd = o.child("StandardDaten");
                scene.map = sd.and_then(|sd| {
                    let p = to_enu(sd.child("Position")?)?;
                    Some(MapSection {
                        corner: [p[0], p[1]],
                        width_m: sd.f64_at("ZweifacheSkalierung/Ebene1/BreiteR")?,
                        depth_m: sd.f64_at("ZweifacheSkalierung/Ebene1/TiefeR")?,
                        rotation_deg: sd.f64_at("Rotation/AzimutWinkel").unwrap_or(0.0),
                    })
                });
            }
            k if NON_PHYSICAL.contains(&k) => {}
            _ => {
                let on_object = face_key(o).object;
                match shape_of(o, on_object) {
                    Some(shape) => scene.objects.push(SceneObject {
                        kind: k,
                        name,
                        reference_index: is_reference.then_some(reference_index),
                        on_object,
                        shape,
                    }),
                    None => scene.others.push(OtherObject { kind: k, name }),
                }
            }
        }
    }
    scene.face_frames = face_frames(&objects);
    Ok(scene)
}

/// Fits each reference face's `(u, v)` frame on the objects placed on it (world `Position`
/// against `PosAufBezugsFL`): the compass direction of its `u` axis. A face is left out when
/// its objects are too close together or do not fit a rotation within [`FRAME_FIT_M`].
fn face_frames(objects: &[&Node]) -> BTreeMap<FaceKey, f64> {
    let mut points: BTreeMap<FaceKey, Vec<UvWorld>> = BTreeMap::new();
    for o in objects {
        let key = face_key(o);
        if key.object <= 0 {
            continue;
        }
        let Some(sd) = o.child("StandardDaten") else {
            continue;
        };
        let (Some(p), Some(u), Some(v)) = (
            sd.child("Position").and_then(to_enu),
            sd.f64_at("PosAufBezugsFL/X"),
            sd.f64_at("PosAufBezugsFL/Y"),
        ) else {
            continue;
        };
        points.entry(key).or_default().push(([u, v], [p[0], p[1]]));
    }
    points
        .into_iter()
        .filter_map(|(key, pts)| fit_face_frame(&pts).map(|az| (key, az)))
        .collect()
}

/// A point of a face: its `(u, v)` and its world east/north.
type UvWorld = ([f64; 2], [f64; 2]);

/// Objects closer together than this give no face frame [m].
const FRAME_SPREAD_M: f64 = 1.0;
/// Largest root-mean-square misfit of a face frame [m].
const FRAME_FIT_M: f64 = 0.05;

/// Rigid fit `world = o + R (u, v)`, `v` being `u` turned 90Â° anticlockwise: the compass
/// direction of `u`.
fn fit_face_frame(pts: &[UvWorld]) -> Option<f64> {
    let n = pts.len() as f64;
    let mut c = [0.0; 4];
    for (uv, en) in pts {
        c[0] += uv[0] / n;
        c[1] += uv[1] / n;
        c[2] += en[0] / n;
        c[3] += en[1] / n;
    }
    let spread = pts
        .iter()
        .map(|(uv, _)| (uv[0] - c[0]).hypot(uv[1] - c[1]))
        .fold(0.0, f64::max);
    if spread < FRAME_SPREAD_M / 2.0 {
        return None;
    }
    // Complex numbers, east real and north imaginary: w = U z with z = u + i v (v is u turned
    // 90Â° anticlockwise); least squares U âˆ Î£ w conj(z).
    let (mut a, mut b) = (0.0, 0.0);
    for (uv, en) in pts {
        let (zr, zi) = (uv[0] - c[0], uv[1] - c[1]);
        let (wr, wi) = (en[0] - c[2], en[1] - c[3]);
        a += wr * zr + wi * zi;
        b += wi * zr - wr * zi;
    }
    let m = a.hypot(b);
    if m < 1e-9 {
        return None;
    }
    let (a, b) = (a / m, b / m);
    let ss: f64 = pts
        .iter()
        .map(|(uv, en)| {
            let (zr, zi) = (uv[0] - c[0], uv[1] - c[1]);
            (c[2] + a * zr - b * zi - en[0]).powi(2) + (c[3] + b * zr + a * zi - en[1]).powi(2)
        })
        .sum();
    ((ss / n).sqrt() <= FRAME_FIT_M).then(|| a.atan2(b).to_degrees().rem_euclid(360.0))
}

/// One half of a module row (`FormsMRF`): the modules facing one way.
#[derive(Debug, Clone, PartialEq)]
pub struct RowHalf {
    /// Normalised signature (listed under its module area in the wiring file).
    pub id: String,
    pub modules: Vec<FormationModule>,
}

/// One row of a row formation (`ModulreiheSparVar`).
#[derive(Debug, Clone, PartialEq)]
pub struct ModuleRow {
    /// Corner of the row in the flat face's `(u, v)` frame.
    pub corner_uv: [f64; 2],
    /// One half for rows facing one way, two for east-west racks.
    pub halves: Vec<RowHalf>,
}

/// A module row formation (`AnwObjTyp` 38): racks on a flat roof.
#[derive(Debug, Clone, PartialEq)]
pub struct RowFormation {
    pub id: String,
    pub name: String,
    pub face: FaceKey,
    /// World ENU of the formation's `Position`: the point `pos_uv` of the face.
    pub corner: Enu,
    /// The formation's place in the face's `(u, v)` frame: the smallest `u` and `v` of its
    /// rows' corners (not the first row's corner).
    pub pos_uv: [f64; 2],
    /// Compass direction of the formation (the modules of the first halves face it or its
    /// opposite).
    pub azimuth_deg: f64,
    /// Mounting system (normalised GUID, key into `Visu3D/MoSys.xml`).
    pub mounting: String,
    pub rows: Vec<ModuleRow>,
}

impl RowFormation {
    #[must_use]
    pub fn module_count(&self) -> usize {
        self.rows
            .iter()
            .flat_map(|r| &r.halves)
            .map(|h| h.modules.len())
            .sum()
    }
}

fn row_formation(o: &Node) -> Option<RowFormation> {
    let sd = o.child("StandardDaten")?;
    let f = o.at("SpezifDaten/ModulreihenFormation")?;
    let rows: Vec<ModuleRow> = f
        .children("ModulreiheSparVar")
        .filter_map(|r| {
            Some(ModuleRow {
                corner_uv: [r.f64_at("PosAufBezugsFL/X")?, r.f64_at("PosAufBezugsFL/Y")?],
                halves: r
                    .children("FormsMRF")
                    .map(|h| RowHalf {
                        id: guid::normalise(h.text_at("SignaturXML").unwrap_or_default()),
                        modules: h
                            .children("Modul")
                            .filter_map(|m| {
                                Some(FormationModule {
                                    id: guid::normalise(m.text_at("SignaturXML")?),
                                    row: u32::try_from(m.f64_at("Zeile")?.round() as i64).ok()?,
                                    col: u32::try_from(m.f64_at("Spalte")?.round() as i64).ok()?,
                                })
                            })
                            .collect(),
                    })
                    .collect(),
            })
        })
        .collect();
    if rows.is_empty() {
        return None;
    }
    Some(RowFormation {
        id: guid::normalise(sd.text_at("SignaturXML").unwrap_or_default()),
        name: sd.text_at("Bezeichnung").unwrap_or_default().to_owned(),
        face: face_key(o),
        corner: to_enu(sd.child("Position")?)?,
        pos_uv: [
            sd.f64_at("PosAufBezugsFL/X")
                .unwrap_or(rows[0].corner_uv[0]),
            sd.f64_at("PosAufBezugsFL/Y")
                .unwrap_or(rows[0].corner_uv[1]),
        ],
        azimuth_deg: sd.f64_at("Rotation/AzimutWinkel")?.rem_euclid(360.0),
        mounting: guid::normalise(f.text_at("MoSys_GUID").unwrap_or_default()),
        rows,
    })
}

/// A mounting system of `Visu3D/MoSys.xml` (racks of the row formations).
#[derive(Debug, Clone, PartialEq)]
pub struct MountingSystem {
    pub id: String,
    /// 1: rows facing one way; 2: east-west.
    pub kind: u32,
    /// Module tilt on the rack [Â°].
    pub tilt_deg: f64,
    /// Table size along the row and its slant depth [m].
    pub table_along_m: f64,
    pub table_depth_m: f64,
    pub modules_along: u32,
    /// Gap between modules along the row [m].
    pub gap_m: f64,
}

/// Reads `Visu3D/MoSys.xml`.
#[must_use]
pub fn mounting_systems(doc: &Node) -> Vec<MountingSystem> {
    doc.children("MoSys")
        .filter_map(|m| {
            Some(MountingSystem {
                id: guid::normalise(m.text_at("GUID")?),
                kind: m.f64_at("Typ").map_or(1, |k| k.round() as u32),
                tilt_deg: m.f64_at("NeigungRelativ_RAD")?.to_degrees(),
                table_along_m: m.f64_at("DimModulTisch/X").unwrap_or(0.0),
                table_depth_m: m.f64_at("DimModulTisch/Y").unwrap_or(0.0),
                modules_along: m
                    .f64_at("ModulAnzahl/Horz")
                    .map_or(1, |n| n.round().max(1.0) as u32),
                gap_m: m.f64_at("ModulAbst/Horz").unwrap_or(0.005),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(kind: u32, y: f64, e1: (f64, f64), e2: [f64; 5]) -> String {
        let [bl, tl, br, tr, h] = e2;
        format!(
            "<TeilKoerper><StandardDaten><Position><X>0</X><Y>{y}</Y><Z>0</Z></Position>\
             <Rotation><AzimutWinkel>180</AzimutWinkel></Rotation><AnwObjTyp>{kind}</AnwObjTyp>\
             <ZweifacheSkalierung><Ebene1><BreiteR>{}</BreiteR><TiefeR>{}</TiefeR></Ebene1>\
             <Ebene2><BreiteL>{bl}</BreiteL><TiefeL>{tl}</TiefeL><Hoehe>{h}</Hoehe>\
             <BreiteR>{br}</BreiteR><TiefeR>{tr}</TiefeR></Ebene2></ZweifacheSkalierung>\
             </StandardDaten></TeilKoerper>",
            e1.0, e1.1
        )
    }

    #[test]
    fn decodes_a_gable_dormer() {
        // Facing south (azimuth 180Â°: width to the east, depth to the north), 3 m wide,
        // 2.5 m deep, 2 m high from 10 m; a 1 m high roof whose ridge runs 4 m back.
        let xml = format!(
            "<ZeichenObjekt><SpezifDaten><Gaube>{}{}</Gaube></SpezifDaten></ZeichenObjekt>",
            part(91, 10.0, (3.0, 0.0), [0.0, 0.0, 3.0, 2.5, 2.0]),
            part(92, 12.0, (3.0, 2.5), [1.5, 0.0, 0.001, 4.0, 1.0]),
        );
        let doc = crate::xml::parse("t.xml", xml.as_bytes()).unwrap();
        let Some(SceneShape::Dormer { storey, roof }) = dormer(&doc) else {
            panic!("not a dormer");
        };
        let (outline, base, height) = storey.unwrap();
        assert!((base - 10.0).abs() < 1e-9 && (height - 2.0).abs() < 1e-9);
        let (min, max) = outline
            .iter()
            .fold(([f64::MAX; 2], [f64::MIN; 2]), |(lo, hi), p| {
                (
                    [lo[0].min(p[0]), lo[1].min(p[1])],
                    [hi[0].max(p[0]), hi[1].max(p[1])],
                )
            });
        assert!(min[0].abs() < 1e-9 && min[1].abs() < 1e-9);
        assert!((max[0] - 3.0).abs() < 1e-9 && (max[1] - 2.5).abs() < 1e-9);
        assert!(signed_area(&outline) > 0.0);
        // Gable triangle at the front, two roof slopes, a triangle at the back (the ridge's
        // ends merged, its sliver top dropped).
        let sizes: Vec<usize> = roof.iter().map(Vec::len).collect();
        assert_eq!(sizes, [3, 4, 3, 4]);
        let front = &roof[0];
        assert!(front.iter().all(|p| p[1].abs() < 1e-9));
        let top = front.iter().map(|p| p[2]).fold(f64::MIN, f64::max);
        assert!((top - 13.0).abs() < 1e-9);
        let back = roof.iter().flatten().map(|p| p[1]).fold(f64::MIN, f64::max);
        assert!((back - 4.0).abs() < 1e-9);
    }

    #[test]
    fn fits_a_face_frame() {
        // u at compass 201°, v turned 90° anticlockwise (111°), origin (5, -3).
        let t = 201f64.to_radians();
        let (fu, fv) = ([t.sin(), t.cos()], [-t.cos(), t.sin()]);
        let pts: Vec<UvWorld> = [[0.0, 0.0], [8.0, 1.0], [2.0, 6.0]]
            .iter()
            .map(|&[u, v]| {
                (
                    [u, v],
                    [5.0 + u * fu[0] + v * fv[0], -3.0 + u * fu[1] + v * fv[1]],
                )
            })
            .collect();
        let az = fit_face_frame(&pts).unwrap();
        assert!((az - 201.0).abs() < 1e-6, "{az}");
        // A mirror image does not fit a rotation; points too close give no frame.
        let mirrored: Vec<UvWorld> = pts.iter().map(|(uv, w)| (*uv, [-w[0], w[1]])).collect();
        assert!(fit_face_frame(&mirrored).is_none());
        assert!(fit_face_frame(&pts[..1]).is_none());
    }

    #[test]
    fn decodes_a_saw_tooth() {
        // Batimetal's layout: a 1 cm storey 66 m × 1.25 m and a roof without base whose
        // ridge (no depth) runs along the back, 0.83 m up.
        let etage = |s: String| s.replace("TeilKoerper", "Etage");
        let roof = part(92, 10.01, (0.0, 0.0), [0.0, 1.25, 66.0, 0.0, 0.83]).replace(
            "<Ebene1><BreiteR>0</BreiteR><TiefeR>0</TiefeR></Ebene1>",
            "",
        );
        let xml = format!(
            "<ZeichenObjekt><SpezifDaten><VarHaus>{}{}</VarHaus></SpezifDaten></ZeichenObjekt>",
            etage(part(91, 10.0, (66.0, 1.25), [0.0, 0.0, 66.0, 1.25, 0.01])),
            etage(roof),
        );
        let doc = crate::xml::parse("t.xml", xml.as_bytes()).unwrap();
        let Some(SceneShape::Dormer { storey, roof }) = saw_tooth(&doc) else {
            panic!("not decoded");
        };
        assert!(storey.is_none(), "a 1 cm storey is dropped");
        let pts: Vec<&Enu> = roof.iter().flatten().collect();
        let top = pts.iter().map(|p| p[2]).fold(f64::MIN, f64::max);
        assert!((top - 10.84).abs() < 1e-9);
        // The high edge is at the back (1.25 m north), the low one at the front.
        assert!(pts
            .iter()
            .filter(|p| p[2] > 10.8)
            .all(|p| (p[1] - 1.25).abs() < 1e-9));
        assert!(pts.iter().any(|p| p[2] < 10.02 && p[1].abs() < 1e-9));
    }

    #[test]
    fn a_dormer_without_parts_is_not_decoded() {
        let doc = crate::xml::parse(
            "t.xml",
            b"<ZeichenObjekt><SpezifDaten><Gaube/></SpezifDaten></ZeichenObjekt>",
        )
        .unwrap();
        assert!(dormer(&doc).is_none());
    }
}
