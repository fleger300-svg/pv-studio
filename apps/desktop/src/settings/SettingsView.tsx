import { useEffect, useId, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Button, Panel, Select } from '@pv/ui';
import type { ApiKeyStatus_Serialize, KeyCheck, LocalModel } from '../bindings';
import { api, unwrap } from '../ipc';
import { toCommandError } from '../commands/runCommand';
import { useEngineStore } from '../store/engine';
import { useSettingsStore } from '../store/settings';
import { useToastStore } from '../store/toast';

function report(e: unknown) {
  useToastStore.getState().push(toCommandError(e));
}

/** Settings: the assistant's model and the API keys (Anthropic, Ollama Cloud). */
export function SettingsView() {
  const { t } = useTranslation();
  const setOpen = useSettingsStore((s) => s.setOpen);
  // Bumped when the Ollama key changes: the plan's model list is fetched again.
  const [cloudKeyVersion, setCloudKeyVersion] = useState(0);
  return (
    <section className="library settings" aria-label={t('settings.title')}>
      <header className="library__bar">
        <h2 className="library__title">{t('settings.title')}</h2>
        <div className="topbar__spacer" />
        <Button
          onClick={() => {
            setOpen(false);
          }}
        >
          {t('settings.close')}
        </Button>
      </header>
      <div className="settings__body">
        <EngineSection cloudKeyVersion={cloudKeyVersion} />
        <ApiKeySection provider="anthropic" />
        <ApiKeySection
          provider="ollama"
          onChange={() => {
            setCloudKeyVersion((v) => v + 1);
          }}
        />
      </div>
    </section>
  );
}

const PREFIX = { local: 'local:', ollamaCloud: 'cloud:' } as const;

/**
 * The assistant's model: Claude (Anthropic key, billed per question), a model of the local
 * Ollama (free, on this computer) or one of the user's Ollama Cloud plan (Ollama key, flat
 * subscription). Remembered on this computer.
 */
function EngineSection({ cloudKeyVersion }: { cloudKeyVersion: number }) {
  const { t, i18n } = useTranslation();
  const engine = useEngineStore((s) => s.engine);
  const setEngine = useEngineStore((s) => s.setEngine);
  const [models, setModels] = useState<LocalModel[] | null>(null);
  const [cloud, setCloud] = useState<LocalModel[] | null>(null);
  useEffect(() => {
    unwrap(api.assistantLocalModels())
      .then(setModels)
      .catch(() => {
        setModels([]);
      });
  }, []);
  useEffect(() => {
    unwrap(api.assistantCloudModels())
      .then(setCloud)
      .catch(() => {
        setCloud([]);
      });
  }, [cloudKeyVersion]);
  const value = engine.kind === 'anthropic' ? 'anthropic' : `${PREFIX[engine.kind]}${engine.model}`;
  const size = (m: LocalModel) =>
    m.sizeGb.toLocaleString(i18n.language, { maximumFractionDigits: 1 });
  const options = [
    { value: 'anthropic', label: t('settings.engine.anthropic') },
    ...(cloud ?? []).map((m) => ({
      value: `${PREFIX.ollamaCloud}${m.name}`,
      label: t('settings.engine.cloud', { model: m.name }),
    })),
    ...(models ?? []).map((m) => ({
      value: `${PREFIX.local}${m.name}`,
      label: t('settings.engine.local', { model: m.name, size: size(m) }),
    })),
  ];
  // A chosen model that is no longer offered stays listed.
  if (engine.kind !== 'anthropic' && !options.some((o) => o.value === value)) {
    options.push({
      value,
      label: t(
        engine.kind === 'local' ? 'settings.engine.localMissing' : 'settings.engine.cloudMissing',
        { model: engine.model },
      ),
    });
  }
  const hint = {
    anthropic: 'settings.engine.anthropicHint',
    local: 'settings.engine.localHint',
    ollamaCloud: 'settings.engine.cloudHint',
  }[engine.kind];
  return (
    <Panel title={t('settings.engine.title')}>
      <Select<string>
        label={t('settings.engine.label')}
        value={value}
        options={options}
        onChange={(v) => {
          if (v.startsWith(PREFIX.local)) {
            setEngine({ kind: 'local', model: v.slice(PREFIX.local.length) });
          } else if (v.startsWith(PREFIX.ollamaCloud)) {
            setEngine({ kind: 'ollamaCloud', model: v.slice(PREFIX.ollamaCloud.length) });
          } else {
            setEngine({ kind: 'anthropic' });
          }
        }}
      />
      <p className="panel-hint">{t(hint)}</p>
      {models !== null && models.length === 0 && (
        <p className="panel-hint">{t('settings.engine.noOllama')}</p>
      )}
      {cloud !== null && cloud.length === 0 && (
        <p className="panel-hint">{t('settings.engine.noCloud')}</p>
      )}
    </Panel>
  );
}

/** One provider's key: the API calls and the locale block of its texts. */
const PROVIDERS = {
  anthropic: {
    texts: 'settings.ai',
    status: () => api.apiKeyStatus(),
    save: (key: string) => api.setApiKey(key),
    remove: () => api.deleteApiKey(),
    test: () => api.testApiKey(),
  },
  ollama: {
    texts: 'settings.ollama',
    status: () => api.ollamaKeyStatus(),
    save: (key: string) => api.setOllamaKey(key),
    remove: () => api.deleteOllamaKey(),
    test: () => api.testOllamaKey(),
  },
} as const;

/**
 * The key goes in once and never comes out: after saving, the field is cleared and only the
 * status (source, last four characters) is shown.
 */
function ApiKeySection({
  provider,
  onChange,
}: {
  provider: keyof typeof PROVIDERS;
  onChange?: () => void;
}) {
  const { t } = useTranslation();
  const id = useId();
  const p = PROVIDERS[provider];
  const tx = (key: string, values?: Record<string, string>) => t(`${p.texts}.${key}`, values);
  const [status, setStatus] = useState<ApiKeyStatus_Serialize | null>(null);
  const [draft, setDraft] = useState('');
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<string | null>(null);

  useEffect(() => {
    unwrap(p.status()).then(setStatus).catch(report);
  }, [p]);

  const run = async (action: () => Promise<void>) => {
    setBusy(true);
    setMessage(null);
    try {
      await action();
    } catch (e) {
      report(e);
    } finally {
      setBusy(false);
    }
  };

  const save = () =>
    run(async () => {
      setStatus(await unwrap(p.save(draft)));
      setDraft('');
      setMessage(tx('saved'));
      onChange?.();
    });
  const remove = () =>
    run(async () => {
      setStatus(await unwrap(p.remove()));
      setMessage(tx('removed'));
      onChange?.();
    });
  const test = () =>
    run(async () => {
      const r: KeyCheck = await unwrap(p.test());
      setMessage(tx(`result.${r}`));
    });

  const source = status?.source ? t(`settings.ai.sources.${status.source}`) : '';
  return (
    <Panel title={tx('title')}>
      <p className="settings__status" role="status">
        {status?.configured
          ? tx('configured', { hint: status.hint ?? '', source })
          : tx('notConfigured')}
      </p>
      {status?.source === 'environment' && <p className="panel-hint">{tx('envOverride')}</p>}
      {status && !status.storeAvailable && (
        <p className="panel-hint">{t('settings.ai.storeUnavailable')}</p>
      )}
      <div className="pv-field form-field">
        <label htmlFor={id} className="pv-field__label">
          {tx('key')}
        </label>
        <input
          id={id}
          className="form-input"
          type="password"
          autoComplete="off"
          spellCheck={false}
          placeholder={tx('placeholder')}
          value={draft}
          disabled={busy || !status?.storeAvailable}
          onChange={(e) => {
            setDraft(e.target.value);
          }}
          onKeyDown={(e) => {
            if (e.key === 'Enter' && draft.trim()) void save();
          }}
        />
      </div>
      <div className="library__actions">
        <Button disabled={busy || draft.trim() === ''} onClick={() => void save()}>
          {t('settings.ai.save')}
        </Button>
        <Button
          variant="secondary"
          disabled={busy || !status?.configured}
          onClick={() => void test()}
        >
          {busy ? t('settings.ai.testing') : t('settings.ai.test')}
        </Button>
        <Button
          variant="secondary"
          disabled={busy || status?.source !== 'credentialStore'}
          onClick={() => void remove()}
        >
          {t('settings.ai.remove')}
        </Button>
      </div>
      {message && (
        <p className="library__report" role="status">
          {message}
        </p>
      )}
      <p className="panel-hint">{tx('privacy')}</p>
      <p className="panel-hint">{tx('help')}</p>
    </Panel>
  );
}
