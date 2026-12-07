import type { ProjectSummary } from '../bindings';
import { useCablingStore } from '../store/cabling';

/** Wall-mounted inverter box [m]: width, depth, height. */
const BOX: [number, number, number] = [0.6, 0.25, 0.8];

/** Every placed inverter as a small box at its position (world ENU, z up). */
export function InverterMarkers({ summary }: { summary: ProjectSummary }) {
  const placing = useCablingStore((s) => s.placing);
  return (
    <>
      {summary.wiring.inverters.map((inv) =>
        inv.position ? (
          <mesh
            key={inv.id}
            position={[inv.position[0], inv.position[1], inv.position[2]]}
            castShadow
          >
            <boxGeometry args={BOX} />
            <meshStandardMaterial color={placing === inv.id ? '#f5a623' : '#e8541e'} />
          </mesh>
        ) : null,
      )}
    </>
  );
}
