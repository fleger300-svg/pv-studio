import { useEffect } from 'react';
import { useThree } from '@react-three/fiber';
import { Matrix4, Raycaster, Vector2 } from 'three';
import {
  addRoutePoint,
  finishRoute,
  groundHeight,
  MOUNT_HEIGHT_M,
  placeBoard,
  placeInverter,
  saveRoute,
} from '../panels/wiringModel';
import { useCablingStore } from '../store/cabling';
import { useSelectionStore } from '../store/selection';
import { useToastStore } from '../store/toast';
import { toCommandError } from '../commands/runCommand';
import { useShadingStore } from '../store/shading';
import { finishPaint, useStringPaintStore } from '../store/stringPaint';
import { useViewStore } from '../store/view';
import type { Editor } from './editor';
import { hitRoofs, planeUV, type V3 } from './roofHit';

/** Pointer travel (px) below which a press/release is a click. */
const CLICK_TOLERANCE_PX = 4;

type Gesture =
  | { kind: 'click'; x: number; y: number }
  | { kind: 'box'; x: number; y: number; additive: boolean }
  | { kind: 'drag'; faceIndex: number }
  | { kind: 'paint' };

/**
 * Pointer handling on the canvas. Listens in the capture phase so it can claim a gesture
 * (box select, drag move) before OrbitControls sees it; other gestures orbit the camera.
 */
export function Interaction({ editor }: { editor: Editor }) {
  const gl = useThree((s) => s.gl);
  const getThree = useThree((s) => s.get);

  useEffect(() => {
    const el = gl.domElement;
    const raycaster = new Raycaster();
    const ndc = new Vector2();
    const overlay = document.createElement('div');
    overlay.className = 'box-select';
    overlay.hidden = true;
    el.parentElement?.appendChild(overlay);
    let gesture: Gesture | null = null;

    const toNdc = (e: PointerEvent) => {
      const r = el.getBoundingClientRect();
      return ndc.set(
        ((e.clientX - r.left) / r.width) * 2 - 1,
        -((e.clientY - r.top) / r.height) * 2 + 1,
      );
    };
    const ray = (e: PointerEvent): { origin: V3; dir: V3 } => {
      raycaster.setFromCamera(toNdc(e), getThree().camera);
      const { origin, direction } = raycaster.ray;
      return {
        origin: [origin.x, origin.y, origin.z],
        dir: [direction.x, direction.y, direction.z],
      };
    };
    const claim = (e: PointerEvent) => {
      e.stopImmediatePropagation(); // keep OrbitControls out of this gesture
      el.setPointerCapture(e.pointerId);
    };

    /** Module under the pointer, or `null`. */
    const moduleAt = (e: PointerEvent): number | null => {
      const { origin, dir } = ray(e);
      const hit = hitRoofs(editor.summary.roofFaces, origin, dir);
      return hit ? editor.pick(hit.faceIndex, hit.u, hit.v) : null;
    };

    const onDown = (e: PointerEvent) => {
      const tool = useViewStore.getState().tool;
      // A string being painted: a press on a module adds it, a drag adds every module
      // crossed; a press beside the modules orbits the camera as usual.
      if (useStringPaintStore.getState().paint && e.button === 0) {
        const id = moduleAt(e);
        if (id !== null) {
          useStringPaintStore.getState().add(id);
          gesture = { kind: 'paint' };
          claim(e);
          return;
        }
      }
      if ((e.button === 2 && e.shiftKey) || (tool === 'box' && e.button === 0)) {
        gesture = { kind: 'box', x: e.clientX, y: e.clientY, additive: e.shiftKey };
        claim(e);
        return;
      }
      if (e.button !== 0) return;
      if (tool === 'move') {
        const { origin, dir } = ray(e);
        const hit = hitRoofs(editor.summary.roofFaces, origin, dir);
        const id = hit && editor.pick(hit.faceIndex, hit.u, hit.v);
        if (hit && id !== null && editor.selection.has(id) && editor.beginDrag(hit.u, hit.v)) {
          gesture = { kind: 'drag', faceIndex: hit.faceIndex };
          claim(e);
          return;
        }
      }
      gesture = { kind: 'click', x: e.clientX, y: e.clientY };
    };

    // Shading mode: the module and roof point under the pointer (once per frame).
    let hoverFrame = 0;
    const hover = (e: PointerEvent) => {
      if (hoverFrame) return;
      const { clientX, clientY } = e;
      hoverFrame = requestAnimationFrame(() => {
        hoverFrame = 0;
        const shading = useShadingStore.getState();
        if (useViewStore.getState().colorMode !== 'shading') {
          if (shading.hover) shading.setHover(null);
          return;
        }
        const r = el.getBoundingClientRect();
        raycaster.setFromCamera(
          ndc.set(((clientX - r.left) / r.width) * 2 - 1, -((clientY - r.top) / r.height) * 2 + 1),
          getThree().camera,
        );
        const { origin: o, direction: d } = raycaster.ray;
        const hit = hitRoofs(editor.summary.roofFaces, [o.x, o.y, o.z], [d.x, d.y, d.z]);
        const face = hit && editor.summary.roofFaces[hit.faceIndex]?.face;
        if (!hit || !face) {
          if (shading.hover) shading.setHover(null);
          return;
        }
        shading.setHover({
          id: editor.pick(hit.faceIndex, hit.u, hit.v),
          face: face.id,
          u: hit.u,
          v: hit.v,
          x: clientX - r.left,
          y: clientY - r.top,
        });
      });
    };
    const onLeave = () => {
      cancelAnimationFrame(hoverFrame);
      hoverFrame = 0;
      if (useShadingStore.getState().hover) useShadingStore.getState().setHover(null);
    };

    const onMove = (e: PointerEvent) => {
      if (!gesture) {
        hover(e);
        return;
      }
      if (gesture.kind === 'paint') {
        const id = moduleAt(e);
        if (id !== null) useStringPaintStore.getState().add(id);
      } else if (gesture.kind === 'box') {
        const r = el.getBoundingClientRect();
        overlay.hidden = false;
        overlay.style.left = `${Math.min(gesture.x, e.clientX) - r.left}px`;
        overlay.style.top = `${Math.min(gesture.y, e.clientY) - r.top}px`;
        overlay.style.width = `${Math.abs(e.clientX - gesture.x)}px`;
        overlay.style.height = `${Math.abs(e.clientY - gesture.y)}px`;
      } else if (gesture.kind === 'drag') {
        const face = editor.summary.roofFaces[gesture.faceIndex];
        const { origin, dir } = ray(e);
        const hit = face && planeUV(face, origin, dir);
        if (hit) editor.dragTo(hit.u, hit.v);
      }
    };

    const onUp = (e: PointerEvent) => {
      const g = gesture;
      gesture = null;
      if (!g || g.kind === 'paint') return;
      if (g.kind === 'drag') {
        void editor.endDrag();
        return;
      }
      if (g.kind === 'box') {
        overlay.hidden = true;
        const r = el.getBoundingClientRect();
        const nx = (x: number) => ((x - r.left) / r.width) * 2 - 1;
        const ny = (y: number) => -((y - r.top) / r.height) * 2 + 1;
        const { camera } = getThree();
        camera.updateMatrixWorld();
        const vp = new Matrix4().multiplyMatrices(
          camera.projectionMatrix,
          camera.matrixWorldInverse,
        );
        void editor.boxSelect(
          vp.elements,
          { x0: nx(g.x), y0: ny(g.y), x1: nx(e.clientX), y1: ny(e.clientY) },
          g.additive,
        );
        return;
      }
      if (Math.hypot(e.clientX - g.x, e.clientY - g.y) > CLICK_TOLERANCE_PX) return; // orbit
      const { origin, dir } = ray(e);
      const cablingState = useCablingStore.getState();
      // Step 4: a route being drawn takes the clicked roof point, else the ground point.
      if (cablingState.draft) {
        const z0 = groundHeight(editor.summary);
        const roof = hitRoofs(editor.summary.roofFaces, origin, dir);
        let at: [number, number, number] | null = null;
        if (roof) {
          at = [
            origin[0] + roof.t * dir[0],
            origin[1] + roof.t * dir[1],
            origin[2] + roof.t * dir[2],
          ];
        } else if (dir[2] < -1e-6) {
          const t = (z0 - origin[2]) / dir[2];
          at = [origin[0] + t * dir[0], origin[1] + t * dir[1], z0];
        }
        if (!at) return;
        const rounded = at.map((x) => Math.round(x * 100) / 100) as [number, number, number];
        cablingState.setDraftPoints(addRoutePoint(cablingState.draft.points, rounded, z0));
        return;
      }
      // Step 4: the click places the waiting inverter or board on the ground (wall mount
      // height).
      const placing = cablingState.placing;
      if (placing || cablingState.placingBoard) {
        const z0 = groundHeight(editor.summary);
        if (dir[2] >= -1e-6) return; // the ray never meets the ground: keep waiting
        const t = (z0 - origin[2]) / dir[2];
        const at: [number, number, number] = [
          Math.round((origin[0] + t * dir[0]) * 10) / 10,
          Math.round((origin[1] + t * dir[1]) * 10) / 10,
          z0 + MOUNT_HEIGHT_M,
        ];
        const done = placing
          ? placeInverter(editor.summary, placing, at)
          : placeBoard(editor.summary, at);
        if (placing) cablingState.setPlacing(null);
        else cablingState.setPlacingBoard(false);
        done.catch((err: unknown) => {
          useToastStore.getState().push(toCommandError(err));
        });
        return;
      }
      const hit = hitRoofs(editor.summary.roofFaces, origin, dir);
      // The clicked roof face (and its building) becomes the shared selection.
      const face = hit ? editor.summary.roofFaces[hit.faceIndex]?.face : undefined;
      if (face) useSelectionStore.getState().selectFace(face.id, face.buildingId);
      else if (!e.shiftKey) useSelectionStore.getState().clear();
      const id = hit ? editor.pick(hit.faceIndex, hit.u, hit.v) : null;
      if (id === null) {
        if (!e.shiftKey) editor.clearSelection();
      } else if (e.shiftKey) {
        editor.toggle(id);
      } else {
        editor.select([id]);
      }
    };

    const onCancel = () => {
      if (gesture?.kind === 'drag') editor.cancelDrag();
      overlay.hidden = true;
      gesture = null;
    };
    /** Stores the route being drawn (Enter, double click). */
    const finishDraft = () => {
      const { draft, cancelDraft } = useCablingStore.getState();
      if (!draft) return;
      const { wiring } = editor.summary;
      const inv = wiring.inverters.find((i) => i.id === draft.inverter)?.position ?? null;
      const board = wiring.cabling?.boardPosition ?? null;
      const points = finishRoute(draft.kind, draft.points, inv, board);
      cancelDraft();
      if (!points) return;
      saveRoute(editor.summary, draft.inverter, draft.kind, points).catch((err: unknown) => {
        useToastStore.getState().push(toCommandError(err));
      });
    };
    const onKey = (e: KeyboardEvent) => {
      const paint = useStringPaintStore.getState();
      if (paint.paint) {
        if (e.key === 'Escape') paint.cancel();
        else if (e.key === 'Enter') void finishPaint();
        else if (e.key === 'Backspace') paint.removeLast();
        else return;
        e.preventDefault();
        e.stopPropagation();
        return;
      }
      const c = useCablingStore.getState();
      if (c.draft) {
        if (e.key === 'Escape') c.cancelDraft();
        else if (e.key === 'Enter') finishDraft();
        else if (e.key === 'Backspace') c.setDraftPoints(c.draft.points.slice(0, -1));
        else return;
        e.preventDefault();
        e.stopPropagation();
        return;
      }
      if (e.key === 'Escape' && c.placing) c.setPlacing(null);
      if (e.key === 'Escape' && c.placingBoard) c.setPlacingBoard(false);
    };
    const onDoubleClick = () => {
      if (useStringPaintStore.getState().paint) void finishPaint();
      else if (useCablingStore.getState().draft) finishDraft();
    };
    const onContextMenu = (e: MouseEvent) => {
      e.preventDefault();
    };

    el.addEventListener('pointerdown', onDown, { capture: true });
    el.addEventListener('pointermove', onMove);
    el.addEventListener('pointerup', onUp);
    el.addEventListener('pointercancel', onCancel);
    el.addEventListener('contextmenu', onContextMenu);
    el.addEventListener('pointerleave', onLeave);
    el.addEventListener('dblclick', onDoubleClick);
    window.addEventListener('keydown', onKey, { capture: true });
    return () => {
      window.removeEventListener('keydown', onKey, { capture: true });
      el.removeEventListener('dblclick', onDoubleClick);
      el.removeEventListener('pointerleave', onLeave);
      onLeave();
      el.removeEventListener('pointerdown', onDown, { capture: true });
      el.removeEventListener('pointermove', onMove);
      el.removeEventListener('pointerup', onUp);
      el.removeEventListener('pointercancel', onCancel);
      el.removeEventListener('contextmenu', onContextMenu);
      overlay.remove();
    };
  }, [gl, getThree, editor]);

  return null;
}
