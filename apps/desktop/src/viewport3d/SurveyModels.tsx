import { useEffect, useMemo, useState } from 'react';
import { type Group, Mesh, Object3D, Texture } from 'three';
import { GLTFLoader } from 'three/examples/jsm/loaders/GLTFLoader.js';
import { api, unwrap } from '../ipc';
import type { ProjectSummary } from '../bindings';
import { useViewStore } from '../store/view';
import { droneUrl } from './droneFrame';

/**
 * The survey providers' textured models (Airteam…), each over the building made from it:
 * photographed, unlit like the drone's model, relative to the building's origin so that
 * it follows the building. The list of buildings with a model is kept in the view store
 * (the display panel shows its toggle).
 */
export function SurveyModels({ summary }: { summary: ProjectSummary }) {
  const show = useViewStore((s) => s.showSurveyModels);
  const ids = useViewStore((s) => s.surveyModels);
  const setIds = useViewStore((s) => s.setSurveyModels);
  const key = summary.buildings.map((b) => b.id).join(' ');
  useEffect(() => {
    let live = true;
    unwrap(api.roofModels())
      .then((v) => {
        if (live) setIds(v);
      })
      .catch(() => {
        if (live) setIds([]);
      });
    return () => {
      live = false;
    };
  }, [key, setIds]);
  if (!show) return null;
  return (
    <>
      {summary.buildings
        .filter((b) => ids.includes(b.id))
        .map((b) => (
          <SurveyModel key={b.id} id={b.id} origin={b.origin} />
        ))}
    </>
  );
}

function SurveyModel({ id, origin }: { id: string; origin: [number, number, number] }) {
  const [scene, setScene] = useState<Group | null>(null);
  useEffect(() => {
    let live = true;
    let loaded: Group | null = null;
    new GLTFLoader()
      .loadAsync(droneUrl(`roof-${id}`, 'model.glb'))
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
  }, [id]);
  const [x, y, z] = origin;
  const holder = useMemo(() => {
    const o = new Object3D();
    o.name = 'survey-model';
    o.position.set(x, y, z);
    return o;
  }, [x, y, z]);
  useEffect(() => {
    if (!scene) return;
    holder.add(scene);
    return () => {
      holder.remove(scene);
    };
  }, [holder, scene]);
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
