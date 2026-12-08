import { useEffect, useMemo } from 'react';
import { DoubleSide, LineBasicMaterial, MeshStandardMaterial } from 'three';
import type { ProjectSummary } from '../bindings';
import {
  obstaclesGeometry,
  roofEdgesGeometry,
  roofsGeometry,
  wallsGeometry,
} from './buildingGeometry';

/** Lift of the face outlines drawn over a photographed model, m. */
const EDGE_LIFT_M = 0.05;

/**
 * Building walls (up to the roof, gables included), roof faces and roof obstacles: three
 * draw calls in total. Over a photographed model (`overlay`), the walls and obstacles give
 * way to the photographed ones, the faces are see-through and their outlines drawn.
 */
export function Buildings({
  summary,
  overlay = false,
}: {
  summary: ProjectSummary;
  overlay?: boolean;
}) {
  const walls = useMemo(() => wallsGeometry(summary), [summary]);
  const roofs = useMemo(() => roofsGeometry(summary), [summary]);
  const obstacles = useMemo(() => obstaclesGeometry(summary), [summary]);
  const edges = useMemo(
    () => (overlay ? roofEdgesGeometry(summary, EDGE_LIFT_M) : null),
    [summary, overlay],
  );
  const wallMaterial = useMemo(
    () => new MeshStandardMaterial({ color: '#e7e2d9', roughness: 0.9, side: DoubleSide }),
    [],
  );
  const roofMaterial = useMemo(
    () =>
      new MeshStandardMaterial({
        vertexColors: true,
        roughness: 0.8,
        side: DoubleSide,
        ...(overlay
          ? {
              transparent: true,
              opacity: 0.35,
              depthWrite: false,
              polygonOffset: true,
              polygonOffsetFactor: -4,
              polygonOffsetUnits: -4,
            }
          : {}),
      }),
    [overlay],
  );
  const edgeMaterial = useMemo(() => new LineBasicMaterial({ color: '#ff7a1a' }), []);
  const obstacleMaterial = useMemo(
    () => new MeshStandardMaterial({ color: '#5b5f66', roughness: 0.7 }),
    [],
  );
  useEffect(
    () => () => {
      walls?.dispose();
      roofs?.dispose();
      obstacles?.dispose();
      edges?.dispose();
      wallMaterial.dispose();
      roofMaterial.dispose();
      edgeMaterial.dispose();
      obstacleMaterial.dispose();
    },
    [walls, roofs, obstacles, edges, wallMaterial, roofMaterial, edgeMaterial, obstacleMaterial],
  );
  return (
    <group name="buildings">
      {walls && !overlay && (
        <mesh geometry={walls} material={wallMaterial} castShadow receiveShadow />
      )}
      {roofs && (
        <mesh
          geometry={roofs}
          material={roofMaterial}
          castShadow={!overlay}
          receiveShadow={!overlay}
        />
      )}
      {edges && <lineSegments geometry={edges} material={edgeMaterial} />}
      {obstacles && !overlay && (
        <mesh geometry={obstacles} material={obstacleMaterial} castShadow receiveShadow />
      )}
    </group>
  );
}
