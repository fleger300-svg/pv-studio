import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Button, Panel, Select, Stat, Toggle } from '@pv/ui';
import type {
  LossBasis,
  CablingReport,
  CablingSettings_Serialize,
  Containment,
  ContainmentFit,
  DcInstall,
  Insulation,
  InverterUnit_Serialize,
  Issue,
  ProjectSummary,
  RouteKind,
  Wiring_Serialize,
} from '../bindings';
import { runCommand, toCommandError } from '../commands/runCommand';
import { NumberField } from '../forms/fields';
import { api, unwrap } from '../ipc';
import { useCablingStore } from '../store/cabling';
import { useToastStore } from '../store/toast';
import { CABLE_TOTAL_KEYS, MOUNT_HEIGHT_M, placeBoard, saveRoute } from './wiringModel';
import { sectionSheet } from './sectionDxf';
import { sheetLayers, toDxf } from '../stringPlan/model';

function report(e: unknown) {
  useToastStore.getState().push(toCommandError(e));
}

async function setWiring(wiring: Wiring_Serialize): Promise<boolean> {
  return (await runCommand('apply', { type: 'SetWiring', wiring })) !== null;
}

/** Foot of the building its first string sits on (or of the first building). */
function buildingFoot(
  summary: ProjectSummary,
  wiring: Wiring_Serialize,
  inverter: string,
): [number, number, number] | null {
  const first = wiring.strings.find((s) => s.inverter === inverter)?.modules[0];
  const array = summary.arrays.find((a) => a.array.id === first?.array)?.array;
  const face = summary.roofFaces.find((f) => f.face.id === array?.roofFaceId)?.face;
  const building =
    summary.buildings.find((b) => b.id === face?.buildingId) ?? summary.buildings.at(0);
  if (!building) return null;
  const [x, y, z] = building.origin;
  return [x, y, z + MOUNT_HEIGHT_M];
}

/**
 * Cabling (M5): where each inverter hangs and how long its AC line is, then the cable of every
 * string (length, section, voltage drop), string fuses, the AC line (breaker, section), the
 * cable to order and the protections to plan.
 */
export function CablingPanel({
  summary,
  wiring,
}: {
  summary: ProjectSummary;
  wiring: Wiring_Serialize;
}) {
  const { t, i18n } = useTranslation();
  const [cabling, setCabling] = useState<CablingReport | null>(null);
  const placing = useCablingStore((s) => s.placing);
  const setPlacing = useCablingStore((s) => s.setPlacing);
  const placingBoard = useCablingStore((s) => s.placingBoard);
  const setPlacingBoard = useCablingStore((s) => s.setPlacingBoard);
  const draft = useCablingStore((s) => s.draft);
  const startDraft = useCablingStore((s) => s.startDraft);
  const cancelDraft = useCablingStore((s) => s.cancelDraft);
  useEffect(() => {
    unwrap(api.cablingReport()).then(setCabling).catch(report);
  }, [summary]);
  // Leaving the step drops a pending click placement or drawing.
  useEffect(
    () => () => {
      setPlacing(null);
    },
    [setPlacing],
  );
  const board = wiring.cabling.boardPosition ?? null;
  /** Route of an inverter, its state and its buttons. */
  const routeRow = (inverter: string, kind: RouteKind) => {
    const r = cabling?.routes.find((x) => x.inverter === inverter && x.kind === kind);
    const drawing = draft?.inverter === inverter && draft.kind === kind;
    const state = r
      ? t(r.drawn ? 'cabling.routeDrawn' : 'cabling.routeProposed', {
          length: fmt(r.lengthM, 1),
        })
      : t(kind === 'dc' ? 'cabling.routeNoneDc' : 'cabling.routeNoneAc');
    return (
      <div className="cabling__route" data-route={kind}>
        <p className="panel-hint">
          <strong>{t(kind === 'dc' ? 'cabling.routeDc' : 'cabling.routeAc')}</strong> : {state}
        </p>
        <div className="library__actions">
          <Button
            variant={drawing ? 'primary' : 'secondary'}
            onClick={() => {
              if (drawing) cancelDraft();
              else startDraft(inverter, kind);
            }}
          >
            {t(drawing ? 'cabling.routeCancel' : 'cabling.routeDraw')}
          </Button>
          {r && !r.drawn && (
            <Button
              variant="secondary"
              onClick={() => void saveRoute(summary, inverter, kind, r.points).catch(report)}
            >
              {t('cabling.routeKeep')}
            </Button>
          )}
          {r?.drawn && (
            <Button
              variant="secondary"
              onClick={() => void saveRoute(summary, inverter, kind, null).catch(report)}
            >
              {t('cabling.routeErase')}
            </Button>
          )}
        </div>
        {drawing && (
          <p className="panel-hint">
            {t(kind === 'dc' ? 'cabling.routeHintDc' : 'cabling.routeHintAc', {
              count: draft.points.length,
            })}
          </p>
        )}
      </div>
    );
  };
  if (wiring.inverters.length === 0) return null;
  const fmt = (v: number, digits = 1) =>
    new Intl.NumberFormat(i18n.language, { maximumFractionDigits: digits }).format(v);
  /** Sets (or, with `null`, clears) an inverter's position and AC length. */
  const setInverter = (
    id: string,
    patch: { position?: [number, number, number] | null; acLengthM?: number | null },
  ) =>
    setWiring({
      ...wiring,
      inverters: wiring.inverters.map((i) => {
        if (i.id !== id) return i;
        const next: InverterUnit_Serialize = { ...i };
        if (patch.position !== undefined) {
          if (patch.position === null) delete next.position;
          else next.position = patch.position;
        }
        if (patch.acLengthM !== undefined) {
          if (patch.acLengthM === null) delete next.acLengthM;
          else next.acLengthM = patch.acLengthM;
        }
        return next;
      }),
    });
  const stringName = (id: string) => {
    const s = wiring.strings.find((x) => x.id === id);
    const inv = wiring.inverters.find((i) => i.id === s?.inverter);
    const k = wiring.strings
      .filter((x) => x.inverter === s?.inverter)
      .findIndex((x) => x.id === id);
    return `${inv?.name ?? ''}·${String(k + 1)}`;
  };
  const inverterName = (id: string) => wiring.inverters.find((i) => i.id === id)?.name ?? '';
  const num =
    (apply: (v: number) => Promise<boolean>) =>
    (v: number | null): Promise<boolean> =>
      v === null ? Promise.resolve(false) : apply(v);

  return (
    <>
      <Panel title={t('cabling.title')}>
        {wiring.inverters.map((inv) => {
          const foot = buildingFoot(summary, wiring, inv.id);
          const p = inv.position ?? null;
          const setAxis = (k: 0 | 1 | 2) =>
            num((v) => {
              const base = p ?? foot ?? [0, 0, 0];
              const next: [number, number, number] = [base[0], base[1], base[2]];
              next[k] = v;
              return setInverter(inv.id, { position: next });
            });
          return (
            <div key={inv.id} className="cabling__inverter">
              <h3 className="panel-subtitle">{inv.name}</h3>
              <div className="form-grid">
                <NumberField
                  label={t('cabling.east')}
                  unit="m"
                  decimals={1}
                  min={-100000}
                  max={100000}
                  value={p ? p[0] : null}
                  placeholder={t('cabling.notPlaced')}
                  onCommit={setAxis(0)}
                />
                <NumberField
                  label={t('cabling.north')}
                  unit="m"
                  decimals={1}
                  min={-100000}
                  max={100000}
                  value={p ? p[1] : null}
                  placeholder={t('cabling.notPlaced')}
                  onCommit={setAxis(1)}
                />
                <NumberField
                  label={t('cabling.height')}
                  unit="m"
                  decimals={1}
                  min={-100}
                  max={500}
                  value={p ? p[2] : null}
                  placeholder={t('cabling.notPlaced')}
                  onCommit={setAxis(2)}
                />
                <NumberField
                  label={t('cabling.acLength')}
                  unit="m"
                  decimals={0}
                  min={0}
                  max={1000}
                  allowEmpty
                  value={inv.acLengthM ?? null}
                  placeholder={(() => {
                    const r = cabling?.routes.find((x) => x.inverter === inv.id && x.kind === 'ac');
                    return fmt(r ? r.lengthM : wiring.cabling.defaultAcLengthM, 0);
                  })()}
                  onCommit={(v) => setInverter(inv.id, { acLengthM: v })}
                />
              </div>
              <div className="library__actions">
                <Button
                  variant={placing === inv.id ? 'primary' : 'secondary'}
                  onClick={() => {
                    setPlacing(placing === inv.id ? null : inv.id);
                  }}
                >
                  {t('cabling.placeByClick')}
                </Button>
                {foot && (
                  <Button
                    variant="secondary"
                    onClick={() => void setInverter(inv.id, { position: foot })}
                  >
                    {t('cabling.placeAtFoot')}
                  </Button>
                )}
                {p && (
                  <Button
                    variant="secondary"
                    onClick={() => void setInverter(inv.id, { position: null })}
                  >
                    {t('cabling.unplace')}
                  </Button>
                )}
              </div>
              {placing === inv.id && <p className="panel-hint">{t('cabling.placingHint')}</p>}
              {routeRow(inv.id, 'dc')}
              {routeRow(inv.id, 'ac')}
            </div>
          );
        })}
        <div className="cabling__board">
          <h3 className="panel-subtitle">{t('cabling.board')}</h3>
          <p className="panel-hint">
            {board
              ? t('cabling.boardAt', {
                  east: fmt(board[0], 1),
                  north: fmt(board[1], 1),
                  height: fmt(board[2], 1),
                })
              : t('cabling.boardNotPlaced')}
          </p>
          <div className="library__actions">
            <Button
              variant={placingBoard ? 'primary' : 'secondary'}
              onClick={() => {
                setPlacingBoard(!placingBoard);
              }}
            >
              {t('cabling.placeBoard')}
            </Button>
            {board && (
              <Button
                variant="secondary"
                onClick={() => void placeBoard(summary, null).catch(report)}
              >
                {t('cabling.unplaceBoard')}
              </Button>
            )}
          </div>
          {placingBoard && <p className="panel-hint">{t('cabling.placingBoardHint')}</p>}
        </div>
        <p className="panel-hint">{t('cabling.placeHint')}</p>
        {cabling && <IssueList issues={cabling.issues} />}
      </Panel>

      {cabling && cabling.strings.length > 0 && (
        <Panel title={t('cabling.dcTitle')}>
          <table className="library__table">
            <thead>
              <tr>
                <th>{t('cabling.string')}</th>
                <th>{t('cabling.length')}</th>
                <th>{t('cabling.section')}</th>
                <th title={t('cabling.drop')}>{t('cabling.dropShort')}</th>
                <th title={t('cabling.annualLoss')}>{t('cabling.annualShort')}</th>
              </tr>
            </thead>
            <tbody>
              {cabling.strings.map((c) => (
                <tr key={c.string}>
                  <td>{stringName(c.string)}</td>
                  <td
                    title={t('cabling.lengthDetail', {
                      plus: fmt(c.plusM),
                      minus: fmt(c.minusM),
                      jumpers: fmt(c.jumpersM),
                    })}
                  >
                    {fmt(c.lengthM)} m
                  </td>
                  <td>{fmt(c.sectionMm2)} mm²</td>
                  <td title={`${t('cabling.loss')} : ${fmt(c.lossW, 0)} W`}>
                    {fmt(c.dropPct, 2)} %
                  </td>
                  <td>{fmt(c.annualLossPct, 2)} %</td>
                </tr>
              ))}
            </tbody>
          </table>
          {cabling.fuses.some((f) => f.fuseA != null) && (
            <ul className="issue-list">
              {cabling.fuses
                .filter((f) => f.fuseA != null)
                .map((f) => (
                  <li key={`${f.inverter}-${String(f.tracker)}`} className="issue issue--info">
                    {t('cabling.fuse', {
                      inverter: inverterName(f.inverter),
                      tracker: f.tracker + 1,
                      strings: f.strings,
                      fuse: f.fuseA ?? 0,
                    })}
                  </li>
                ))}
            </ul>
          )}
        </Panel>
      )}

      {cabling && cabling.ac.length > 0 && (
        <Panel title={t('cabling.acTitle')}>
          {cabling.ac.map((a) => (
            <div key={a.inverter} className="form-grid">
              <Stat label={t('cabling.inverter')} value={inverterName(a.inverter)} />
              <Stat
                label={t('cabling.length')}
                value={`${fmt(a.lengthM)} m${a.given ? '' : ` (${t('cabling.assumed')})`}`}
              />
              <Stat label={t('cabling.current')} value={`${fmt(a.currentA)} A`} />
              <Stat label={t('cabling.breaker')} value={`${fmt(a.breakerA, 0)} A`} />
              <Stat
                label={t('cabling.section')}
                value={t(a.phases >= 3 ? 'cabling.acCable3' : 'cabling.acCable1', {
                  section: fmt(a.sectionMm2),
                })}
              />
              <Stat label={t('cabling.drop')} value={`${fmt(a.dropPct, 2)} %`} />
              <Stat label={t('cabling.annualLoss')} value={`${fmt(a.annualLossPct, 2)} %`} />
            </div>
          ))}
        </Panel>
      )}

      {cabling && cabling.containments.length > 0 && (
        <Panel title={t('cabling.containmentTitle')}>
          {cabling.containments.map((x) => (
            <div key={x.inverter} className="containment">
              <ul className="obstacle-list">
                {[
                  [t('cabling.inverter'), inverterName(x.inverter)],
                  [
                    t(`cabling.containments.${x.fit.kind}`),
                    `${x.fit.runs > 1 ? `${String(x.fit.runs)} × ` : ''}${sizeLabel(x.fit, fmt)}`,
                  ],
                  [
                    t('cabling.fill'),
                    `${fmt(x.fit.fillPct, 0)} % / ${fmt(x.fit.fillLimitPct, 0)} %`,
                  ],
                  [t('cabling.routeLength'), `${fmt(x.lengthM)} m`],
                  [t('cabling.bunched', { count: x.fit.circuits }), `k = ${fmt(x.fit.kGroup, 2)}`],
                  [t('cabling.capacity'), `${fmt(x.fit.iZA)} A ≥ ${fmt(x.fit.iBA)} A`],
                ].map(([label, value]) => (
                  <li key={label} className="obstacle-list__item">
                    <span>{label}</span>
                    <span>{value}</span>
                  </li>
                ))}
              </ul>
              <CrossSection fit={x.fit} />
              <Button
                variant="secondary"
                onClick={() => {
                  const caption = `${inverterName(x.inverter)} · ${t(`cabling.containments.${x.fit.kind}`)} ${sizeLabel(x.fit, fmt)}`;
                  const sheet = sectionSheet(x.fit, caption);
                  void unwrap(
                    api.saveDrawing(
                      `${t('cabling.sectionFileName')} - ${inverterName(x.inverter)}.dxf`,
                      'dxf',
                      toDxf(sheet, t, sheetLayers(sheet)),
                      null,
                    ),
                  )
                    .then((saved) => {
                      if (saved)
                        useToastStore
                          .getState()
                          .push({ key: 'stringPlan.ui.saved', params: { path: saved } });
                    })
                    .catch((e: unknown) => {
                      useToastStore.getState().push(toCommandError(e));
                    });
                }}
              >
                {t('cabling.sectionDxf')}
              </Button>
            </div>
          ))}
          <p className="panel-hint">{t('cabling.containmentHint')}</p>
        </Panel>
      )}

      {cabling && cabling.acContainments.length > 0 && (
        <Panel title={t('cabling.acContainmentTitle')}>
          {cabling.acContainments.map((x) => (
            <div key={x.inverter} className="containment">
              <ul className="obstacle-list">
                {[
                  [t('cabling.inverter'), inverterName(x.inverter)],
                  [t(`cabling.containments.${x.fit.kind}`), sizeLabel(x.fit, fmt)],
                  [
                    t('cabling.fill'),
                    `${fmt(x.fit.fillPct, 0)} % / ${fmt(x.fit.fillLimitPct, 0)} %`,
                  ],
                  [t('cabling.routeLength'), `${fmt(x.lengthM)} m`],
                ].map(([label, value]) => (
                  <li key={label} className="obstacle-list__item">
                    <span>{label}</span>
                    <span>{value}</span>
                  </li>
                ))}
              </ul>
              <CrossSection fit={x.fit} />
            </div>
          ))}
          <p className="panel-hint">{t('cabling.acContainmentHint')}</p>
        </Panel>
      )}

      {cabling && cabling.totals.length > 0 && (
        <Panel title={t('cabling.totalsTitle')}>
          <ul className="obstacle-list">
            {cabling.totals.map((c) => (
              <li key={`${c.kind}-${String(c.sectionMm2)}`} className="obstacle-list__item">
                <span>
                  {t(CABLE_TOTAL_KEYS[c.kind] ?? 'cabling.totalAc', {
                    section: fmt(c.sectionMm2),
                    cores: c.cores,
                  })}
                </span>
                <span>{fmt(c.lengthM, 0)} m</span>
              </li>
            ))}
          </ul>
          <p className="panel-hint">{t('cabling.totalsHint')}</p>
        </Panel>
      )}

      {cabling && cabling.recommendations.length > 0 && (
        <Panel title={t('cabling.protectionsTitle')}>
          <IssueList issues={cabling.recommendations} />
        </Panel>
      )}

      <CablingSettingsForm wiring={wiring} />
    </>
  );
}

function sizeLabel(f: ContainmentFit, fmt: (v: number, d?: number) => string): string {
  return f.kind === 'tube' || f.kind === 'tubeInGround'
    ? `Ø ${fmt(f.size.outerMm, 0)} / ${fmt(f.size.innerMm, 0)} mm`
    : `${fmt(f.size.outerMm, 0)} × ${fmt(f.size.innerMm, 0)} mm`;
}

const CABLE_COLORS: Record<string, string> = {
  'dc+': '#c62828',
  'dc-': '#1565c0',
  pe: '#2e7d32',
  ac: '#6d4c41',
};

/** Section of the containment: its outline and the cables laid in it (millimetres). */
function CrossSection({ fit }: { fit: ContainmentFit }) {
  const { t } = useTranslation();
  const tube = fit.kind === 'tube' || fit.kind === 'tubeInGround';
  const pad = 4;
  if (tube) {
    const ro = fit.size.outerMm / 2;
    const ri = fit.size.innerMm / 2;
    const v = ro + pad;
    return (
      <svg
        className="containment__section"
        viewBox={`${String(-v)} ${String(-v)} ${String(2 * v)} ${String(2 * v)}`}
        role="img"
        aria-label={t('cabling.sectionDrawing')}
      >
        <circle cx={0} cy={0} r={ro} fill="none" stroke="currentColor" strokeWidth={0.6} />
        <circle cx={0} cy={0} r={ri} fill="none" stroke="currentColor" strokeWidth={0.4} />
        {fit.cables.map((c, i) => (
          <circle
            key={i}
            cx={c.x}
            cy={-c.y}
            r={c.r}
            fill={CABLE_COLORS[c.kind] ?? '#888'}
            fillOpacity={0.25}
            stroke={CABLE_COLORS[c.kind] ?? '#888'}
            strokeWidth={0.4}
          />
        ))}
      </svg>
    );
  }
  const w = fit.size.outerMm;
  const h = fit.size.innerMm;
  return (
    <svg
      className="containment__section"
      viewBox={`${String(-pad)} ${String(-pad)} ${String(w + 2 * pad)} ${String(h + 2 * pad)}`}
      role="img"
      aria-label={t('cabling.sectionDrawing')}
    >
      <polyline
        points={`0,0 0,${String(h)} ${String(w)},${String(h)} ${String(w)},0`}
        fill="none"
        stroke="currentColor"
        strokeWidth={0.8}
      />
      {fit.kind === 'duct' && (
        <line
          x1={0}
          y1={0}
          x2={w}
          y2={0}
          stroke="currentColor"
          strokeWidth={0.6}
          strokeDasharray="3 2"
        />
      )}
      {fit.cables.map((c, i) => (
        <circle
          key={i}
          cx={c.x}
          cy={h - c.y}
          r={c.r}
          fill={CABLE_COLORS[c.kind] ?? '#888'}
          fillOpacity={0.25}
          stroke={CABLE_COLORS[c.kind] ?? '#888'}
          strokeWidth={0.4}
        />
      ))}
    </svg>
  );
}

function IssueList({ issues }: { issues: Issue[] }) {
  const { t } = useTranslation();
  if (issues.length === 0) return null;
  return (
    <ul className="issue-list">
      {issues.map((i, k) => (
        <li key={`${i.key}-${String(k)}`} className={`issue issue--${i.severity}`}>
          {t(i.key, i.params)}
        </li>
      ))}
    </ul>
  );
}

function CablingSettingsForm({ wiring }: { wiring: Wiring_Serialize }) {
  const { t } = useTranslation();
  const c = wiring.cabling;
  const set = (patch: Partial<CablingSettings_Serialize>) =>
    setWiring({ ...wiring, cabling: { ...c, ...patch } });
  const num =
    (apply: (v: number) => Promise<boolean>) =>
    (v: number | null): Promise<boolean> =>
      v === null ? Promise.resolve(false) : apply(v);
  return (
    <Panel title={t('cabling.settings')}>
      <Select<LossBasis>
        label={t('cabling.lossBasis')}
        value={c.lossBasis}
        options={(['stc', 'annual'] as const).map((v) => ({
          value: v,
          label: t(`cabling.lossBases.${v}`),
        }))}
        onChange={(v) => void set({ lossBasis: v })}
      />
      <p className="panel-hint">{t('cabling.lossHint')}</p>
      <div className="form-grid">
        <NumberField
          label={t('cabling.maxDcDrop')}
          unit="%"
          decimals={1}
          value={c.maxDcDropPct}
          min={0.1}
          max={10}
          onCommit={num((v) => set({ maxDcDropPct: v }))}
        />
        <NumberField
          label={t('cabling.maxAcDrop')}
          unit="%"
          decimals={1}
          value={c.maxAcDropPct}
          min={0.1}
          max={10}
          onCommit={num((v) => set({ maxAcDropPct: v }))}
        />
        <NumberField
          label={t('cabling.maxTotalDrop')}
          unit="%"
          decimals={1}
          value={c.maxTotalDropPct}
          min={0.1}
          max={20}
          onCommit={num((v) => set({ maxTotalDropPct: v }))}
        />
        {c.lossBasis === 'annual' && (
          <NumberField
            label={t('cabling.annualFactor')}
            decimals={2}
            value={c.annualLossFactor}
            min={0.05}
            max={1}
            onCommit={num((v) => set({ annualLossFactor: v }))}
          />
        )}
        <NumberField
          label={t('cabling.reserve')}
          unit="%"
          decimals={0}
          value={c.routingReservePct}
          min={0}
          max={100}
          onCommit={num((v) => set({ routingReservePct: v }))}
        />
        <NumberField
          label={t('cabling.defaultRun')}
          unit="m"
          decimals={0}
          value={c.defaultDcRunM}
          min={0}
          max={1000}
          onCommit={num((v) => set({ defaultDcRunM: v }))}
        />
        <NumberField
          label={t('cabling.defaultAc')}
          unit="m"
          decimals={0}
          value={c.defaultAcLengthM}
          min={0}
          max={1000}
          onCommit={num((v) => set({ defaultAcLengthM: v }))}
        />
        <NumberField
          label={t('cabling.moduleFuse')}
          unit="A"
          decimals={0}
          value={c.moduleMaxFuseA}
          min={1}
          max={100}
          onCommit={num((v) => set({ moduleMaxFuseA: v }))}
        />
      </div>
      <Toggle
        label={t('cabling.lightning')}
        checked={c.lightningProtection}
        onChange={(v) => void set({ lightningProtection: v })}
      />
      <h4 className="panel-subtitle">{t('cabling.installTitle')}</h4>
      <Select<DcInstall>
        label={t('cabling.dcInstall')}
        value={c.dcInstall}
        options={(['air', 'surface', 'touching', 'soil'] as const).map((v) => ({
          value: v,
          label: t(`cabling.dcInstalls.${v}`),
        }))}
        onChange={(v) => void set({ dcInstall: v })}
      />
      <Select<Containment>
        label={t('cabling.containment')}
        value={c.containment}
        options={(['tube', 'tubeInGround', 'meshTray', 'duct'] as const).map((v) => ({
          value: v,
          label: t(`cabling.containments.${v}`),
        }))}
        onChange={(v) => void set({ containment: v })}
      />
      <div className="form-grid">
        <NumberField
          label={t('cabling.dcAmbient')}
          unit="°C"
          decimals={0}
          value={c.dcAmbientC}
          min={-30}
          max={90}
          onCommit={num((v) => set({ dcAmbientC: v }))}
        />
        <NumberField
          label={t('cabling.containmentAmbient')}
          unit="°C"
          decimals={0}
          value={c.containmentAmbientC}
          min={-30}
          max={90}
          onCommit={num((v) => set({ containmentAmbientC: v }))}
        />
      </div>
      <Select<Insulation>
        label={t('cabling.acInsulation')}
        value={c.acInsulation}
        options={(['hf90', 'hf70', 'xlpe', 'pvc', 'rubber70', 'rubber85'] as const).map((v) => ({
          value: v,
          label: t(`cabling.insulations.${v}`),
        }))}
        onChange={(v) => void set({ acInsulation: v })}
      />
      <p className="panel-hint">{t('cabling.acInstallHint')}</p>
    </Panel>
  );
}
