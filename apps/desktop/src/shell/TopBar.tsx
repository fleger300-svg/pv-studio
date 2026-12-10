import { useTranslation } from 'react-i18next';
import { Button, Select, Toggle } from '@pv/ui';
import { useLibraryStore } from '../store/library';
import { useSettingsStore } from '../store/settings';
import { SUPPORTED_LANGUAGES, type Language } from '@pv/locales';
import { isLanguage, setLanguage } from '../i18n';
import { useUiStore } from '../store/ui';
import { useStaticsStore } from '../store/statics';
import { useAssistantStore } from '../assistant/AssistantPanel';
import { useReportStore } from '../report/ReportView';
import { useQuoteStore } from '../quote/QuoteView';
import { useNibtStore } from '../nibt/NibtView';
import { useStringPlanStore } from '../stringPlan/StringPlanView';
import { useVariantStore } from '../variants/VariantView';
import { useEffect } from 'react';
import { useProjectStore } from '../store/project';

interface TopBarProps {
  projectName: string | null;
}

export function TopBar({ projectName }: TopBarProps) {
  const { t, i18n } = useTranslation();
  const theme = useUiStore((s) => s.theme);
  const setTheme = useUiStore((s) => s.setTheme);
  const current: Language = isLanguage(i18n.language) ? i18n.language : 'en';
  const computing = useStaticsStore((s) => s.busy);
  const libraryOpen = useLibraryStore((s) => s.open);
  const setLibraryOpen = useLibraryStore((s) => s.setOpen);
  const settingsOpen = useSettingsStore((s) => s.open);
  const setSettingsOpen = useSettingsStore((s) => s.setOpen);
  const setReportOpen = useReportStore((s) => s.setOpen);
  const quoteOpen = useQuoteStore((s) => s.open);
  const setQuoteOpen = useQuoteStore((s) => s.setOpen);
  const nibtOpen = useNibtStore((s) => s.open);
  const setNibtOpen = useNibtStore((s) => s.setOpen);
  const planOpen = useStringPlanStore((s) => s.open);
  const setPlanOpen = useStringPlanStore((s) => s.setOpen);
  const variantsOpen = useVariantStore((s) => s.open);
  const setVariantsOpen = useVariantStore((s) => s.setOpen);
  const variantName = useVariantStore((s) => s.activeName);
  const syncVariant = useVariantStore((s) => s.syncActive);
  const projectPath = useProjectStore((s) => s.summary?.path ?? null);
  useEffect(() => {
    if (projectPath) void syncVariant();
    else useVariantStore.setState({ activeName: null, open: false });
  }, [projectPath, syncVariant]);
  const assistantOpen = useAssistantStore((s) => s.open);
  const setAssistantOpen = useAssistantStore((s) => s.setOpen);

  return (
    <header className="topbar">
      <h1 className="topbar__title">{t('app.title')}</h1>
      <span className="topbar__project">
        {projectName ?? t('app.noProject')}
        {projectName !== null && variantName !== null && (
          <span className="topbar__variant"> · {variantName}</span>
        )}
      </span>
      <div className="topbar__spacer" />
      {computing && (
        <span className="topbar__badge" role="status">
          {t('statics.computing')}
        </span>
      )}
      <div className="topbar__controls">
        <Button
          variant="secondary"
          disabled={projectName === null}
          onClick={() => {
            setReportOpen(true);
          }}
        >
          {t('report.open')}
        </Button>
        <Button
          variant={quoteOpen ? 'primary' : 'secondary'}
          aria-pressed={quoteOpen}
          disabled={projectName === null}
          onClick={() => {
            if (!quoteOpen) {
              setNibtOpen(false);
              setPlanOpen(false);
              setVariantsOpen(false);
            }
            setQuoteOpen(!quoteOpen);
          }}
        >
          {t('quote.open')}
        </Button>
        <Button
          variant={nibtOpen ? 'primary' : 'secondary'}
          aria-pressed={nibtOpen}
          disabled={projectName === null}
          onClick={() => {
            if (!nibtOpen) {
              setQuoteOpen(false);
              setPlanOpen(false);
              setVariantsOpen(false);
            }
            setNibtOpen(!nibtOpen);
          }}
        >
          {t('nibt.ui.open')}
        </Button>
        <Button
          variant={planOpen ? 'primary' : 'secondary'}
          aria-pressed={planOpen}
          disabled={projectName === null}
          onClick={() => {
            if (!planOpen) {
              setQuoteOpen(false);
              setNibtOpen(false);
              setVariantsOpen(false);
            }
            setPlanOpen(!planOpen);
          }}
        >
          {t('stringPlan.ui.open')}
        </Button>
        <Button
          variant={variantsOpen ? 'primary' : 'secondary'}
          aria-pressed={variantsOpen}
          disabled={projectName === null}
          onClick={() => {
            if (!variantsOpen) {
              setQuoteOpen(false);
              setNibtOpen(false);
              setPlanOpen(false);
            }
            setVariantsOpen(!variantsOpen);
          }}
        >
          {t('variants.openButton')}
        </Button>
        <Button
          variant={assistantOpen ? 'primary' : 'secondary'}
          aria-pressed={assistantOpen}
          onClick={() => {
            setAssistantOpen(!assistantOpen);
          }}
        >
          {t('assistant.title')}
        </Button>
        <Button
          variant={libraryOpen ? 'primary' : 'secondary'}
          aria-pressed={libraryOpen}
          onClick={() => {
            setLibraryOpen(!libraryOpen);
          }}
        >
          {t('library.title')}
        </Button>
        <Button
          variant={settingsOpen ? 'primary' : 'secondary'}
          aria-pressed={settingsOpen}
          onClick={() => {
            setSettingsOpen(!settingsOpen);
          }}
        >
          {t('settings.open')}
        </Button>
        <Select<Language>
          label={t('topbar.language')}
          value={current}
          options={SUPPORTED_LANGUAGES.map((lng) => ({ value: lng, label: t(`languages.${lng}`) }))}
          onChange={(lng) => void setLanguage(lng)}
        />
        <Toggle
          label={t('topbar.theme.label')}
          checked={theme === 'dark'}
          onChange={(dark) => {
            setTheme(dark ? 'dark' : 'light');
          }}
        />
      </div>
    </header>
  );
}
