import { useEffect, useMemo } from 'react';
import { DoubleSide, MeshStandardMaterial, SRGBColorSpace, Texture } from 'three';
import type { SurroundingsView } from '../bindings';
import type { LoadedOrtho } from '../editor2d/useOrtho';
import { surroundingsGeometry } from './surroundingsGeometry';

/**
 * Terrain and neighbouring buildings of the surface model, as the shading sees them: they
 * cast and receive the sun's shadows. With the aerial photo, it is draped over what is
 * seen from above (roofs, trees and streets in their colours); walls stay plain.
 */
export function Surroundings({
  view,
  color,
  photo,
}: {
  view: SurroundingsView;
  color: string;
  photo: LoadedOrtho | null;
}) {
  const square = photo?.ortho;
  const geometry = useMemo(() => surroundingsGeometry(view, square), [view, square]);
  const texture = useMemo(() => {
    if (!photo) return null;
    const t = new Texture(photo.image);
    t.colorSpace = SRGBColorSpace;
    t.anisotropy = 8;
    t.needsUpdate = true;
    return t;
  }, [photo]);
  // Tops in the photo's colours (or plain), walls plain: the photo, seen from above, would
  // only stretch the roofs' edges down them.
  const material = useMemo(() => {
    const plain = new MeshStandardMaterial({ color, roughness: 1, side: DoubleSide });
    const top = texture
      ? new MeshStandardMaterial({ map: texture, roughness: 1, side: DoubleSide })
      : plain;
    return [top, plain];
  }, [color, texture]);
  useEffect(
    () => () => {
      geometry?.dispose();
      for (const m of new Set(material)) m.dispose();
      texture?.dispose();
    },
    [geometry, material, texture],
  );
  if (!geometry) return null;
  return (
    <mesh name="surroundings" geometry={geometry} material={material} castShadow receiveShadow />
  );
}
