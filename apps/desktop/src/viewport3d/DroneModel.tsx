import { useEffect, useMemo, useState } from 'react';
import { BufferAttribute, type Group, Mesh, Object3D, Texture, Vector3 } from 'three';
import { GLTFLoader } from 'three/examples/jsm/loaders/GLTFLoader.js';
import type { DroneSurvey, GeoLocation } from '../bindings';
import { type CropRect, cropIndex, droneMatrix, droneUrl } from './droneFrame';

/**
 * The textured 3-D model reconstructed from the drone photos, placed by its registration
 * on swisstopo. Shown as photographed (unlit), like the photos themselves; it neither
 * casts nor receives the sun's shadows (the shading uses the surface model). Cut to
 * `crop`, around the project's buildings, like a survey's deliverable.
 */
export function DroneModel({
  survey,
  location,
  crop,
  onFloor,
}: {
  survey: DroneSurvey;
  location: GeoLocation;
  crop: CropRect;
  /** Lowest point of the placed model (z), once loaded: the plain ground goes under it. */
  onFloor?: (z: number) => void;
}) {
  const [scene, setScene] = useState<Group | null>(null);
  useEffect(() => {
    let live = true;
    let loaded: Group | null = null;
    new GLTFLoader()
      .loadAsync(droneUrl(survey.id, 'model.glb'))
      .then((gltf) => {
        loaded = gltf.scene;
        if (live) setScene(gltf.scene);
        else dispose(gltf.scene);
      })
      .catch(() => {
        if (live) setScene(null);
      });
    return () => {
      live = false;
      if (loaded) dispose(loaded);
    };
  }, [survey.id]);
  // A fresh holder per placement: the model is moved into it.
  const holder = useMemo(() => {
    const o = new Object3D();
    o.matrixAutoUpdate = false;
    o.matrix.copy(droneMatrix(survey, location));
    return o;
  }, [survey, location]);
  useEffect(() => {
    if (!scene) return;
    holder.add(scene);
    holder.updateMatrixWorld(true);
    let floor = Infinity;
    const p = new Vector3();
    scene.traverse((o) => {
      if (!(o instanceof Mesh)) return;
      const geometry = (o as Mesh).geometry;
      const full = (geometry.userData.fullIndex ??=
        geometry.index?.array ?? null) as ArrayLike<number> | null;
      const pos = geometry.getAttribute('position');
      const kept = cropIndex(pos.array, full, o.matrixWorld, crop);
      geometry.setIndex(new BufferAttribute(kept, 1));
      for (let i = 0; i < kept.length; i++) {
        floor = Math.min(
          floor,
          p.fromBufferAttribute(pos, kept[i] ?? 0).applyMatrix4(o.matrixWorld).z,
        );
      }
    });
    if (Number.isFinite(floor)) onFloor?.(floor);
    return () => {
      holder.remove(scene);
    };
  }, [holder, scene, crop, onFloor]);
  return <primitive object={holder} />;
}

function dispose(root: Object3D) {
  root.traverse((o) => {
    if (!(o instanceof Mesh)) return;
    const mesh = o as Mesh;
    mesh.geometry.dispose();
    const materials = Array.isArray(mesh.material) ? mesh.material : [mesh.material];
    for (const m of materials) {
      for (const v of Object.values(m as unknown as Record<string, unknown>)) {
        if (v instanceof Texture) v.dispose();
      }
      m.dispose();
    }
  });
}
