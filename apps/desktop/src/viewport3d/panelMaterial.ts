import {
  BoxGeometry,
  BufferGeometry,
  Color,
  Float32BufferAttribute,
  MeshStandardMaterial,
  PlaneGeometry,
} from 'three';
import { mergeGeometries } from 'three/addons/utils/BufferGeometryUtils.js';
import type { ModuleLook } from '../bindings';

/** Width of the aluminium frame visible around the cell area (m). */
const FRAME_WIDTH_M = 0.035;
/** Frame colours (constant, not affected by selection or string mode). */
const FRAME_COLOR = new Color('#d5dae1');
const BLACK_FRAME_COLOR = new Color('#202328');
/** What shows between the cells. */
const BACKSHEET_COLOR = {
  white: new Color('#e4e8ee'),
  black: new Color('#101216'),
  glass: new Color('#a9b3bf'),
} as const;
/** Cell colours in the default view (the selection and string colours replace them). */
const TINT_COLOR = {
  plain: new Color('#1f3b73'),
  mono: new Color('#1a2438'),
  poly: new Color('#2b4f93'),
  thinFilm: new Color('#1b1e24'),
} as const;
/** Half the gap between two cells, as a share of a cell. */
const CELL_GAP = 0.025;

/** The plain look of a generic module (no cells drawn). */
export const PLAIN_LOOK: ModuleLook = {
  cellCols: 0,
  cellRows: 0,
  halfCut: false,
  blackFrame: false,
  backsheet: 'white',
  tint: 'plain',
};

/** Cell colour of `look` in the default view. */
export function cellColorOf(look: ModuleLook): Color {
  return TINT_COLOR[look.tint];
}

function withFrameMask(geometry: BufferGeometry, mask: number): BufferGeometry {
  const count = geometry.getAttribute('position').count;
  geometry.setAttribute(
    'frameMask',
    new Float32BufferAttribute(new Float32Array(count).fill(mask), 1),
  );
  return geometry;
}

/** A flat quad in the top plane, as non-indexed geometry. */
function topQuad(w: number, h: number, x: number, y: number, z: number, mask: number) {
  const quad = new PlaneGeometry(w, h).toNonIndexed();
  quad.translate(x, y, z);
  return withCellUv(withFrameMask(quad, mask));
}

/** The texture coordinates again as `cellUv` (0–1 over the cell area for its quad). */
function withCellUv(geometry: BufferGeometry): BufferGeometry {
  const uv = geometry.getAttribute('uv');
  geometry.setAttribute(
    'cellUv',
    new Float32BufferAttribute(Float32Array.from(uv.array as Float32Array), 2),
  );
  return geometry;
}

/**
 * Module geometry in its local frame (x across, y along slope, z normal): the frame box
 * without its top face, a frame ring on top (`frameMask = 1`) and the cell area inside it
 * (`frameMask = 0`). Ring and cells share one plane without overlapping, so there is no
 * z-fighting at any distance. 20 triangles per module.
 */
export function createModuleGeometry(sx: number, sy: number, sz: number): BufferGeometry {
  const box = new BoxGeometry(sx, sy, sz).toNonIndexed();
  // Drop the +z face (BoxGeometry face order: +x, −x, +y, −y, +z, −z; 6 vertices each).
  const keep = (attr: string) => {
    const a = box.getAttribute(attr);
    const out = new Float32Array((a.count - 6) * a.itemSize);
    out.set((a.array as Float32Array).subarray(0, 24 * a.itemSize));
    out.set((a.array as Float32Array).subarray(30 * a.itemSize), 24 * a.itemSize);
    return new Float32BufferAttribute(out, a.itemSize);
  };
  const sides = new BufferGeometry();
  for (const attr of ['position', 'normal', 'uv']) sides.setAttribute(attr, keep(attr));
  withCellUv(withFrameMask(sides, 1));
  box.dispose();

  const f = FRAME_WIDTH_M;
  const z = sz / 2;
  const innerW = sx - 2 * f;
  const innerH = sy - 2 * f;
  const parts = [
    sides,
    topQuad(sx, f, 0, sy / 2 - f / 2, z, 1),
    topQuad(sx, f, 0, -sy / 2 + f / 2, z, 1),
    topQuad(f, innerH, sx / 2 - f / 2, 0, z, 1),
    topQuad(f, innerH, -sx / 2 + f / 2, 0, z, 1),
    topQuad(innerW, innerH, 0, 0, z, 0),
  ];
  const merged = mergeGeometries(parts);
  for (const p of parts) p.dispose();
  return merged;
}

/**
 * The material of one array's panels. The per-instance colour (`instanceColor`) is used *as
 * is* for the cells — so a selected module is exactly `#FF6727` — while the frame keeps its
 * fixed colour. With a cell grid (`look`, from the datasheet), the backsheet shows between
 * the cells and across the middle of half-cut modules. Implemented by mixing after
 * three.js' `color_fragment` chunk. `landscape`: the module's length lies across x.
 */
export function createPanelMaterial(
  look: ModuleLook = PLAIN_LOOK,
  landscape = false,
): MeshStandardMaterial {
  const material = new MeshStandardMaterial({ color: 0xffffff, roughness: 0.35, metalness: 0.15 });
  const cols = look.cellCols;
  const rows = look.cellRows;
  // Cells along x and y of the module's local frame.
  const grid = landscape ? [rows, cols] : [cols, rows];
  material.onBeforeCompile = (shader) => {
    shader.uniforms.uFrameColor = { value: look.blackFrame ? BLACK_FRAME_COLOR : FRAME_COLOR };
    shader.uniforms.uBack = { value: BACKSHEET_COLOR[look.backsheet] };
    shader.uniforms.uCells = { value: grid };
    shader.uniforms.uHalf = { value: look.halfCut ? 1 : 0 };
    shader.uniforms.uLandscape = { value: landscape ? 1 : 0 };
    shader.uniforms.uGap = { value: CELL_GAP };
    shader.vertexShader = shader.vertexShader
      .replace(
        '#include <common>',
        '#include <common>\nattribute float frameMask;\nattribute vec2 cellUv;\nvarying float vFrame;\nvarying vec2 vCellUv;',
      )
      .replace(
        '#include <begin_vertex>',
        '#include <begin_vertex>\nvFrame = frameMask;\nvCellUv = cellUv;',
      );
    shader.fragmentShader = shader.fragmentShader
      .replace(
        '#include <common>',
        `#include <common>
uniform vec3 uFrameColor;
uniform vec3 uBack;
uniform vec2 uCells;
uniform float uHalf;
uniform float uLandscape;
uniform float uGap;
varying float vFrame;
varying vec2 vCellUv;
float pvGap(float t, float n, float hw) {
  float p = t * n;
  float d = min(fract(p), 1.0 - fract(p));
  float w = max(fwidth(p), 1e-4);
  return 1.0 - smoothstep(hw - w, hw + w, d);
}`,
      )
      .replace(
        '#include <color_fragment>',
        `#include <color_fragment>
if (uCells.x > 0.5 && vFrame < 0.5) {
  float g = max(pvGap(vCellUv.x, uCells.x, uGap), pvGap(vCellUv.y, uCells.y, uGap));
  if (uHalf > 0.5) {
    float t = uLandscape > 0.5 ? vCellUv.x : vCellUv.y;
    float d = abs(t - 0.5);
    float w = max(fwidth(t), 1e-4);
    float cell = 1.0 / (uLandscape > 0.5 ? uCells.x : uCells.y);
    g = max(g, 1.0 - smoothstep(cell * uGap * 3.0 - w, cell * uGap * 3.0 + w, d));
  }
  diffuseColor.rgb = mix(diffuseColor.rgb, uBack, 0.75 * g);
}
diffuseColor.rgb = mix(diffuseColor.rgb, uFrameColor, vFrame);`,
      );
  };
  // One program for every look: onBeforeCompile runs per material, so each keeps its uniforms.
  material.customProgramCacheKey = () => 'pv-panel-v2';
  return material;
}
