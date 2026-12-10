import { AssistantPanel, useProposalSync } from './assistant/AssistantPanel';
import { ReportView } from './report/ReportView';
import { QuoteView } from './quote/QuoteView';
import { NibtView } from './nibt/NibtView';
import { StringPlanView } from './stringPlan/StringPlanView';
import { VariantView } from './variants/VariantView';
import { useTranslation } from 'react-i18next';
import { TopBar } from './shell/TopBar';
import { WorkflowSteps } from './shell/WorkflowSteps';
import { ProjectPicker } from './shell/ProjectPicker';
import { HealthPanel } from './shell/HealthPanel';
import { HomeView } from './shell/HomeView';
import { useHealthSync } from './store/health';
import { SidePanel } from './shell/SidePanel';
import { Splitter } from './shell/Splitter';
import { Toolbar } from './shell/Toolbar';
import { Toasts } from './shell/Toasts';
import { ErrorBoundary } from './shell/ErrorBoundary';
import { useShortcuts } from './commands/shortcuts';
import { PlanView } from './editor2d/PlanView';
import { usePlanStore } from './store/plan';
import { useProjectStore } from './store/project';
import { isPlanStep, useWorkflowStore } from './store/workflow';
import { Viewport } from './viewport3d/Viewport';
import { Hud, useHudShortcut } from './perf/Hud';
import { ShadingLegend } from './viewport3d/ShadingLegend';
import { SunPanel } from './viewport3d/SunPanel';
import { useStaticsSync } from './statics/useStatics';
import { LibraryView } from './library/LibraryView';
import { UpdateProposals } from './library/UpdateProposals';
import { useLibraryStore } from './store/library';
import { SettingsView } from './settings/SettingsView';
import { useSettingsStore } from './store/settings';

export function App() {
  const { t } = useTranslation();
  const summary = useProjectStore((s) => s.summary);
  const modules = useProjectStore((s) => s.modules);
  const step = useWorkflowStore((s) => s.step);
  const ratio = usePlanStore((s) => s.ratio);
  const libraryOpen = useLibraryStore((s) => s.open);
  const settingsOpen = useSettingsStore((s) => s.open);
  useShortcuts();
  useHealthSync();
  useProposalSync();
  useHudShortcut();
  useStaticsSync();
  const split = isPlanStep(step);
  return (
    <div className="app">
      <TopBar projectName={summary?.name ?? null} />
      <aside className="app__left">
        <WorkflowSteps />
        <HealthPanel />
        <ProjectPicker />
      </aside>
      <main
        className={split ? 'app__viewport app__viewport--split' : 'app__viewport'}
        style={{ '--plan-ratio': ratio } as React.CSSProperties}
      >
        <ErrorBoundary>
          {summary && modules ? (
            <>
              {/* The 3D view keeps its place in the tree: switching steps never rebuilds it. */}
              {split && (
                <section className="app__plan" aria-label={t('plan.label')}>
                  <PlanView summary={summary} />
                </section>
              )}
              {split && <Splitter />}
              <section className="app__3d" aria-label={t('viewport.label')}>
                <Viewport summary={summary} modules={modules} />
                {summary.buildings.length === 0 && (
                  <p className="viewport-hint">{t('viewport.emptySite')}</p>
                )}
                <Toolbar modules={!split} />
                <Hud />
                <ShadingLegend />
                <SunPanel />
              </section>
            </>
          ) : (
            <HomeView />
          )}
        </ErrorBoundary>
        <UpdateProposals />
        {libraryOpen && (
          <ErrorBoundary>
            <LibraryView />
          </ErrorBoundary>
        )}
        {settingsOpen && (
          <ErrorBoundary>
            <SettingsView />
          </ErrorBoundary>
        )}
        <ErrorBoundary>
          <QuoteView />
        </ErrorBoundary>
        <ErrorBoundary>
          <NibtView />
        </ErrorBoundary>
        <ErrorBoundary>
          <StringPlanView />
        </ErrorBoundary>
        <ErrorBoundary>
          <VariantView />
        </ErrorBoundary>
        <Toasts />
        <AssistantPanel />
        <ReportView />
      </main>
      <SidePanel />
    </div>
  );
}
