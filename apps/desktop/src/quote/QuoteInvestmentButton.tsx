import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Button, Toggle } from '@pv/ui';
import type { Battery_Serialize, Economics_Serialize } from '../bindings';
import { toCommandError } from '../commands/runCommand';
import { api, unwrap } from '../ipc';
import { useToastStore } from '../store/toast';
import { applyQuoteInvestment } from './investment';

/**
 * « Reprendre le prix du devis »: the quote's client price becomes the investment of the
 * economic study (and what the battery adds, the battery's price), excl. VAT unless asked.
 */
export function QuoteInvestmentButton({
  economics,
  battery,
}: {
  economics: Economics_Serialize;
  battery: Battery_Serialize | null;
}) {
  const { t, i18n } = useTranslation();
  const [vat, setVat] = useState(false);
  const [busy, setBusy] = useState(false);
  const chf = (v: number) =>
    new Intl.NumberFormat(i18n.language, { maximumFractionDigits: 0 }).format(v);
  const run = async () => {
    setBusy(true);
    try {
      const split = await unwrap(api.quoteInvestment());
      const k = vat ? 1 + split.vatPct / 100 : 1;
      if (await applyQuoteInvestment(split, economics, battery, vat)) {
        const withBattery = battery && split.batteryChf != null;
        useToastStore.getState().push({
          key: withBattery ? 'quote.invest.doneBattery' : 'quote.invest.done',
          params: {
            pv: chf(split.pvChf * k),
            battery: chf((split.batteryChf ?? 0) * k),
            vat: vat ? t('quote.invest.incl') : t('quote.invest.excl'),
          },
        });
      }
    } catch (e) {
      useToastStore.getState().push(toCommandError(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="quote__invest">
      <Button variant="secondary" disabled={busy} onClick={() => void run()}>
        {t('quote.invest.button')}
      </Button>
      <Toggle label={t('quote.invest.vat')} checked={vat} onChange={setVat} />
    </div>
  );
}
