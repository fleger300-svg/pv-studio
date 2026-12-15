import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ComponentRef,
} from 'react';
import { Canvas, useThree } from '@react-three/fiber';
import { OrbitControls } from '@react-three/drei';
import { Object3D, Vector3, type DirectionalLight } from 'three';
import { tokens } from '@pv/ui';
import { events, type ProjectSummary, type SurroundingsView } from '../bindings';
import { api, unwrap } from '../ipc';
import { useShadingStore } from '../store/shading';
import type { ModuleData } from './moduleBuffer';
import { Buildings } from './Buildings';
import { sceneBounds, vec3 } from './frames';
import { PanelMeshes } from './PanelMeshes';
import { ShadingObjects } from './ShadingObjects';
import { DroneModel } from './DroneModel';
import { SurveyModels } from './SurveyModels';
import { type CropRect, cropRect } from './droneFrame';
import { Surroundings } from './Surroundings';
import { OrthoGround } from './OrthoGround';
import { useOrtho } from '../editor2d/useOrtho';
import { surroundingsFloor } from './surroundingsGeometry';
import { RoofShading } from './RoofShading';
import { GridIndex } from './gridIndex';
import { Editor } from './editor';
import { Interaction } from './Interaction';
import { InverterMarkers } from './InverterMarkers';
import { CableRoutes } from './CableRoutes';
import { Lifelines } from './Lifelines';
import { ipcCallCount } from '../ipc';
import { FrameProbe } from '../perf/FrameProbe';
import { usePerfStore } from '../perf/perfStore';
import { usePlanStore } from '../store/plan';
import { useProjectStore } from '../store/project';
import { useSelectionStore } from '../store/selection';
import { useViewStore } from '../store/view';
import { useAssistantStore } from '../assistant/AssistantPanel';
import { sunAtLocal, sunDirection } from './sun';
import { useWiringStore } from '../store/wiring';
import { useWorkflowStore } from '../store/workflow';
import { useCablingStore } from '../store/cabling';
import { useUiStore } from '../store/ui';

// World frame is ENU with z up.
Object3D.DEFAULT_UP.set(0, 0, 1);

/** Sun direction (towards the sun): azimuth 200° (SSW), elevation 40°. */
const SUN_DIR = (() => {
  const az = (200 * Math.PI) / 180;
  const el = (40 * Math.PI) / 180;
  return new Vector3(Math.sin(az) * Math.cos(el), Math.cos(az) * Math.cos(el), Math.sin(el));
})();

/** Delay after the last model change before the shading is computed again [ms]. */
const SHADING_REFRESH_MS = 400;

interface SceneProps {
  summary: ProjectSummary;
  modules: ModuleData;
}

function Scene({ summary, modules }: SceneProps) {
  const getThree = useThree((s) => s.get);
  const invalidate = useThree((s) => s.invalidate);
  const controls = useRef<ComponentRef<typeof OrbitControls>>(null);
  const sun = useRef<DirectionalLight>(null);
  const colorMode = useViewStore((s) => s.colorMode);
  const ground = tokens[useUiStore((s) => s.theme)].ground;
  const showSurroundings = useViewStore((s) => s.showSurroundings);
  const orthoOn = usePlanStore((s) => s.ortho);
  const ortho = useOrtho(summary.location ?? null, orthoOn);
  const photo = ortho.status === 'ready' ? ortho.value : null;

  // Terrain and neighbouring buildings (surface model), as the shading sees them; read
  // again with every new summary (the site may have changed).
  const [surroundings, setSurroundings] = useState<SurroundingsView | null>(null);
  useEffect(() => {
    let live = true;
    unwrap(api.surroundingsView())
      .then((v) => {
        if (live) setSurroundings(v);
      })
      .catch(() => {
        if (live) setSurroundings(null);
      });
    return () => {
      live = false;
    };
  }, [summary]);
  // The drone model, when shown, replaces the surface model's surroundings (it shows the
  // same buildings and trees, photographed); the shading keeps using the surface model.
  const showDrone = useViewStore((s) => s.showDrone);
  const drone = showDrone && summary.location ? (summary.drone ?? null) : null;
  const drawn = showSurroundings && !drone ? surroundings : null;
  // A survey provider's textured model stands over its building like the drone's.
  const surveyShown = useViewStore(
    (s) => s.showSurveyModels && summary.buildings.some((b) => s.surveyModels.includes(b.id)),
  );
  // The ground plane stays under the drawn terrain.
  // …and under the drone model (its terrain is real: it often dips below the location).
  const [droneFloor, setDroneFloor] = useState<number | null>(null);
  // Cut around the buildings; a new rectangle only when it really changes.
  const cropKey = cropRect(summary)
    .map((v) => v.toFixed(2))
    .join(' ');
  const droneCrop = useMemo(() => cropKey.split(' ').map(Number) as CropRect, [cropKey]);
  const floor = useMemo(() => {
    if (drone) return Math.min(0, (droneFloor ?? 0) - 0.3);
    return drawn ? Math.min(0, (surroundingsFloor(drawn) ?? 0) - 0.05) : 0;
  }, [drawn, drone, droneFloor]);

  const panels = useMemo(() => new PanelMeshes(summary, modules), [summary, modules]);
  // Static shadows: light and geometry do not move with the camera, so the shadow map is
  // rendered only when the model changes (load, after a command), not on every frame.
  const redraw = useCallback(
    (opts?: { shadows?: boolean }) => {
      if (opts?.shadows) getThree().gl.shadowMap.needsUpdate = true;
      invalidate();
    },
    [getThree, invalidate],
  );
  useLayoutEffect(() => {
    const { gl } = getThree();
    gl.shadowMap.autoUpdate = false;
    gl.shadowMap.needsUpdate = true;
  }, [getThree, panels]);
  const editor = useMemo(
    () =>
      new Editor(
        summary,
        panels,
        new GridIndex(summary, modules),
        redraw,
        usePerfStore.getState().recordCommand,
      ),
    [summary, modules, panels, redraw],
  );
  useEffect(() => {
    void editor.attach();
    useViewStore.setState({ editor, three: getThree, selectionCount: editor.selection.size });
    // Dev-only automation handle (stripped from production builds).
    if (import.meta.env.DEV) {
      window.__pv = {
        editor,
        three: getThree,
        ipcCallCount,
        project: useProjectStore,
        selection: useSelectionStore,
        workflow: useWorkflowStore,
        plan: usePlanStore,
        cabling: useCablingStore,
      };
    }
    return () => {
      useViewStore.setState({ editor: null, three: null, selectionCount: 0 });
      editor.detach();
    };
  }, [editor, getThree]);
  // GPU resources are freed when the project changes (three.js re-uploads on demand, so a
  // StrictMode remount is harmless).
  useEffect(
    () => () => {
      panels.dispose();
    },
    [panels],
  );

  const bounds = useMemo(() => sceneBounds(summary, modules), [summary, modules]);
  const center = useMemo(() => bounds.getCenter(new Vector3()), [bounds]);
  const radius = useMemo(() => bounds.getSize(new Vector3()).length() / 2, [bounds]);

  // Frame the project once per load, when the first building appears on an empty site,
  // and on request (toolbar): from the south-east, looking down ~35°. Edits keep the
  // user's camera.
  const frameRequest = useViewStore((s) => s.frameRequest);
  const framed = useRef<{ project: string; empty: boolean; request: number } | null>(null);
  const empty = summary.buildings.length === 0 && modules.count === 0;
  useLayoutEffect(() => {
    const f = framed.current;
    if (
      f &&
      f.project === summary.projectId &&
      f.request === frameRequest &&
      !(f.empty && !empty)
    ) {
      return;
    }
    framed.current = { project: summary.projectId, empty, request: frameRequest };
    // Three.js objects are mutable by design; read them from the store inside the effect.
    const { camera } = getThree();
    const dir = new Vector3(0.35, -0.8, 0.6).normalize();
    camera.position.copy(center).addScaledVector(dir, radius * 2.4);
    camera.near = Math.max(0.1, radius / 500);
    camera.far = radius * 20;
    camera.updateProjectionMatrix();
    controls.current?.target.copy(center);
    controls.current?.update();
    invalidate();
  }, [getThree, center, radius, invalidate, summary.projectId, empty, frameRequest]);

  // The real sun at the chosen date and time (toolbar), else a fixed afternoon light.
  const sunTime = useViewStore((s) => s.sun);
  const location = summary.location;
  const realSun = useMemo(
    () =>
      sunTime && location
        ? sunAtLocal(location.latDeg, location.lonDeg, sunTime.day, sunTime.minute)
        : null,
    [sunTime, location],
  );
  const night = realSun !== null && realSun.elevationDeg <= 0;

  // Sun with a shadow camera fitted tightly around the project (wider when the sun is low:
  // the shadows reach further).
  useLayoutEffect(() => {
    const light = sun.current;
    if (!light) return;
    const dir = realSun ? vec3(sunDirection(realSun)) : SUN_DIR;
    const low = realSun ? Math.max(realSun.elevationDeg, 3) : 40;
    const extent = radius * Math.min(3, 1 + 0.5 / Math.tan((low * Math.PI) / 180));
    light.position.copy(center).addScaledVector(dir, radius * 2);
    light.target.position.copy(center);
    light.target.updateMatrixWorld();
    const cam = light.shadow.camera;
    cam.left = -extent;
    cam.right = extent;
    cam.top = extent;
    cam.bottom = -extent;
    cam.near = radius * 0.5;
    cam.far = radius * 3.5;
    cam.updateProjectionMatrix();
    // Texel size grows with the project; scale the normal bias with it to avoid acne on
    // the panels while keeping contact shadows.
    const texel = (2 * extent) / light.shadow.mapSize.width;
    light.shadow.bias = -0.0005;
    light.shadow.normalBias = texel * 1.5;
    light.shadow.needsUpdate = true;
    redraw({ shadows: true });
  }, [center, radius, redraw, realSun]);

  useEffect(() => {
    editor.setColorMode(colorMode);
  }, [editor, colorMode]);

  const ghosts = useAssistantStore((s) => s.proposal?.newArrays);
  useEffect(() => {
    editor.setGhosts(ghosts ?? []);
  }, [editor, ghosts]);

  const strings = useWiringStore((s) => s.stringOf);
  useEffect(() => {
    editor.setStrings(strings);
  }, [editor, strings]);

  // Another project: the previous one's shading must not colour its modules.
  useEffect(
    () => () => {
      useShadingStore.getState().clear();
    },
    [summary.projectId],
  );
  // Shading mode: computed on entry and again after every model change (debounced).
  const shading = useShadingStore((s) => s.byModule);
  const roofMap = useShadingStore((s) => s.roof);
  const showRoof = useShadingStore((s) => s.showRoof);
  useEffect(() => {
    editor.setShading(shading);
  }, [editor, shading]);
  useEffect(() => {
    if (colorMode !== 'shading') return;
    const { refresh } = useShadingStore.getState();
    void refresh();
    let timer: ReturnType<typeof setTimeout> | undefined;
    let unlisten: (() => void) | undefined;
    let live = true;
    void events.modelChanged
      .listen(() => {
        clearTimeout(timer);
        timer = setTimeout(() => void refresh(), SHADING_REFRESH_MS);
      })
      .then((u) => {
        if (live) unlisten = u;
        else u();
      });
    return () => {
      live = false;
      clearTimeout(timer);
      unlisten?.();
    };
  }, [colorMode, summary]);

  return (
    <>
      {/* Less sky light with the real sun: its shadows stand out. */}
      <hemisphereLight
        args={['#dfe9f5', '#7a7466']}
        intensity={night ? 0.35 : realSun ? 0.5 : 0.9}
      />
      <directionalLight
        ref={sun}
        intensity={night ? 0 : 2.2}
        castShadow
        shadow-mapSize-width={2048}
        shadow-mapSize-height={2048}
      />
      <mesh position={[center.x, center.y, floor]} receiveShadow>
        <planeGeometry args={[radius * 8, radius * 8]} />
        <meshStandardMaterial color={ground} roughness={1} />
      </mesh>
      {/* Just above the plain ground; the drawn terrain, if any, covers it. */}
      {photo && <OrthoGround photo={photo} z={floor + 0.02} />}
      <Buildings
        summary={summary}
        overlay={drone != null || surveyShown}
        keepWalls={drone == null}
      />
      <InverterMarkers summary={summary} />
      <CableRoutes summary={summary} />
      <Lifelines summary={summary} />
      <ShadingObjects objects={summary.objects} />
      {drawn && <Surroundings view={drawn} color={ground} photo={photo} />}
      {drone && summary.location && (
        <DroneModel
          survey={drone}
          location={summary.location}
          crop={droneCrop}
          onFloor={setDroneFloor}
        />
      )}
      <SurveyModels summary={summary} />
      {colorMode === 'shading' && showRoof && roofMap && (
        <RoofShading summary={summary} map={roofMap} />
      )}
      <primitive object={panels.group} />
      <Interaction editor={editor} />
      <FrameProbe key={summary.projectId} />
      <OrbitControls
        ref={controls}
        makeDefault
        enableDamping
        dampingFactor={0.12}
        maxPolarAngle={Math.PI * 0.49}
      />
    </>
  );
}

export function Viewport({ summary, modules }: SceneProps) {
  const theme = useUiStore((s) => s.theme);
  const background = tokens[theme].viewportBg;
  return (
    <Canvas
      frameloop="demand"
      shadows="soft"
      dpr={[1, 2]}
      camera={{ fov: 45, position: [0, -50, 40] }}
      gl={{ antialias: true, powerPreference: 'high-performance' }}
    >
      <color attach="background" args={[background]} />
      <Scene summary={summary} modules={modules} />
    </Canvas>
  );
}
