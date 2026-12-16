import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Button } from '@pv/ui';
import type { ProposalFigures } from '../bindings';
import { toCommandError } from '../commands/runCommand';
import { api, unwrap } from '../ipc';
import { useToastStore } from '../store/toast';
import { useAssistantStore } from './AssistantPanel';

type Row = { key: string; of: (f: ProposalFigures) => number | null | undefined; digits: number };

const ROWS: readonly Row[] = [
  { key: 'modules', of: (f) => f.modules, digits: 0 },
  { key: 'kwp', of: (f) => f.kwp, digits: 2 },
  { key: 'yield', of: (f) => f.yieldKwh, digits: 0 },
  { key: 'fields', of: (f) => f.fields, digits: 0 },
  { key: 'inverters', of: (f) => f.inverters, digits: 0 },
  { key: 'strings', of: (f) => f.strings, digits: 0 },
  // No ballasted field reads as no block, so a new east-west field shows 0 → n.
  { key: 'ballast', of: (f) => f.ballastBlocks ?? 0, digits: 0 },
];

/**
 * The assistant's changes waiting for a decision: the figures before and after, the new
 * fields as ghosts in the 3-D view; accepted (one undo step) or refused (reverted).
 */
export function ProposalCard() {
  const { t, i18n } = useTranslation();
  const proposal = useAssistantStore((s) => s.proposal);
  const setProposal = useAssistantStore((s) => s.setProposal);
  const [busy, setBusy] = useState(false);
  if (!proposal) return null;
  const decide = async (accept: boolean) => {
    setBusy(true);
    try {
      await unwrap(accept ? api.assistantAccept() : api.assistantReject());
      setProposal(null);
    } catch (e) {
      useToastStore.getState().push(toCommandError(e));
    } finally {
      setBusy(false);
    }
  };
  const { before, after } = proposal;
  const rows = ROWS.filter(
    (r) => r.of(before) != null && r.of(after) != null && r.of(before) !== r.of(after),
  );
  return (
    <section className="proposal" aria-label={t('assistant.proposal.title')}>
      <h3 className="proposal__title">
        {t('assistant.proposal.title')}{' '}
        <span className="panel-hint">
          {t('assistant.proposal.commands', { count: proposal.commands })}
        </span>
      </h3>
      {rows.length > 0 && (
        <table className="proposal__table">
          <thead>
            <tr>
              <th />
              <th>{t('assistant.proposal.before')}</th>
              <th>{t('assistant.proposal.after')}</th>
            </tr>
          </thead>
          <tbody>
            {rows.map((r) => {
              const fmt = new Intl.NumberFormat(i18n.language, {
                maximumFractionDigits: r.digits,
                minimumFractionDigits: r.digits,
              });
              return (
                <tr key={r.key}>
                  <th scope="row">{t(`assistant.proposal.rows.${r.key}`)}</th>
                  <td>{fmt.format(r.of(before) ?? 0)}</td>
                  <td>{fmt.format(r.of(after) ?? 0)}</td>
                </tr>
              );
            })}
          </tbody>
        </table>
      )}
      {proposal.newArrays.length > 0 && (
        <p className="panel-hint">{t('assistant.proposal.ghost')}</p>
      )}
      <div className="proposal__actions">
        <Button disabled={busy} onClick={() => void decide(true)}>
          {t('assistant.proposal.accept')}
        </Button>
        <Button variant="secondary" disabled={busy} onClick={() => void decide(false)}>
          {t('assistant.proposal.reject')}
        </Button>
      </div>
    </section>
  );
}
