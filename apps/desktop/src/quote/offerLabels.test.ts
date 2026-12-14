import fs from 'node:fs';
import path from 'node:path';
import { describe, expect, it } from 'vitest';
import { SUPPORTED_LANGUAGES } from '@pv/locales';
import { createI18n } from '../i18n/config';
import { offerItem, offerItemKey, offerUnit } from './offerLabels';

/** Every line id the engine writes, read from its source (a new line must get its wording). */
function engineIds(): string[] {
  const src = fs.readFileSync(
    path.resolve(__dirname, '../../../../crates/pv-quote/src/engine.rs'),
    'utf8',
  );
  const literal = [
    ...src.matchAll(
      /"((?:pv|structure|inv|opt|bess|dc|ac|earth|comm|acc|civil|safety|log|util|wf|perm|maint|rcp|cont)\.[a-z_]+)"/g,
    ),
  ].map((m) => m[1] ?? '');
  // Ids built with an index or a size (`format!("inv.{i}")`, `dc.cable.{mm2}`…).
  // `dc.{gender}` and `ac.cable.{cores}G{mm2}` are listed below in their real shape.
  const formatted = [...src.matchAll(/format!\("([a-z]+(?:\.[a-z]+)*)\.\{[a-z0-9_]+\}"/g)]
    .map((m) => `${m[1] ?? ''}.0`)
    .filter((id) => id !== 'ac.cable.0');
  return [
    ...new Set([...literal, ...formatted, 'dc.cable.6', 'ac.cable.5G6', 'dc.male', 'dc.female']),
  ];
}

describe('offer wording', () => {
  const ids = engineIds();

  it('finds the engine lines', () => {
    expect(ids).toContain('wf.dc');
    expect(ids).toContain('pv.module.0');
    expect(ids.length).toBeGreaterThan(50);
  });

  it.each(SUPPORTED_LANGUAGES)('has a wording for every engine line in %s', (lang) => {
    const i18n = createI18n(lang);
    const missing = ids.filter((id) => {
      const k = offerItemKey(id, '');
      return (
        k !== null && !i18n.exists(`quote.offer.items.${k.key}`, { lng: lang, fallbackLng: [] })
      );
    });
    expect(missing).toEqual([]);
  });

  it('speaks the client language, keeps lines typed by hand', () => {
    const de = createI18n('de');
    const t = (k: string, p?: Record<string, unknown>) => de.t(k, p);
    const line = (id: string, item: string) => ({ id, item }) as Parameters<typeof offerItem>[0];
    expect(offerItem(line('wf.dc', 'Workforce DC'), t)).toBe(
      'Montage DC (inkl. Reise und Unterkunft)',
    );
    expect(offerItem(line('dc.cable.6', 'DC power conductors 6 mm²'), t)).toBe('DC-Kabel 6 mm²');
    expect(offerItem(line('ac.cable.5G16', 'AC'), t)).toBe('AC-Kabel 5×16 mm²');
    expect(offerItem(line('extra.0', 'Mon poste'), t)).toBe('Mon poste');
    expect(offerItem(line('new.thing', 'Something new'), t)).toBe('Something new');
    expect(offerUnit('#', t)).toBe('Stk.');
    expect(offerUnit('', t)).toBeNull();
  });
});
