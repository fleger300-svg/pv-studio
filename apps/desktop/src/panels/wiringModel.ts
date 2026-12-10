import type {
  CablingSettings_Serialize,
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
    strings: raw.strings.map((x) => ({ ...x, locked: x.locked ?? false })),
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
    },
    nibt: normalizeNibt(raw.nibt),
  };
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
