import { useEffect, useState } from 'react';
import { Line } from '@react-three/drei';
import type { LifelineReport, ProjectSummary } from '../bindings';
import { api, unwrap } from '../ipc';

/** Bright magenta, as on the plans. */
export const LIFELINE_COLOUR = '#e6007e';
/** Height of a post above the roof [m]. */
const POST_M = 0.4;

/** The lifelines of the roof faces: the rope (over the modules) and its posts. */
export function Lifelines({ summary }: { summary: ProjectSummary }) {
  const [reports, setReports] = useState<LifelineReport[]>([]);
  const any = summary.roofFaces.some((f) => f.face.outline?.lifeline);
  useEffect(() => {
    if (!any) return;
    let live = true;
    unwrap(api.lifelines())
      .then((r) => {
        if (live) setReports(r);
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [summary, any]);
  if (!any) return null;
  return (
    <group name="lifelines">
      {reports.flatMap((r) =>
        r.lines.map((line, i) => (
          <Line
            key={`${r.face}-${String(i)}`}
            points={line.map((p) => [p[0], p[1], p[2] + POST_M] as [number, number, number])}
            color={LIFELINE_COLOUR}
            lineWidth={4}
            depthTest={false}
            depthWrite={false}
            transparent
            renderOrder={10}
          />
        )),
      )}
      {reports.flatMap((r) =>
        r.posts.map((p, i) => (
          <mesh
            key={`${r.face}-p${String(i)}`}
            position={[p[0], p[1], p[2] + POST_M / 2]}
            rotation={[Math.PI / 2, 0, 0]}
          >
            <cylinderGeometry args={[0.04, 0.04, POST_M, 8]} />
            <meshStandardMaterial color={LIFELINE_COLOUR} />
          </mesh>
        )),
      )}
    </group>
  );
}
