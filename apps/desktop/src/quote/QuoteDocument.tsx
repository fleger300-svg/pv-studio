import { useEffect, useMemo, useState } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from 'react-i18next';
import { Button, Select, Toggle } from '@pv/ui';
import { SUPPORTED_LANGUAGES, type Language } from '@pv/locales';
import type { Letterhead, Quote_Serialize } from '../bindings';
import { toCommandError } from '../commands/runCommand';
import { api, unwrap } from '../ipc';
import { useProjectStore } from '../store/project';
import { useToastStore } from '../store/toast';
import { isLanguage } from '../i18n/config';
import { offerItem, offerUnit } from './offerLabels';
import { countedLines } from './quoteXlsx';
import { QUOTE_SECTIONS } from './sections';
import { bannerUrl, COMPANY_CONTACT, logoDataUri, pageRules } from '../report/brand';

/** Each language in its own words (the selector serves the client's language). */
const LANGUAGE_NAMES: Record<Language, string> = { fr: 'Français', de: 'Deutsch', en: 'English' };

/**
 * The client offer, A4: letterhead, installation, the quote by section (client prices
 * excl. VAT, no cost or margin), totals with VAT. Saved as PDF by the webview's own printer
 * (`save_pdf`): the file is this page as printed.
 */
export function QuoteDocument({ quote, onClose }: { quote: Quote_Serialize; onClose: () => void }) {
  const { t, i18n } = useTranslation();
  const summary = useProjectStore((s) => s.summary);
  const [head, setHead] = useState<Letterhead | null>(null);
  const [detail, setDetail] = useState(true);
  const [busy, setBusy] = useState(false);
  // The client's language, not necessarily the user's (offers to German-speaking clients).
  const [lang, setLang] = useState<Language>(isLanguage(i18n.language) ? i18n.language : 'fr');
  const tt = useMemo(() => i18n.getFixedT(lang), [i18n, lang]);
  const locale = `${lang}-CH`;
  useEffect(() => {
    unwrap(api.companyLetterhead())
      .then(setHead)
      .catch(() => {
        setHead(null);
      });
  }, []);
  const fmt = useMemo(() => {
    const f0 = new Intl.NumberFormat(locale, { maximumFractionDigits: 0 });
    const f2 = new Intl.NumberFormat(locale, { maximumFractionDigits: 2 });
    return { chf: (v: number) => f0.format(v), qty: (v: number) => f2.format(v) };
  }, [locale]);

  const savePdf = async (path: string | null = null) => {
    if (!summary) return;
    setBusy(true);
    try {
      const name = `${summary.name} - ${tt('quote.doc.fileName')}.pdf`;
      const saved = await unwrap(api.savePdf(name, path, true));
      if (saved) useToastStore.getState().push({ key: 'quote.saved', params: { path: saved } });
    } catch (e) {
      useToastStore.getState().push(toCommandError(e));
    } finally {
      setBusy(false);
    }
  };

  // Development builds: automated checks save without the native dialog.
  useEffect(() => {
    if (!import.meta.env.DEV) return;
    const w = window as unknown as { __pvQuotePdf?: (p: string) => Promise<void> };
    w.__pvQuotePdf = (p: string) => savePdf(p);
    return () => {
      delete w.__pvQuotePdf;
    };
  });

  if (!summary) return null;
  const sections = QUOTE_SECTIONS.flatMap((key) => {
    const lines = countedLines(quote.lines, key);
    const total = quote.sections.find((s) => s.key === key);
    return lines.length > 0 && total ? [{ key, lines, price: total.price }] : [];
  });
  const date = new Date().toLocaleDateString(locale);

  // On the page itself, not in the quote view: the print style sheet lays it out alone.
  return createPortal(
    <div className="report-overlay">
      <div className="report-toolbar">
        <Button disabled={busy} onClick={() => void savePdf()}>
          {busy ? t('quote.doc.saving') : t('quote.doc.savePdf')}
        </Button>
        <Toggle label={t('quote.doc.detail')} checked={detail} onChange={setDetail} />
        <Select<Language>
          label={t('quote.offer.language')}
          value={lang}
          options={SUPPORTED_LANGUAGES.map((l) => ({ value: l, label: LANGUAGE_NAMES[l] }))}
          onChange={setLang}
        />
        <Button variant="secondary" onClick={onClose}>
          {t('quote.close')}
        </Button>
      </div>
      <style>
        {pageRules({
          category: tt('report.category'),
          title: summary.name,
          footer: tt('quote.doc.footerName', { name: summary.name }),
        })}
      </style>
      <article className="report report--brand quote-doc" lang={lang}>
        {/* On screen only: in print, the page header draws it on every page. */}
        <div className="report__screen-head">
          <img src={logoDataUri(38)} alt="Younergy" />
          <div>
            <span>{tt('report.category')}</span>
            <strong>{summary.name}</strong>
          </div>
        </div>
        <header className="report__banner" style={{ backgroundImage: `url("${bannerUrl}")` }}>
          <p className="report__kicker">{tt('quote.doc.fileName')}</p>
          <h1>{summary.name}</h1>
          {summary.location && <p>{summary.location.label}</p>}
        </header>

        <div className="quote-doc__figures">
          <div>
            <strong>{fmt.qty(quote.kwp)} kWc</strong>
            <span>{tt('quote.doc.figurePower')}</span>
          </div>
          <div>
            <strong>{quote.modules}</strong>
            <span>{tt('quote.doc.figureModules')}</span>
          </div>
          <div>
            <strong>{fmt.chf(quote.total)} CHF</strong>
            <span>{tt('quote.priceIncl')}</span>
          </div>
        </div>

        <dl className="report__infos">
          <div>
            <dt>{tt('quote.doc.project')}</dt>
            <dd>{summary.name}</dd>
          </div>
          <div>
            <dt>{tt('quote.doc.site')}</dt>
            <dd>{summary.location?.label ?? '—'}</dd>
          </div>
          <div>
            <dt>{tt('quote.doc.date')}</dt>
            <dd>{date}</dd>
          </div>
          <div>
            <dt>{tt('quote.doc.installation')}</dt>
            <dd>
              {tt(
                quote.acKw > 0 ? 'quote.doc.installationValue' : 'quote.doc.installationNoInverter',
                {
                  kwp: fmt.qty(quote.kwp),
                  modules: quote.modules,
                  kw: fmt.qty(quote.acKw),
                },
              )}
            </dd>
          </div>
        </dl>

        <h2 className="quote-doc__title">{tt('quote.doc.title')}</h2>
        <table className="quote-doc__lines">
          <thead>
            <tr>
              <th>{tt('quote.doc.item')}</th>
              {detail && <th className="num">{tt('quote.col.qty')}</th>}
              {detail && <th>{tt('quote.col.unit')}</th>}
              <th className="num">{tt('quote.doc.priceChf')}</th>
            </tr>
          </thead>
          {sections.map((s) => (
            <tbody key={s.key}>
              <tr className="quote-doc__section">
                <th colSpan={detail ? 3 : 1}>{tt(`quote.sections.${s.key}`)}</th>
                <th className="num">{fmt.chf(s.price)}</th>
              </tr>
              {detail &&
                s.lines.map((l) => (
                  <tr key={l.id}>
                    <td>
                      {offerItem(l, tt)}
                      {l.product && <div className="quote-doc__product">{l.product}</div>}
                    </td>
                    {(() => {
                      // Lump sums and percentages: no quantity, the price says it all.
                      const unit = offerUnit(l.unit, tt);
                      return (
                        <>
                          <td className="num">{unit === null ? '' : fmt.qty(l.quantity)}</td>
                          <td>{unit ?? ''}</td>
                        </>
                      );
                    })()}
                    <td className="num">{fmt.chf(l.price)}</td>
                  </tr>
                ))}
            </tbody>
          ))}
        </table>

        <table className="quote-doc__totals">
          <tbody>
            <tr>
              <th>{tt('quote.priceExcl')}</th>
              <td className="num">{fmt.chf(quote.price)} CHF</td>
            </tr>
            <tr>
              <th>{tt('quote.vat', { pct: quote.vatPct })}</th>
              <td className="num">{fmt.chf(quote.vat)} CHF</td>
            </tr>
            <tr className="quote-doc__grand">
              <th>{tt('quote.priceIncl')}</th>
              <td className="num">{fmt.chf(quote.total)} CHF</td>
            </tr>
          </tbody>
        </table>
        <p className="report__note">{tt('quote.doc.footer')}</p>

        <div className="quote-doc__signatures">
          <div>
            <span>{tt('quote.doc.signYounergy')}</span>
            <i />
            <small>{tt('quote.doc.signLine')}</small>
          </div>
          <div>
            <span>{tt('quote.doc.signClient')}</span>
            <i />
            <small>{tt('quote.doc.signLine')}</small>
          </div>
        </div>
        <p className="report__note">
          {['Younergy', head?.address.join(', '), COMPANY_CONTACT].filter(Boolean).join(' · ')}
        </p>
      </article>
    </div>,
    document.body,
  );
}
