// Younergy charter for printed documents (skill « younergy-documents »): the official logo at
// the top left of every page, the category and short title at the top right, « Beyond
// solar » in ochre, « Younergy | document » and the page numbers at the bottom. Drawn by the
// `@page` margin boxes, so they repeat on every page of the PDF (`save_pdf` with
// `branded`, which leaves the margins for them).
import logoSvg from './brand/logo-younergy-ocre.svg?raw';
import bannerUrl from './brand/bandeau.svg?url';

export const BRAND = {
  ochre: '#FF6727',
  night: '#14222D',
  grey: '#4A5660',
  titanium: '#E1E1E1',
} as const;

export { bannerUrl };

/** Official phone and web site (charter « Coordonnées officielles »). */
export const COMPANY_CONTACT = '021 515 61 43 · younergy.ch';

/** The official logo at a given width (mm), as a data URI. */
export function logoDataUri(widthMm: number): string {
  // viewBox 320 × 82.
  const heightMm = (widthMm * 82) / 320;
  const svg = logoSvg.replace(
    '<svg ',
    `<svg width="${widthMm.toFixed(2)}mm" height="${heightMm.toFixed(2)}mm" `,
  );
  return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
}

/** A CSS string literal. */
export function cssString(s: string): string {
  return `"${s.replace(/\\/g, '\\\\').replace(/"/g, '\\"').replace(/\n/g, '\\A ')}"`;
}

/**
 * `@page` rules of a branded document: header (logo, category in small capitals, short
 * title) and footer (« Beyond solar », « Younergy | name », page n / N).
 */
export function pageRules(o: { category: string; title: string; footer: string }): string {
  const small = `font-family: Inter, sans-serif; font-size: 7pt; color: ${BRAND.grey};`;
  const rule = `border-top: 0.5pt solid ${BRAND.titanium}; padding-top: 2.5mm; vertical-align: top;`;
  return `@media print {
  @page {
    size: A4;
    margin: 28mm 16mm 20mm;
    @top-left {
      content: url("${logoDataUri(38)}");
      vertical-align: bottom;
      padding-bottom: 5mm;
    }
    @top-right {
      content: ${cssString(`${o.category.toLocaleUpperCase()}\n${o.title}`)};
      white-space: pre;
      text-align: right;
      vertical-align: bottom;
      padding-bottom: 6mm;
      font-family: Inter, sans-serif;
      font-size: 7pt;
      font-weight: 600;
      letter-spacing: 0.08em;
      color: ${BRAND.night};
    }
    @bottom-left {
      content: "Beyond solar";
      ${rule}
      font-family: Inter, sans-serif;
      font-size: 7pt;
      font-weight: 700;
      color: ${BRAND.ochre};
    }
    @bottom-center {
      content: ${cssString(`Younergy  |  ${o.footer}`)};
      ${rule}
      text-align: left;
      ${small}
    }
    @bottom-right {
      content: counter(page) " / " counter(pages);
      ${rule}
      text-align: right;
      font-family: Inter, sans-serif;
      font-size: 7.5pt;
      font-weight: 700;
      color: ${BRAND.night};
    }
  }
}`;
}
