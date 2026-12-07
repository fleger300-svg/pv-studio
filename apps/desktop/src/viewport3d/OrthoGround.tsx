import { useEffect, useMemo } from 'react';
import { SRGBColorSpace, Texture } from 'three';
import type { LoadedOrtho } from '../editor2d/useOrtho';

/**
 * The aerial photo laid on the ground plane (z = `z`), north up: the plane lies in (x, y) =
 * (east, north) and the texture's top row (north) maps to +y.
 */
export function OrthoGround({ photo, z }: { photo: LoadedOrtho; z: number }) {
  const texture = useMemo(() => {
    const t = new Texture(photo.image);
    t.colorSpace = SRGBColorSpace;
    t.anisotropy = 8;
    t.needsUpdate = true;
    return t;
  }, [photo]);
  useEffect(
    () => () => {
      texture.dispose();
    },
    [texture],
  );
  const { minEastM, minNorthM, sideM } = photo.ortho;
  return (
    <mesh position={[minEastM + sideM / 2, minNorthM + sideM / 2, z]} receiveShadow>
      <planeGeometry args={[sideM, sideM]} />
      <meshStandardMaterial map={texture} roughness={1} />
    </mesh>
  );
}
