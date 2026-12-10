import { useEffect, useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { create } from 'zustand';
import { Button, Panel } from '@pv/ui';
import type { PlanTitle_Deserialize, StringPlan_Serialize } from '../bindings';
import { toCommandError } from '../commands/runCommand';
import { api, unwrap } from '../ipc';
import { useProjectStore } from '../store/project';
import { useToastStore } from '../store/toast';
import { PLAN_LAYERS, toDxf, toSvg } from './model';

/** String plan view state (UI only). */
interface StringPlanViewState {
  open: boolean;
  setOpen: (open: boolean) => void;
}

export const useStringPlanStore = create<StringPlanViewState>()((set) => ({
  open: false,
  setOpen: (open) => {
    set({ open });
  },
}));

function report(e: unknown) {
  useToastStore.getState().push(toCommandError(e));
}

type TitleFields = Pick<PlanTitle_Deserialize, 'author' | 'projectNo' | 'index' | 'description'>;

const AUTHOR_KEY = 'pv.stringPlan.author';
const projectKey = (id: string) => `pv.stringPlan.title.${id}`;

/** Title-block fields: the author is remembered for every project, the rest per project. */
function loadTitle(projectId: string): TitleFields {
  let own: Partial<TitleFields>;
  try {
    own = JSON.parse(localStorage.getItem(projectKey(projectId)) ?? '{}') as Partial<TitleFields>;
  } catch {
    own = {};
  }
  return {
    author: localStorage.getItem(AUTHOR_KEY) ?? '',
    projectNo: own.projectNo ?? '',
    index: own.index ?? 'A',
    description: own.description ?? '',
  };
}

function storeTitle(projectId: string, f: TitleFields) {
  localStorage.setItem(AUTHOR_KEY, f.author ?? '');
  const { projectNo, index, description } = f;
  localStorage.setItem(projectKey(projectId), JSON.stringify({ projectNo, index, description }));
}

/**
 * House-format string plan (« Plan de string »): A3 sheet with the modules coloured per
 * string, the wires and terminals, the inverter tables and the title block; SVG preview,
 * DXF / SVG export.
 */
export function StringPlanView() {
  const { t, i18n } = useTranslation();
  const open = useStringPlanStore((s) => s.open);
  const setOpen = useStringPlanStore((s) => s.setOpen);
  const summary = useProjectStore((s) => s.summary);
  const projectId = summary?.projectId ?? '';
  const [stored, setStored] = useState<{ id: string; f: TitleFields } | null>(null);
  // The fields of the open project (read again when another project opens).
  const fields = useMemo(
    () => (stored?.id === projectId ? stored.f : loadTitle(projectId)),
    [stored, projectId],
  );
  const [plan, setPlan] = useState<StringPlan_Serialize | null>(null);

  useEffect(() => {
    if (!open || !summary) return;
    const date = new Date().toLocaleDateString('fr-CH');
    unwrap(api.stringPlan({ ...fields, date }))
      .then(setPlan)
      .catch((e: unknown) => {
        setPlan(null);
        report(e);
      });
  }, [open, summary, fields]);

  const svg = useMemo(
    () => (plan ? toSvg(plan, t) : ''),
    // The texts follow the language.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [plan, t, i18n.language],
  );

  const save = async (kind: 'dxf' | 'svg', path: string | null = null) => {
    if (!plan || !summary) return;
    const text = kind === 'dxf' ? toDxf(plan, t, PLAN_LAYERS) : svg;
    try {
      const saved = await unwrap(
        api.saveDrawing(
          `${summary.name} - ${t('stringPlan.ui.fileName')}.${kind}`,
          kind,
          text,
          path,
        ),
      );
      if (saved)
        useToastStore.getState().push({ key: 'stringPlan.ui.saved', params: { path: saved } });
    } catch (e) {
      report(e);
    }
  };

  // Development builds: automated checks export without the native dialog.
  useEffect(() => {
    if (!import.meta.env.DEV || !open) return;
    const w = window as unknown as {
      __pvStringPlanSave?: (kind: 'dxf' | 'svg', p: string) => Promise<void>;
    };
    w.__pvStringPlanSave = (kind, p) => save(kind, p);
    return () => {
      delete w.__pvStringPlanSave;
    };
  });

  if (!open || !summary) return null;
  const commit = (patch: Partial<TitleFields>) => {
    const next = { ...fields, ...patch };
    storeTitle(projectId, next);
    setStored({ id: projectId, f: next });
  };
  return (
    <section className="library quote nibt" aria-label={t('stringPlan.ui.title')}>
      <header className="library__bar">
        <h2 className="library__title">{t('stringPlan.ui.title')}</h2>
        <span className="quote__source">{t('stringPlan.ui.subtitle')}</span>
        <div className="topbar__spacer" />
        <Button variant="secondary" disabled={!plan} onClick={() => void save('svg')}>
          {t('stringPlan.ui.exportSvg')}
        </Button>
        <Button variant="secondary" disabled={!plan} onClick={() => void save('dxf')}>
          {t('stringPlan.ui.exportDxf')}
        </Button>
        <Button
          onClick={() => {
            setOpen(false);
          }}
        >
          {t('stringPlan.ui.close')}
        </Button>
      </header>
      <div className="quote__body">
        <div className="quote__side">
          <Panel title={t('stringPlan.ui.cartouche')}>
            {(['author', 'projectNo', 'index', 'description'] as const).map((k) => (
              <PlainField
                key={`${projectId}-${k}`}
                label={t(`stringPlan.ui.fields.${k}`)}
                value={fields[k] ?? ''}
                onCommit={(v) => {
                  commit({ [k]: v });
                }}
              />
            ))}
          </Panel>
          {plan && (
            <Panel title={t('stringPlan.ui.strings')}>
              {plan.strings.length === 0 && (
                <p className="quote__note">{t('stringPlan.ui.noStrings')}</p>
              )}
              <ul className="obstacle-list string-plan__list">
                {plan.strings.map((s) => (
                  <li key={s.label} className="obstacle-list__item">
                    <span className="string-plan__chip" style={{ background: s.color }} />
                    <span>{s.label}</span>
                    <span className="string-plan__count">
                      {t('stringPlan.ui.modules', { count: s.modules })}
                    </span>
                  </li>
                ))}
              </ul>
              {plan.unstrung > 0 && (
                <p className="quote__note">
                  {t('stringPlan.ui.unstrung', { count: plan.unstrung })}
                </p>
              )}
            </Panel>
          )}
        </div>
        <div className="quote__main">
          {plan && (
            <div
              className="nibt__drawing"
              role="img"
              aria-label={t('stringPlan.ui.drawing')}
              dangerouslySetInnerHTML={{ __html: svg }}
            />
          )}
        </div>
      </div>
    </section>
  );
}

/** A text input that commits on blur or Enter (empty allowed). */
function PlainField({
  label,
  value,
  onCommit,
}: {
  label: string;
  value: string;
  onCommit: (v: string) => void;
}) {
  const [draft, setDraft] = useState<string | null>(null);
  const commit = () => {
    if (draft !== null && draft.trim() !== value) onCommit(draft.trim());
    setDraft(null);
  };
  return (
    <label className="pv-field form-field">
      <span className="pv-field__label">{label}</span>
      <input
        className="form-input"
        value={draft ?? value}
        onChange={(e) => {
          setDraft(e.target.value);
        }}
        onBlur={commit}
        onKeyDown={(e) => {
          if (e.key === 'Enter') commit();
          if (e.key === 'Escape') setDraft(null);
        }}
      />
    </label>
  );
}
