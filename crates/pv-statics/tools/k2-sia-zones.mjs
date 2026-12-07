// Builds crates/pv-statics/data/sia_zones_k2.json: the SIA 261 site values (reference gust
// pressure q_p0, snow altitude correction Δh) that K2 Base reports used, per commune. The
// SIA maps are not open data; these values are what the K2 reports we own chose, so they are
// offered as suggestions, never applied silently.
//
//   node crates/pv-statics/tools/k2-sia-zones.mjs "<...>/Documents/Clients" [<more project roots>...]
//
// Then `npx prettier --write` the JSON. Needs `pdftotext` (poppler) on PATH. Keeps only the
// postcode, the commune and the values (no street, no client); the commune is then placed with the geo.admin.ch search (only
// "postcode commune" is sent) and identified by its federal number.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import process from 'node:process';
import { fileURLToPath } from 'node:url';

const roots = process.argv.slice(2);
if (roots.length === 0) throw new Error('usage: k2-sia-zones.mjs <project directory>...');
const out = path.join(path.dirname(fileURLToPath(import.meta.url)), '../data/sia_zones_k2.json');

function* pdfs(dir) {
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, e.name);
    if (e.isDirectory()) yield* pdfs(p);
    else if (
      e.name.toLowerCase().endsWith('.pdf') &&
      (p.split(path.sep).includes('K2') || /k2/i.test(e.name))
    )
      yield p;
  }
}

const num = (s) => Number(s.replace(',', '.'));

/** The site block of a K2 Base report (French or German), or null. */
export function parseReport(text) {
  const pick = (re) => re.exec(text)?.[1]?.trim() ?? null;
  // The project block (the cover page also carries the K2 dealer's own address).
  const at = text.search(/Renseignements sur le projet|Projektinformation|Adresse du projet/);
  const address = at < 0 ? null : text.slice(at, at + 400);
  const qp0 = pick(/(?:pression de\s*\n?\s*rafale|Böengeschw\.druck)\s+([\d,]+)\s*kN/);
  const qp0b = pick(/pression de\s+([\d,]+)\s*kN/);
  const dh = pick(/(?:Correction de l'altitude|Höhenkorrektur)\s+([±+\-–]\s*\d+)\s*m/);
  const sk = pick(/(?:Charge au sol due à la neige|Bodenschneelast)\s+([\d,]+)\s*kN/);
  if (!address || !(qp0 ?? qp0b) || !dh) return null;
  const pc = /\b(\d{4}),?[ \t]+([^,\r\n]+?)[ \t]*(?:,|\r?\n)/.exec(address);
  if (!pc) return null;
  return {
    postcode: pc[1],
    place: pc[2].replace(/\s+(Suisse|Switzerland|Schweiz)$/i, '').trim(),
    qp0KnM2: num(qp0 ?? qp0b),
    snowAltitudeCorrectionM: Number(dh.replace(/[±\s]/g, '').replace('–', '-')) || 0,
    snowLoadKnM2: sk ? num(sk) : null,
  };
}

async function json(url) {
  const r = await fetch(url, { headers: { 'User-Agent': 'PV Studio' } });
  if (!r.ok) throw new Error(`HTTP ${r.status} ${url}`);
  return r.json();
}

const fold = (x) => x.normalize('NFD').replace(/[̀-ͯ]/g, '').toLowerCase();

/** Commune (federal number, name) and LV95 point of "postcode place". */
async function locate(postcode, place) {
  // Localities of the postcode; the one whose name starts like `place`, else the first.
  const s = await json(
    `https://api3.geo.admin.ch/rest/services/api/SearchServer?type=locations&origins=zipcode&sr=2056&limit=10&searchText=${postcode}`,
  );
  const hits = (s.results ?? []).map((r) => r.attrs).filter((a) => a.detail === postcode);
  const word = fold(place).split(/[\s(-]/)[0];
  const a = hits.find((h) => fold(h.label.replace(/<[^>]+>/g, '')).includes(word)) ?? hits[0];
  if (!a) return null;
  // SearchServer returns y = east, x = north in LV95.
  const [east, north] = [a.y, a.x];
  // A postcode point may fall in a lake: widen the search until a commune (not a lake
  // share) is hit.
  let g = null;
  for (const tolerance of [0, 20, 100, 400]) {
    const id = await json(
      `https://api3.geo.admin.ch/rest/services/api/MapServer/identify?geometryType=esriGeometryPoint&geometry=${east},${north}&sr=2056&layers=all:ch.swisstopo.swissboundaries3d-gemeinde-flaeche.fill&tolerance=${tolerance}&mapExtent=${east - 1000},${north - 1000},${east + 1000},${north + 1000}&imageDisplay=1000,1000,96&returnGeometry=false&timeInstant=2025`,
    );
    g = (id.results ?? []).map((r) => r.attributes).find((x) => x.gde_nr < 9000); // 9xxx: lake shares
    if (g) break;
  }
  if (!g) return null;
  return {
    communeId: g.gde_nr,
    commune: g.gemname,
    eastM: Math.round(east),
    northM: Math.round(north),
  };
}

const reports = [];
// The same report is often filed several times (old versions, installer's folder): once.
const seen = new Set();
for (const f of roots.flatMap((root) => [...pdfs(root)])) {
  let text;
  try {
    text = execFileSync('pdftotext', ['-enc', 'UTF-8', '-layout', '-l', '8', f, '-'], {
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'ignore'],
    });
  } catch {
    continue;
  }
  const r = parseReport(text);
  const hash = createHash('sha1').update(text).digest('hex');
  if (r && !seen.has(hash)) {
    seen.add(hash);
    reports.push(r);
  }
}

const byCommune = new Map();
const where = new Map();
for (const r of reports) {
  const k = `${r.postcode} ${r.place}`;
  if (!where.has(k)) where.set(k, await locate(r.postcode, r.place));
  const loc = where.get(k);
  if (!loc) {
    console.error(`not found: ${k}`);
    continue;
  }
  const c = byCommune.get(loc.communeId) ?? { ...loc, postcodes: new Set(), values: [] };
  c.postcodes.add(r.postcode);
  c.values.push(r);
  byCommune.set(loc.communeId, c);
}

/** Most frequent value (ties: the first seen). */
function mode(xs) {
  const n = new Map();
  for (const x of xs) n.set(x, (n.get(x) ?? 0) + 1);
  return [...n.entries()].sort((a, b) => b[1] - a[1])[0][0];
}

const communes = [...byCommune.values()]
  .map((c) => {
    const qs = c.values.map((v) => v.qp0KnM2);
    const ds = c.values.map((v) => v.snowAltitudeCorrectionM);
    return {
      communeId: c.communeId,
      commune: c.commune,
      postcodes: [...c.postcodes].sort(),
      eastM: c.eastM,
      northM: c.northM,
      qp0KnM2: mode(qs),
      snowAltitudeCorrectionM: mode(ds),
      reports: c.values.length,
      // Reports of the same commune that chose other values.
      disagreeing: c.values.filter(
        (v) => v.qp0KnM2 !== mode(qs) || v.snowAltitudeCorrectionM !== mode(ds),
      ).length,
    };
  })
  .sort((a, b) => a.communeId - b.communeId);

fs.mkdirSync(path.dirname(out), { recursive: true });
fs.writeFileSync(
  out,
  JSON.stringify(
    {
      source:
        'Valeurs SIA 261 retenues dans les rapports K2 Base de Younergy (suggestions, à vérifier)',
      communes,
    },
    null,
    1,
  ) + '\n',
);
console.log(`${reports.length} reports, ${communes.length} communes → ${out}`);
