import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { create } from 'zustand';
import { Button, Panel, Toggle } from '@pv/ui';
import type { VariantFigures, VariantInfo, VariantList } from '../bindings';
import { toCommandError } from '../commands/runCommand';
import { api, unwrap } from '../ipc';
import { TextInput } from '../library/inputs';
import { useProjectStore } from '../store/project';
import { useToastStore } from '../store/toast';

interface VariantViewState {
  open: boolean;
  /** Name of the variant being edited (`null`: the project has no variants). */
  activeName: string | null;
  setOpen: (open: boolean) => void;
  /** Re-reads the active variant's name (cheap). */
  syncActive: () => Promise<void>;
}

export const useVariantStore = create<VariantViewState>()((set) => ({
  open: false,
  activeName: null,
  setOpen: (open) => {
    set({ open });
  },
  syncActive: async () => {
    try {
      set({ activeName: await unwrap(api.variantActive()) });
    } catch {
      set({ activeName: null });
    }
  },
}));

function report(e: unknown) {
  useToastStore.getState().push(toCommandError(e));
}

/** One line of the comparison: label key, value, decimals, unit scale. */
type Row = {
  key: string;
  value: (f: VariantFigures) => number | string | null | undefined;
  decimals?: number;
};

const ROWS: Row[] = [
  { key: 'modules', value: (f) => f.modules, decimals: 0 },
  { key: 'peakKwp', value: (f) => f.peakKwp, decimals: 2 },
  { key: 'moduleLabels', value: (f) => f.moduleLabels.join(', ') },
  { key: 'inverters', value: (f) => f.inverters.join(', ') },
  { key: 'inverterAcKw', value: (f) => f.inverterAcKw, decimals: 1 },
  { key: 'yieldKwh', value: (f) => f.yieldKwh, decimals: 0 },
  { key: 'specificYield', value: (f) => f.specificYield, decimals: 0 },
  {
    key: 'performanceRatio',
    value: (f) => (f.performanceRatio == null ? null : f.performanceRatio * 100),
    decimals: 1,
  },
  { key: 'batteryKwh', value: (f) => f.batteryKwh, decimals: 1 },
  {
    key: 'selfConsumption',
    value: (f) => (f.selfConsumptionRate == null ? null : f.selfConsumptionRate * 100),
    decimals: 1,
  },
  {
    key: 'autarky',
    value: (f) => (f.autarkyRate == null ? null : f.autarkyRate * 100),
    decimals: 1,
  },
  { key: 'quoteTotal', value: (f) => f.quoteTotalChf, decimals: 0 },
  { key: 'npv', value: (f) => f.npvChf, decimals: 0 },
  { key: 'payback', value: (f) => f.paybackYears, decimals: 1 },
];

/** Variants of the project, side by side (as in PVsyst), and how to make and open them. */
export function VariantView() {
  const { t, i18n } = useTranslation();
  const open = useVariantStore((s) => s.open);
  const setOpen = useVariantStore((s) => s.setOpen);
  const syncActive = useVariantStore((s) => s.syncActive);
  const summary = useProjectStore((s) => s.summary);
  const openVariant = useProjectStore((s) => s.openVariant);
  const reload = useProjectStore((s) => s.reload);
  const loading = useProjectStore((s) => s.loading);
  const [list, setList] = useState<VariantList | null>(null);
  const [busy, setBusy] = useState(false);
  const [baseName, setBaseName] = useState<string | null>(null);
  const [newName, setNewName] = useState<string | null>(null);
  const [renaming, setRenaming] = useState<{ id: string; name: string } | null>(null);
  const [deleting, setDeleting] = useState<string | null>(null);

  /** Bumped to read the list again. */
  const [version, setVersion] = useState(0);
  const refresh = useCallback(() => {
    setVersion((v) => v + 1);
  }, []);

  useEffect(() => {
    if (!open || !summary) return;
    let live = true;
    unwrap(api.variantList())
      .then((l) => {
        if (live) setList(l);
      })
      .catch(report);
    return () => {
      live = false;
    };
  }, [open, summary, version]);

  if (!open || !summary) return null;

  const variants = list?.variants ?? [];
  const columns: { info: VariantInfo | null; figures: VariantFigures | null }[] =
    variants.length > 0
      ? variants.map((v) => ({ info: v, figures: v.figures ?? null }))
      : [{ info: null, figures: list?.current ?? null }];
  const base = baseName ?? t('variants.baseDefault');
  const next = newName ?? t('variants.newDefault', { n: Math.max(variants.length, 1) + 1 });
  const fmt = (v: number, decimals: number) =>
    new Intl.NumberFormat(i18n.language, { maximumFractionDigits: decimals }).format(v);
  const cell = (row: Row, f: VariantFigures | null) => {
    const v = f ? row.value(f) : null;
    if (v == null || v === '') return '—';
    return typeof v === 'number' ? fmt(v, row.decimals ?? 0) : v;
  };

  const run = async (action: () => Promise<unknown>) => {
    setBusy(true);
    try {
      await action();
    } catch (e) {
      report(e);
    } finally {
      setBusy(false);
    }
  };

  const add = () =>
    run(async () => {
      await unwrap(api.variantAdd(base, next));
      setNewName(null);
      await reload();
      await syncActive();
      refresh();
    });

  const openOne = (id: string) =>
    run(async () => {
      await openVariant(id);
      const err = useProjectStore.getState().error;
      if (err) {
        useToastStore.getState().push(err);
        return;
      }
      await syncActive();
      refresh();
    });

  const rename = () => {
    if (!renaming) return Promise.resolve();
    const { id, name } = renaming;
    return run(async () => {
      await unwrap(api.variantRename(id, name));
      setRenaming(null);
      await syncActive();
      refresh();
    });
  };

  const remove = (id: string) =>
    run(async () => {
      await unwrap(api.variantDelete(id));
      setDeleting(null);
      refresh();
    });

  const recompute = () =>
    run(async () => {
      await unwrap(api.variantRefresh());
      refresh();
    });

  return (
    <section className="library quote variants" aria-label={t('variants.title')}>
      <header className="library__bar">
        <h2 className="library__title">{t('variants.title')}</h2>
        <span className="quote__source">{t('variants.subtitle')}</span>
        <div className="topbar__spacer" />
        {(busy || loading === 'variant') && (
          <span className="topbar__badge" role="status">
            {t('variants.busy')}
          </span>
        )}
        <Button
          variant="secondary"
          disabled={busy || variants.length < 2}
          onClick={() => void recompute()}
        >
          {t('variants.recompute')}
        </Button>
        <Button
          onClick={() => {
            setOpen(false);
          }}
        >
          {t('variants.close')}
        </Button>
      </header>
      <div className="quote__body">
        <div className="quote__side">
          <Panel title={t('variants.newTitle')}>
            {variants.length === 0 && (
              <TextInput label={t('variants.baseName')} value={base} onChange={setBaseName} />
            )}
            <TextInput label={t('variants.newName')} value={next} onChange={setNewName} />
            <p className="panel-hint">{t('variants.newHint')}</p>
            <Button disabled={busy} onClick={() => void add()}>
              {t('variants.create')}
            </Button>
          </Panel>
          <Panel title={t('variants.sharedTitle')}>
            <p className="panel-hint">{t('variants.sharedHint')}</p>
            <Toggle
              label={t('variants.shareLoad')}
              checked={list?.shareLoad ?? true}
              onChange={(share) =>
                void run(async () => {
                  await unwrap(api.variantShareLoad(share));
                  refresh();
                })
              }
            />
          </Panel>
          <p className="panel-hint">{t('variants.storedHint')}</p>
        </div>
        <div className="quote__main">
          <table className="quote__table variants__table">
            <thead>
              <tr>
                <th />
                {columns.map(({ info }) => (
                  <th key={info?.id ?? 'current'} className="num" scope="col">
                    {info && renaming?.id === info.id ? (
                      <input
                        className="form-input"
                        aria-label={t('variants.renameLabel')}
                        value={renaming.name}
                        autoFocus
                        onChange={(e) => {
                          setRenaming({ id: info.id, name: e.target.value });
                        }}
                        onBlur={() => void rename()}
                        onKeyDown={(e) => {
                          if (e.key === 'Enter') void rename();
                          if (e.key === 'Escape') setRenaming(null);
                        }}
                      />
                    ) : (
                      <span className="variants__name">{info?.name ?? t('variants.current')}</span>
                    )}
                    {info?.active && (
                      <span className="library__badge">{t('variants.activeBadge')}</span>
                    )}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {ROWS.map((row) => (
                <tr key={row.key}>
                  <th scope="row">{t(`variants.rows.${row.key}`)}</th>
                  {columns.map(({ info, figures }) => (
                    <td key={info?.id ?? 'current'} className="num">
                      {cell(row, figures)}
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
            {variants.length > 0 && (
              <tfoot>
                <tr>
                  <th />
                  {variants.map((v) => (
                    <td key={v.id} className="variants__actions">
                      {!v.active && (
                        <Button disabled={busy} onClick={() => void openOne(v.id)}>
                          {t('variants.open', { name: v.name })}
                        </Button>
                      )}
                      <Button
                        variant="secondary"
                        disabled={busy}
                        onClick={() => {
                          setRenaming({ id: v.id, name: v.name });
                        }}
                      >
                        {t('variants.rename')}
                      </Button>
                      {!v.active &&
                        (deleting === v.id ? (
                          <Button variant="secondary" onClick={() => void remove(v.id)}>
                            {t('variants.confirmDelete')}
                          </Button>
                        ) : (
                          <Button
                            variant="secondary"
                            disabled={busy}
                            onClick={() => {
                              setDeleting(v.id);
                            }}
                          >
                            {t('variants.delete')}
                          </Button>
                        ))}
                      <span className="panel-hint">
                        {v.active
                          ? t('variants.live')
                          : v.stale
                            ? t('variants.stale')
                            : t('variants.storedAt', {
                                date: new Date(v.updatedAt).toLocaleString(i18n.language),
                              })}
                      </span>
                    </td>
                  ))}
                </tr>
              </tfoot>
            )}
          </table>
        </div>
      </div>
    </section>
  );
}
