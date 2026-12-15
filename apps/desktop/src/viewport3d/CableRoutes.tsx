import { useEffect, useState } from 'react';
import { Line } from '@react-three/drei';
import type { CablingReport, ProjectSummary } from '../bindings';
import { api, unwrap } from '../ipc';
import { useCablingStore } from '../store/cabling';
import { useWorkflowStore } from '../store/workflow';

/** Colours of the routes (the AC line as on the plans; the DC route brighter than there, to
 * stand out over the modules). */
export const ROUTE_COLOURS = { dc: '#0891b2', ac: '#7c3aed', draft: '#f5a623' } as const;
/** Routes are drawn over everything (they run under the modules and inside walls). */
const ON_TOP = { depthTest: false, depthWrite: false, transparent: true, renderOrder: 10 } as const;
/** Lifted above the roof surface so the line is not hidden in it [m]. */
const LIFT_M = 0.05;
/** Main board box [m]: width, depth, height. */
const BOARD: [number, number, number] = [0.5, 0.2, 0.7];

type P3 = [number, number, number];
const lift = (p: readonly number[]): P3 => [p[0] ?? 0, p[1] ?? 0, (p[2] ?? 0) + LIFT_M];

/**
 * Step 4: the cable routes of the cabling (drawn by hand: solid; proposed: dashed), the
 * route being drawn, and the main board.
 */
export function CableRoutes({ summary }: { summary: ProjectSummary }) {
  const step = useWorkflowStore((s) => s.step);
  const draft = useCablingStore((s) => s.draft);
  const placingBoard = useCablingStore((s) => s.placingBoard);
  const [report, setReport] = useState<CablingReport | null>(null);
  const shown = step === 'connection' && summary.wiring.inverters.length > 0;
  useEffect(() => {
    if (!shown) return;
    let live = true;
    unwrap(api.cablingReport())
      .then((r) => {
        if (live) setReport(r);
      })
      .catch(() => {
        if (live) setReport(null);
      });
    return () => {
      live = false;
    };
  }, [summary, shown]);
  if (!shown) return null;
  // A report of the summary before: routes of inverters that no longer exist are not drawn.
  const ids = new Set(summary.wiring.inverters.map((i) => i.id));
  const board = summary.wiring.cabling?.boardPosition;
  return (
    <group name="cable-routes">
      {report?.routes
        .filter((r) => ids.has(r.inverter))
        .map((r) => (
          <Line
            key={`${r.inverter}-${r.kind}`}
            points={r.points.map(lift)}
            color={ROUTE_COLOURS[r.kind]}
            lineWidth={r.drawn ? 4 : 3}
            dashed={!r.drawn}
            dashSize={0.4}
            gapSize={0.25}
            {...ON_TOP}
          />
        ))}
      {draft && draft.points.length > 0 && (
        <>
          {draft.points.length > 1 && (
            <Line
              points={draft.points.map(lift)}
              color={ROUTE_COLOURS.draft}
              lineWidth={4}
              {...ON_TOP}
            />
          )}
          {draft.points.map((p, i) => (
            <mesh key={i} position={lift(p)} renderOrder={10}>
              <sphereGeometry args={[0.12, 12, 8]} />
              <meshBasicMaterial color={ROUTE_COLOURS.draft} depthTest={false} transparent />
            </mesh>
          ))}
        </>
      )}
      {board && (
        <mesh position={[board[0], board[1], board[2]]}>
          <boxGeometry args={BOARD} />
          <meshStandardMaterial color={placingBoard ? '#f5a623' : ROUTE_COLOURS.ac} />
        </mesh>
      )}
    </group>
  );
}
