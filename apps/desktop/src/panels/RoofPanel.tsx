import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Button, Panel, Select, Stat, Toggle } from '@pv/ui';
import type {
  Lifeline,
  LifelineReport,
  ObstacleKind,
  RoofCovering,
  RoofFace,
  RoofObstacle,
  SupportDirection,
  SupportGridKind,
} from '../bindings';
import { commitFace } from '../editor2d/buildingCommands';
import {
  boxOf,
  footprintOf,
  newObstacle,
  outlineOf,
  withObstacles,
  type ObstacleBox,
} from '../editor2d/obstacles';
import { signedArea } from '../editor2d/polygonEdit';
import { NumberField, TextField } from '../forms/fields';
import { api, unwrap } from '../ipc';
import { useProjectStore } from '../store/project';
import { useSelectionStore } from '../store/selection';

const OBSTACLE_KINDS: readonly ObstacleKind[] = [
  'chimney',
  'skylight',
  'vent',
  'dormer',
  'keepOut',
];
type Covering = 'none' | RoofCovering;
const COVERINGS: readonly Covering[] = [
  'none',
  'tiles',
  'slates',
  'corrugatedFibreCement',
  'trapezoidalSheet',
  'standingSeam',
  'flatMembrane',
  'other',
];
/** What the fixations go to under each covering (`null`: none, ballasted flat roof). */
const DIRECTIONS: SupportDirection[] = ['upSlope', 'horizontal'];

const SUPPORT: Record<RoofCovering, SupportGridKind | null> = {
  tiles: 'rafters',
  slates: 'rafters',
  corrugatedFibreCement: 'rafters',
  trapezoidalSheet: 'rafters',
  standingSeam: 'standingSeam',
  flatMembrane: null,
  other: 'rafters',
};
/** Typical spacing of seams / rafters when a covering is chosen, m. */
const DEFAULT_SPACING: Record<SupportGridKind, number> = { standingSeam: 0.5, rafters: 0.8 };
/** Crests of a trapezoidal sheet (K2 BasicClip report Feller: 270 mm). */
const TRAPEZOID_CRESTS_M = 0.27;

/** Roof faces of the selected building; the selected face's name, covering, obstacles. */
export function RoofPanel() {
  const { t, i18n } = useTranslation();
  const summary = useProjectStore((s) => s.summary);
  const buildingId = useSelectionStore((s) => s.buildingId);
  const faceId = useSelectionStore((s) => s.faceId);
  const selectFace = useSelectionStore((s) => s.selectFace);
  const fmt = new Intl.NumberFormat(i18n.language, { maximumFractionDigits: 1 });
  const faces = summary?.roofFaces.filter((f) => f.face.buildingId === buildingId) ?? [];
  if (!summary || !buildingId) {
    return (
      <Panel title={t('roof.facesTitle')}>
        <p className="panel-hint">{t('building.none')}</p>
      </Panel>
    );
  }
  const face = faces.find((f) => f.face.id === faceId)?.face ?? null;
  return (
    <>
      <Panel title={t('roof.facesTitle')}>
        <ul className="face-list">
          {faces.map(({ face: f }) => (
            <li key={f.id}>
              <button
                type="button"
                className="face-list__item"
                aria-current={f.id === faceId ? 'true' : undefined}
                onClick={() => {
                  selectFace(f.id, f.buildingId);
                }}
              >
                <span>{f.name}</span>
                <span className="face-list__meta">
                  {t('roof.faceMeta', {
                    tilt: fmt.format(f.tiltDeg),
                    azimuth: fmt.format(f.azimuthDeg),
                  })}
                </span>
              </button>
            </li>
          ))}
        </ul>
        {faces.length === 0 && <p className="panel-hint">{t('roof.noFaces')}</p>}
      </Panel>
      {face ? (
        <FaceForm key={face.id} face={face} />
      ) : (
        faces.length > 0 && (
          <Panel title={t('roof.faceTitle')}>
            <p className="panel-hint">{t('roof.noFace')}</p>
          </Panel>
        )
      )}
    </>
  );
}

function FaceForm({ face }: { face: RoofFace }) {
  const { t, i18n } = useTranslation();
  const fmt = new Intl.NumberFormat(i18n.language, { maximumFractionDigits: 1 });
  const outline = outlineOf(face);
  const area = Math.abs(signedArea(outline.verticesUv.map(([u, v]) => [u, v] as const)));
  const grid = face.supportGrid ?? null;
  // Faces from before the covering list: a seam grid reads as a standing-seam roof.
  const covering: Covering =
    face.covering ?? (grid?.kind === 'standingSeam' ? 'standingSeam' : grid ? 'other' : 'none');
  const obstacles = outline.obstacles;

  const setObstacles = (next: RoofObstacle[]) => commitFace(withObstacles(face, next));
  const setObstacle = (i: number, o: RoofObstacle) =>
    setObstacles(obstacles.map((x, k) => (k === i ? o : x)));
  const setBox = (i: number, o: RoofObstacle, patch: Partial<ObstacleBox>) =>
    setObstacle(i, { ...o, footprintUv: footprintOf({ ...boxOf(o.footprintUv), ...patch }) });

  return (
    <Panel title={t('roof.faceTitle')}>
      <TextField
        label={t('roof.faceName')}
        value={face.name}
        onCommit={(name) => commitFace({ ...face, name })}
      />
      <Stat label={t('roof.tilt')} value={`${fmt.format(face.tiltDeg)}°`} />
      <Stat label={t('roof.azimuth')} value={`${fmt.format(face.azimuthDeg)}°`} />
      <Stat label={t('roof.area')} value={`${fmt.format(area)} m²`} />
      <Select<Covering>
        label={t('roof.covering')}
        value={covering}
        options={COVERINGS.map((c) => ({ value: c, label: t(`roof.coverings.${c}`) }))}
        onChange={(c) => {
          const kind = c === 'none' ? null : SUPPORT[c];
          void commitFace({
            ...face,
            covering: c === 'none' ? null : c,
            supportGrid:
              kind === null
                ? null
                : {
                    kind,
                    // Seams and sheet crests run up the slope; rafters or purlins keep theirs.
                    direction:
                      kind === 'rafters' && c !== 'trapezoidalSheet'
                        ? (grid?.direction ?? 'upSlope')
                        : 'upSlope',
                    originM: grid?.originM ?? 0,
                    crestSpacingM: grid?.crestSpacingM ?? null,
                    spacingM:
                      c === 'trapezoidalSheet'
                        ? covering === c && grid
                          ? grid.spacingM
                          : TRAPEZOID_CRESTS_M
                        : grid?.kind === kind && covering !== 'trapezoidalSheet'
                          ? grid.spacingM
                          : DEFAULT_SPACING[kind],
                  },
          });
        }}
      />
      {grid && (
        <>
          {grid.kind === 'rafters' && covering !== 'trapezoidalSheet' && (
            <Select<SupportDirection>
              label={t('roof.supports')}
              value={grid.direction ?? 'upSlope'}
              options={DIRECTIONS.map((d) => ({ value: d, label: t(`roof.directions.${d}`) }))}
              onChange={(direction) =>
                void commitFace({ ...face, supportGrid: { ...grid, direction } })
              }
            />
          )}
          <NumberField
            label={t(covering === 'trapezoidalSheet' ? 'roof.spacingCrests' : 'roof.spacing')}
            unit="m"
            value={grid.spacingM}
            min={0.1}
            max={5}
            decimals={3}
            onCommit={(v) =>
              v === null
                ? Promise.resolve(false)
                : commitFace({ ...face, supportGrid: { ...grid, spacingM: v } })
            }
          />
          {grid.direction === 'horizontal' && (
            <NumberField
              label={t('roof.crestSpacing')}
              unit="m"
              value={grid.crestSpacingM ?? null}
              min={0.01}
              max={2}
              decimals={3}
              onCommit={(v) => commitFace({ ...face, supportGrid: { ...grid, crestSpacingM: v } })}
            />
          )}
          <NumberField
            label={t('roof.gridOrigin')}
            unit="m"
            value={grid.originM}
            min={-50}
            max={50}
            decimals={3}
            onCommit={(v) =>
              v === null
                ? Promise.resolve(false)
                : commitFace({ ...face, supportGrid: { ...grid, originM: v } })
            }
          />
        </>
      )}
      {face.tiltDeg < 5 && <GuardrailEdges face={face} />}
      <LifelineSection face={face} />
      <h3 className="panel-subtitle">{t('obstacles.title')}</h3>
      {obstacles.length === 0 && <p className="panel-hint">{t('obstacles.none')}</p>}
      <ol className="obstacle-list">
        {obstacles.map((o, i) => {
          const box = boxOf(o.footprintUv);
          return (
            <li key={i} className="obstacle-list__item">
              <TextField
                label={t('obstacles.name')}
                value={o.name}
                onCommit={(name) => setObstacle(i, { ...o, name })}
              />
              <Select<ObstacleKind>
                label={t('obstacles.kind')}
                value={o.kind}
                options={OBSTACLE_KINDS.map((k) => ({
                  value: k,
                  label: t(`obstacles.kinds.${k}`),
                }))}
                onChange={(kind) => {
                  void setObstacle(i, { ...o, kind });
                }}
              />
              <div className="form-grid">
                <NumberField
                  label={t('obstacles.u')}
                  unit="m"
                  value={box.u}
                  min={-5}
                  max={face.widthM + 5}
                  onCommit={(v) => (v === null ? Promise.resolve(false) : setBox(i, o, { u: v }))}
                />
                <NumberField
                  label={t('obstacles.v')}
                  unit="m"
                  value={box.v}
                  min={-5}
                  max={face.heightM + 5}
                  onCommit={(v) => (v === null ? Promise.resolve(false) : setBox(i, o, { v }))}
                />
                <NumberField
                  label={t('obstacles.width')}
                  unit="m"
                  value={box.width}
                  min={0.05}
                  max={50}
                  onCommit={(v) =>
                    v === null ? Promise.resolve(false) : setBox(i, o, { width: v })
                  }
                />
                <NumberField
                  label={t('obstacles.length')}
                  unit="m"
                  value={box.length}
                  min={0.05}
                  max={50}
                  onCommit={(v) =>
                    v === null ? Promise.resolve(false) : setBox(i, o, { length: v })
                  }
                />
                <NumberField
                  label={t('obstacles.height')}
                  unit="m"
                  value={o.heightM}
                  min={0}
                  max={20}
                  onCommit={(v) =>
                    v === null ? Promise.resolve(false) : setObstacle(i, { ...o, heightM: v })
                  }
                />
              </div>
              <Button
                variant="secondary"
                onClick={() => void setObstacles(obstacles.filter((_, k) => k !== i))}
              >
                {t('obstacles.delete')}
              </Button>
            </li>
          );
        })}
      </ol>
      <Button
        variant="secondary"
        onClick={() =>
          void setObstacles([
            ...obstacles,
            newObstacle(face, 'chimney', t('obstacles.defaultName', { n: obstacles.length + 1 })),
          ])
        }
      >
        {t('obstacles.add')}
      </Button>
    </Panel>
  );
}

/** Edges of a flat roof with a guardrail (instead of a parapet): drawn on the house plans. */
function GuardrailEdges({ face }: { face: RoofFace }) {
  const { t, i18n } = useTranslation();
  const fmt = new Intl.NumberFormat(i18n.language, { maximumFractionDigits: 1 });
  const outline = outlineOf(face);
  const vs = outline.verticesUv;
  return (
    <>
      <h3 className="panel-subtitle">{t('roof.guardrails')}</h3>
      <p className="panel-hint">{t('roof.guardrailsHint')}</p>
      {vs.map(([u, v], i) => {
        const [u2, v2] = vs[(i + 1) % vs.length] ?? [u, v];
        const kind = outline.edgeKinds[i];
        return (
          <Toggle
            key={i}
            label={t('roof.edgeLabel', {
              n: i + 1,
              length: fmt.format(Math.hypot(u2 - u, v2 - v)),
            })}
            checked={kind === 'guardrail'}
            onChange={(on) => {
              void commitFace({
                ...face,
                outline: {
                  ...outline,
                  edgeKinds: outline.edgeKinds.map((k, j) =>
                    j === i ? (on ? 'guardrail' : 'parapet') : k,
                  ),
                },
              });
            }}
          />
        );
      })}
    </>
  );
}

/** Flatter than this, a face is a flat roof for the lifeline (`pv-layout::lifeline`) [deg]. */
const LIFELINE_FLAT_DEG = 10;

/** As `pv_model::Lifeline::proposal`: Swiss rules (Suva 44066 / 44096). */
export function lifelineProposal(flat: boolean): Lifeline {
  return { insetM: flat ? 2.5 : 0, maxSpanM: 7.5 };
}

/** Lifeline of a face: on or off, its distance and post spacing, what it gives. */
function LifelineSection({ face }: { face: RoofFace }) {
  const { t, i18n } = useTranslation();
  const summary = useProjectStore((s) => s.summary);
  const fmt = new Intl.NumberFormat(i18n.language, { maximumFractionDigits: 1 });
  const [reports, setReports] = useState<LifelineReport[]>([]);
  useEffect(() => {
    let live = true;
    unwrap(api.lifelines())
      .then((r) => {
        if (live) setReports(r);
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [summary]);
  const flat = Math.abs(face.tiltDeg) < LIFELINE_FLAT_DEG;
  const outline = outlineOf(face);
  const settings = outline.lifeline ?? null;
  const report = reports.find((r) => r.face === face.id);
  const set = (lifeline: Lifeline | null) => {
    const next = { ...outline };
    if (lifeline) next.lifeline = lifeline;
    else delete next.lifeline;
    return commitFace({ ...face, outline: next });
  };
  return (
    <div className="lifeline" data-lifeline>
      <h3 className="panel-subtitle">{t('roof.lifeline.title')}</h3>
      <Toggle
        label={t('roof.lifeline.on')}
        checked={settings !== null}
        onChange={(on) => void set(on ? lifelineProposal(flat) : null)}
      />
      {settings && (
        <>
          <div className="form-grid">
            <NumberField
              label={t(flat ? 'roof.lifeline.insetFlat' : 'roof.lifeline.insetRidge')}
              unit="m"
              value={settings.insetM}
              min={0}
              max={50}
              decimals={2}
              onCommit={(v) =>
                v === null ? Promise.resolve(false) : set({ ...settings, insetM: v })
              }
            />
            <NumberField
              label={t('roof.lifeline.span')}
              unit="m"
              value={settings.maxSpanM}
              min={1}
              max={30}
              decimals={1}
              onCommit={(v) =>
                v === null ? Promise.resolve(false) : set({ ...settings, maxSpanM: v })
              }
            />
          </div>
          <div className="library__actions">
            <Button variant="secondary" onClick={() => void set(lifelineProposal(flat))}>
              {t('roof.lifeline.propose')}
            </Button>
          </div>
          {report?.issue ? (
            <p className="panel-hint">{t(`roof.${report.issue}`)}</p>
          ) : (
            report && (
              <p className="panel-hint">
                {t('roof.lifeline.result', {
                  length: fmt.format(report.lengthM),
                  posts: report.posts.length,
                })}
              </p>
            )
          )}
          {report && (
            <p className="panel-hint">
              {t(report.fallHeightM < 3 ? 'roof.lifeline.fallLow' : 'roof.lifeline.fallHigh', {
                height: fmt.format(report.fallHeightM),
              })}
            </p>
          )}
        </>
      )}
      <p className="panel-hint">
        {t(flat ? 'roof.lifeline.hintFlat' : 'roof.lifeline.hintPitched')}
      </p>
    </div>
  );
}
