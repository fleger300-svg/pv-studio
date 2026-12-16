import type {
  CableRoute,
  CablingSettings_Serialize,
  RouteKind,
  ProjectSummary,
  Wiring_Serialize,
  WiringSettings,
} from '../bindings';
import { normalizeNibt } from '../nibt/model';
import { runCommand } from '../commands/runCommand';

/** As `pv_model::WiringSettings::default()`. */
export const DEFAULT_SETTINGS: WiringSettings = {
  minCellTempC: -10,
  maxCellTempC: 70,
  dcAcMin: 0.9,
  dcAcMax: 1.3,
  vocFactor: 1.15,
};

/** As `pv_model::CablingSettings::default()` (Younergy: at most 3 % in the cables). */
export const DEFAULT_CABLING: CablingSettings_Serialize = {
  dcSectionsMm2: [4, 6, 10, 16],
  maxDcDropPct: 3,
  maxAcDropPct: 4,
  maxTotalDropPct: 7,
  lossBasis: 'stc',
  annualLossFactor: 0.5,
  routingReservePct: 15,
  defaultDcRunM: 15,
  defaultAcLengthM: 10,
  moduleMaxFuseA: 20,
  lightningProtection: false,
  dcInstall: 'touching',
  dcAmbientC: 55,
  containment: 'tube',
  containmentAmbientC: 30,
  acInsulation: 'hf90',
};

/** Label key of a line of the cable to order, per kind. */
export const CABLE_TOTAL_KEYS: Record<string, string> = {
  dc: 'cabling.totalDc',
  ac: 'cabling.totalAc',
  earth: 'cabling.totalEarth',
  tube: 'cabling.totalTube',
  meshTray: 'cabling.totalTray',
  duct: 'cabling.totalDuct',
};

/** Height of a wall-mounted inverter above the ground [m]. */
export const MOUNT_HEIGHT_M = 1.5;

/**
 * The summary's wiring as a `SetWiring` payload: the summary type also covers its
 * deserialised form (optional defaults), so every default is filled in.
 */
export function normalizeWiring(raw: ProjectSummary['wiring']): Wiring_Serialize {
  const c = raw.cabling;
  return {
    inverters: raw.inverters.map(({ position, acLengthM, ...i }) => ({
      ...i,
      ...(position ? { position } : {}),
      ...(acLengthM != null ? { acLengthM } : {}),
    })),
    strings: raw.strings.map(({ optimizerParallel, ...x }) => ({
      ...x,
      locked: x.locked ?? false,
      ...(optimizerParallel != null ? { optimizerParallel } : {}),
    })),
    settings: raw.settings ?? DEFAULT_SETTINGS,
    cabling: {
      dcSectionsMm2: c?.dcSectionsMm2 ?? DEFAULT_CABLING.dcSectionsMm2,
      maxDcDropPct: c?.maxDcDropPct ?? DEFAULT_CABLING.maxDcDropPct,
      maxAcDropPct: c?.maxAcDropPct ?? DEFAULT_CABLING.maxAcDropPct,
      maxTotalDropPct: c?.maxTotalDropPct ?? DEFAULT_CABLING.maxTotalDropPct,
      lossBasis: c?.lossBasis ?? DEFAULT_CABLING.lossBasis,
      annualLossFactor: c?.annualLossFactor ?? DEFAULT_CABLING.annualLossFactor,
      routingReservePct: c?.routingReservePct ?? DEFAULT_CABLING.routingReservePct,
      defaultDcRunM: c?.defaultDcRunM ?? DEFAULT_CABLING.defaultDcRunM,
      defaultAcLengthM: c?.defaultAcLengthM ?? DEFAULT_CABLING.defaultAcLengthM,
      moduleMaxFuseA: c?.moduleMaxFuseA ?? DEFAULT_CABLING.moduleMaxFuseA,
      lightningProtection: c?.lightningProtection ?? DEFAULT_CABLING.lightningProtection,
      dcInstall: c?.dcInstall ?? DEFAULT_CABLING.dcInstall,
      dcAmbientC: c?.dcAmbientC ?? DEFAULT_CABLING.dcAmbientC,
      containment: c?.containment ?? DEFAULT_CABLING.containment,
      containmentAmbientC: c?.containmentAmbientC ?? DEFAULT_CABLING.containmentAmbientC,
      acInsulation: c?.acInsulation ?? DEFAULT_CABLING.acInsulation,
      ...(c?.boardPosition ? { boardPosition: c.boardPosition } : {}),
    },
    nibt: normalizeNibt(raw.nibt),
    ...(raw.routes && raw.routes.length > 0 ? { routes: raw.routes } : {}),
  };
}

type P3 = [number, number, number];

/** Points closer than this are one point when a route is drawn [m]. */
const SAME_POINT_M = 0.3;

const close = (a: P3, b: P3) => Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]) < SAME_POINT_M;

/**
 * Adds a clicked point to a route being drawn. Going from the roof down to the ground (or
 * back up), the cable runs down the wall: a corner straight above (below) the new point.
 */
export function addRoutePoint(points: readonly P3[], p: P3, ground: number): P3[] {
  const last = points.at(-1);
  if (last && close(last, p)) return [...points];
  if (!last) return [p];
  const onGround = (q: P3) => q[2] <= ground + 2.0;
  if (onGround(p) !== onGround(last) && Math.abs(p[2] - last[2]) > 0.5) {
    const corner: P3 = onGround(p) ? [p[0], p[1], last[2]] : [last[0], last[1], p[2]];
    return close(corner, last) || close(corner, p) ? [...points, p] : [...points, corner, p];
  }
  return [...points, p];
}

/**
 * The route as stored: DC ends at its inverter, AC starts at its inverter and ends at the
 * board (when they are placed); `null` when fewer than two points remain.
 */
export function finishRoute(
  kind: RouteKind,
  points: readonly P3[],
  inverter: P3 | null,
  board: P3 | null,
): P3[] | null {
  let out = [...points];
  if (kind === 'dc' && inverter && !(out.length > 0 && close(out.at(-1) as P3, inverter))) {
    out.push(inverter);
  }
  if (kind === 'ac') {
    if (inverter && !(out.length > 0 && close(out[0] as P3, inverter))) out = [inverter, ...out];
    if (board && !close(out.at(-1) as P3, board)) out.push(board);
  }
  return out.length >= 2 ? out : null;
}

/** Sets (`points`) or removes (`null`) the drawn route of one inverter: one `SetWiring`. */
export async function saveRoute(
  summary: ProjectSummary,
  inverter: string,
  kind: RouteKind,
  points: P3[] | null,
): Promise<boolean> {
  const wiring = normalizeWiring(summary.wiring);
  const others: CableRoute[] = (wiring.routes ?? []).filter(
    (r) => !(r.inverter === inverter && r.kind === kind),
  );
  const routes = points ? [...others, { inverter, kind, points }] : others;
  const next: Wiring_Serialize = { ...wiring, routes };
  return (await runCommand('apply', { type: 'SetWiring', wiring: next })) !== null;
}

/** Places (or, with `null`, removes) the main board: one `SetWiring`. */
export async function placeBoard(summary: ProjectSummary, position: P3 | null): Promise<boolean> {
  const wiring = normalizeWiring(summary.wiring);
  const cabling = { ...wiring.cabling };
  if (position) cabling.boardPosition = position;
  else delete cabling.boardPosition;
  const next: Wiring_Serialize = { ...wiring, cabling };
  return (await runCommand('apply', { type: 'SetWiring', wiring: next })) !== null;
}

/** Moves one inverter to `position` (site ENU, m): one `SetWiring`, one undo step. */
export async function placeInverter(
  summary: ProjectSummary,
  id: string,
  position: [number, number, number],
): Promise<boolean> {
  const wiring = normalizeWiring(summary.wiring);
  const next: Wiring_Serialize = {
    ...wiring,
    inverters: wiring.inverters.map((i) => (i.id === id ? { ...i, position } : i)),
  };
  return (await runCommand('apply', { type: 'SetWiring', wiring: next })) !== null;
}

/** Height of the ground the inverters stand on: the first building's base (else 0). */
export function groundHeight(summary: ProjectSummary): number {
  return summary.buildings.at(0)?.origin[2] ?? 0;
}
