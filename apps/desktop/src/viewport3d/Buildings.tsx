import { Html } from '@react-three/drei';
import { useEffect, useMemo } from 'react';
import { useTranslation } from 'react-i18next';
import { DoubleSide, LineBasicMaterial, MeshStandardMaterial } from 'three';
import type { ProjectSummary } from '../bindings';
import {
  obstaclesGeometry,
  roofEdgeLabels,
  roofEdgesGeometry,
  roofsGeometry,
  wallsGeometry,
} from './buildingGeometry';

/** Lift of the face outlines drawn over a photographed model, m. */
const EDGE_LIFT_M = 0.05;

/**
 * Building walls (up to the roof, gables included), roof faces and roof obstacles: three
 * draw calls in total. Over a photographed model (`overlay`), the walls and obstacles give
 * way to the photographed ones, the faces are see-through, their outlines drawn and
 * their edges' lengths shown. A survey provider's model shows only the roof: its walls
 * stay (`keepWalls`).
 */
export function Buildings({
  summary,
  overlay = false,
  keepWalls = false,
}: {
  summary: ProjectSummary;
  overlay?: boolean;
  keepWalls?: boolean;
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
  const { i18n } = useTranslation();
  const labels = useMemo(
    () => (overlay ? roofEdgeLabels(summary, EDGE_LIFT_M * 3) : []),
    [summary, overlay],
  );
  const metres = useMemo(
    () =>
      new Intl.NumberFormat(i18n.language, { minimumFractionDigits: 2, maximumFractionDigits: 2 }),
    [i18n.language],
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
      {walls && (!overlay || keepWalls) && (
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
      {labels.map((l) => (
        <Html
          key={l.position.join(' ')}
          position={l.position}
          center
          className="edge-label"
          zIndexRange={[10, 0]}
        >
          {metres.format(l.lengthM)} m
        </Html>
      ))}
      {obstacles && !overlay && (
        <mesh geometry={obstacles} material={obstacleMaterial} castShadow receiveShadow />
      )}
    </group>
  );
}
