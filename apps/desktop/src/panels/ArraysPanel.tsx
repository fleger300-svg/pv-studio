import { useEffect, useState } from 'react';
import { ArrayComponents } from '../library/ArrayComponents';
import { useTranslation } from 'react-i18next';
import { Button, Panel, Select, Stat } from '@pv/ui';
import type { BlockParams, EastWestSystem, Orientation, PanelArray, RoofFaceId } from '../bindings';
import { runApplied, runCommand, toCommandError } from '../commands/runCommand';
import { NumberField } from '../forms/fields';
import { api, unwrap } from '../ipc';
import { useProjectStore } from '../store/project';
import { useSelectionStore } from '../store/selection';
import { useToastStore } from '../store/toast';

/** Lays out the array's face again with the array as given: one command (one undo). */
async function layOut(array: PanelArray): Promise<boolean> {
  // Planned and applied in Rust (the batch is journalled there): one call, one undo.
  return (await runApplied('apply', () => unwrap(api.applyLayout(array)))) !== null;
}

async function addArray(faceId: RoofFaceId): Promise<boolean> {
  try {
    return await layOut(await unwrap(api.defaultArray(faceId)));
  } catch (e) {
    useToastStore.getState().push(toCommandError(e));
    return false;
  }
}

/**
 * Arrays of the selected roof face (click a roof in the 3D view). Changing a setting lays
 * the face out again (every array of the face, as one undoable batch).
 */
export function ArraysPanel() {
  const { t } = useTranslation();
  const summary = useProjectStore((s) => s.summary);
  const faceId = useSelectionStore((s) => s.faceId);
  const face = summary?.roofFaces.find((f) => f.face.id === faceId)?.face ?? null;
  if (!summary || !face) {
    return (
      <Panel title={t('arrays.title')}>
        <p className="panel-hint">{t('arrays.noFace')}</p>
      </Panel>
    );
  }
  const arrays = summary.arrays.filter((a) => a.array.roofFaceId === face.id);
  return (
    <Panel title={t('arrays.titleOn', { face: face.name })}>
      {arrays.length === 0 && <p className="panel-hint">{t('arrays.none')}</p>}
      <ol className="obstacle-list">
        {arrays.map((a, i) => (
          <ArrayForm
            key={a.array.id}
            index={i + 1}
            array={a.array}
            modules={a.moduleCount}
            peakWp={summary.modulePeakPowerWp}
            mountingLabel={a.mountingLabel ?? null}
            railLengths={a.railLengthsM}
            onPurlins={face.supportGrid?.direction === 'horizontal'}
          />
        ))}
      </ol>
      <Button variant="secondary" onClick={() => void addArray(face.id)}>
        {t('arrays.add')}
      </Button>
      {face.tiltDeg <= FLAT_ROOF_MAX_TILT_DEG && <EastWest faceId={face.id} />}
    </Panel>
  );
}

/** Width offered for a new maintenance aisle (editable; not a rule). */
const DEFAULT_AISLE_M = 1;

/** Faces up to this tilt are offered the east-west ballasted field. */
const FLAT_ROOF_MAX_TILT_DEG = 5;

/**
 * East-west ballasted field on a flat face: the library's ballasted systems, and a button
 * that replaces the face's fields by one east-west field (one undo).
 */
function EastWest({ faceId }: { faceId: RoofFaceId }) {
  const { t, i18n } = useTranslation();
  const [systems, setSystems] = useState<EastWestSystem[] | null>(null);
  const [picked, setPicked] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    unwrap(api.eastWestSystems())
      .then((s) => {
        if (live) setSystems(s);
      })
      .catch(() => {
        if (live) setSystems([]);
      });
    return () => {
      live = false;
    };
  }, []);
  const chosen = systems?.find((s) => s.id === picked) ?? systems?.[0];
  if (!systems || !chosen) return null;
  const fmt = (v: number) =>
    new Intl.NumberFormat(i18n.language, { maximumFractionDigits: 1 }).format(v);
  return (
    <>
      <h3 className="panel-subtitle">{t('arrays.eastWest.title')}</h3>
      <Select<string>
        label={t('arrays.eastWest.system')}
        value={chosen.id}
        options={systems.map((s) => ({
          value: s.id,
          label: `${s.label} (${fmt(s.tiltDeg)}°)`,
        }))}
        onChange={setPicked}
      />
      <p className="panel-hint">{t('arrays.eastWest.hint')}</p>
      <Button
        variant="secondary"
        onClick={() => void runApplied('apply', () => unwrap(api.applyEastWest(faceId, chosen.id)))}
      >
        {t('arrays.eastWest.create')}
      </Button>
    </>
  );
}

function ArrayForm({
  index,
  array: a,
  modules,
  peakWp,
  mountingLabel,
  railLengths,
  onPurlins,
}: {
  index: number;
  array: PanelArray;
  modules: number;
  peakWp: number;
  mountingLabel: string | null;
  /** Bar lengths offered by the mounting system, its own first. */
  railLengths: number[];
  /** The face's supports are purlins: the statics choose the bottom-rail spacing. */
  onPurlins: boolean;
}) {
  const { t, i18n } = useTranslation();
  const fmt = new Intl.NumberFormat(i18n.language, { maximumFractionDigits: 2 });
  const set = (patch: Partial<PanelArray>) => layOut({ ...a, ...patch });
  const setLayout = (patch: Partial<PanelArray['layout']>) =>
    layOut({ ...a, layout: { ...a.layout, ...patch } });
  // Maintenance aisles are the layout's blocks: every N modules (pairs in east-west) a wider
  // gap. 0 = none in that direction; none in both = no blocks.
  const block = a.layout.block ?? null;
  const setBlock = (patch: Partial<BlockParams>) => {
    const next: BlockParams = {
      maxCols: block?.maxCols ?? 0,
      maxRows: block?.maxRows ?? 0,
      gapUM: block?.gapUM ?? DEFAULT_AISLE_M,
      gapVM: block?.gapVM ?? DEFAULT_AISLE_M,
      ...patch,
    };
    return setLayout({ block: next.maxCols === 0 && next.maxRows === 0 ? null : next });
  };
  const num =
    (apply: (v: number) => Promise<boolean>) =>
    (v: number | null): Promise<boolean> =>
      v === null ? Promise.resolve(false) : apply(v);
  return (
    <li className="obstacle-list__item">
      <span className="edge-table__title">{t('arrays.item', { n: index })}</span>
      <Stat label={t('arrays.modules')} value={String(modules)} />
      <Stat label={t('arrays.power')} value={`${fmt.format((modules * peakWp) / 1000)} kWc`} />
      <Select<Orientation>
        label={t('arrays.orientation')}
        value={a.orientation}
        options={(['portrait', 'landscape'] as const).map((o) => ({
          value: o,
          label: t(`arrays.orientations.${o}`),
        }))}
        onChange={(orientation) => {
          void set({ orientation });
        }}
      />
      <div className="form-grid">
        <NumberField
          label={t('arrays.moduleLength')}
          unit="m"
          decimals={3}
          value={a.moduleLengthM}
          disabled={!!a.module}
          min={0.5}
          max={3}
          onCommit={num((v) => set({ moduleLengthM: v }))}
        />
        <NumberField
          label={t('arrays.moduleWidth')}
          unit="m"
          decimals={3}
          value={a.moduleWidthM}
          disabled={!!a.module}
          min={0.3}
          max={2}
          onCommit={num((v) => set({ moduleWidthM: v }))}
        />
        <NumberField
          label={t('arrays.gapU')}
          unit="m"
          decimals={3}
          value={a.layout.moduleGapUM}
          min={0}
          max={1}
          onCommit={num((v) => setLayout({ moduleGapUM: v }))}
        />
        <NumberField
          label={t('arrays.gapV')}
          unit="m"
          decimals={3}
          value={a.layout.moduleGapVM}
          min={0}
          max={5}
          onCommit={num((v) => setLayout({ moduleGapVM: v }))}
        />
        <NumberField
          label={t('arrays.edgeSetback')}
          unit="m"
          value={a.layout.edgeSetbackM}
          min={0}
          max={5}
          onCommit={num((v) => setLayout({ edgeSetbackM: v }))}
        />
        <NumberField
          label={t('arrays.obstacleClearance')}
          unit="m"
          value={a.layout.obstacleClearanceM}
          min={0}
          max={5}
          onCommit={num((v) => setLayout({ obstacleClearanceM: v }))}
        />
        <NumberField
          label={t('arrays.otherArrays')}
          unit="m"
          value={a.layout.minDistanceToOtherArraysM}
          min={0}
          max={10}
          onCommit={num((v) => setLayout({ minDistanceToOtherArraysM: v }))}
        />
        <NumberField
          label={t('arrays.aisleEveryU')}
          decimals={0}
          value={block?.maxCols ?? 0}
          min={0}
          max={500}
          onCommit={num((v) => setBlock({ maxCols: Math.round(v) }))}
        />
        <NumberField
          label={t('arrays.aisleWidthU')}
          unit="m"
          decimals={2}
          value={block?.gapUM ?? DEFAULT_AISLE_M}
          min={0}
          max={10}
          onCommit={num((v) => setBlock({ gapUM: v }))}
        />
        <NumberField
          label={t('arrays.aisleEveryV')}
          decimals={0}
          value={block?.maxRows ?? 0}
          min={0}
          max={500}
          onCommit={num((v) => setBlock({ maxRows: Math.round(v) }))}
        />
        <NumberField
          label={t('arrays.aisleWidthV')}
          unit="m"
          decimals={2}
          value={block?.gapVM ?? DEFAULT_AISLE_M}
          min={0}
          max={10}
          onCommit={num((v) => setBlock({ gapVM: v }))}
        />
        {a.layout.rails?.layers === 'two' && onPurlins && (
          <Stat label={t('arrays.bottomSpacing')} value={t('arrays.bottomSpacingStatics')} />
        )}
        {a.layout.rails?.layers === 'two' && !onPurlins && (
          <NumberField
            label={t('arrays.bottomSpacing')}
            unit="m"
            decimals={3}
            value={a.layout.rails.bottomSpacingM}
            min={0.2}
            max={3}
            onCommit={num((v) =>
              a.layout.rails
                ? setLayout({ rails: { ...a.layout.rails, bottomSpacingM: v } })
                : Promise.resolve(false),
            )}
          />
        )}
      </div>
      <ArrayComponents array={a} />
      {railLengths.length > 1 && (
        <Select<string>
          label={t('arrays.railLength')}
          value={String(a.layout.railStockLengthM ?? railLengths[0])}
          options={railLengths.map((l) => ({
            value: String(l),
            label: `${fmt.format(l)} m`,
          }))}
          onChange={(v) => {
            const l = Number(v);
            // The system's own length is stored as "no choice".
            void setLayout({ railStockLengthM: l === railLengths[0] ? null : l });
          }}
        />
      )}
      {mountingLabel === null && <p className="panel-hint">{t('arrays.noMountingHint')}</p>}
      <Button variant="secondary" onClick={() => void layOut(a)}>
        {t('arrays.relayout')}
      </Button>
      <Button
        variant="secondary"
        disabled={modules === 0}
        onClick={() =>
          void runCommand('apply', { type: 'SetArrayModules', array_id: a.id, modules: [] })
        }
      >
        {t('arrays.clear')}
      </Button>
      <Button
        variant="secondary"
        onClick={() => void runCommand('apply', { type: 'RemoveArray', id: a.id })}
      >
        {t('arrays.delete')}
      </Button>
    </li>
  );
}
