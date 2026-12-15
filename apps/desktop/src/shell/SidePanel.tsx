import { useTranslation } from 'react-i18next';
import { Button, Panel, Select, Stat, Toggle } from '@pv/ui';
import { api, unwrap } from '../ipc';
import { useToastStore } from '../store/toast';
import { toCommandError } from '../commands/runCommand';
import { useProjectStore } from '../store/project';
import { useViewStore } from '../store/view';
import { StaticsPanel } from './StaticsPanel';
import { BomPanel } from '../bom/BomPanel';
import type { ColorMode } from '../viewport3d/PanelMeshes';
import { BuildingPanel } from '../panels/BuildingPanel';
import { ProjectSitePanel } from '../panels/ProjectSitePanel';
import { RoofPanel } from '../panels/RoofPanel';
import { ArraysPanel } from '../panels/ArraysPanel';
import { ConnectionPanel } from '../panels/ConnectionPanel';
import { ConsumptionPanel } from '../panels/ConsumptionPanel';
import { ProductionPanel } from '../panels/ProductionPanel';
import { QuickPanel } from '../panels/QuickPanel';
import { useWorkflowStore } from '../store/workflow';
import { ErrorBoundary } from './ErrorBoundary';

/**
 * Right-hand panel, by step: the building form, the roof faces, or (layout) selection,
 * display options, statics and bill of materials.
 */
export function SidePanel() {
  const step = useWorkflowStore((s) => s.step);
  const open = useProjectStore((s) => s.summary !== null);
  // Fields typed in by hand and nothing laid out in 3-D: the estimate is shown right here.
  const quickOnly = useProjectStore(
    (s) => (s.summary?.quick.arrays?.length ?? 0) > 0 && s.summary?.activeModuleCount === 0,
  );
  // Home screen: nothing to edit yet.
  if (!open) return <aside className="app__right" />;
  if (step === 'building') {
    return (
      <aside className="app__right">
        <ErrorBoundary>
          <ProjectSitePanel />
          <QuickPanel />
          {quickOnly && <ProductionPanel />}
          <BuildingPanel />
        </ErrorBoundary>
      </aside>
    );
  }
  if (step === 'roof') {
    return (
      <aside className="app__right">
        <ErrorBoundary>
          <RoofPanel />
        </ErrorBoundary>
      </aside>
    );
  }
  if (step === 'consumption') {
    return (
      <aside className="app__right">
        <ErrorBoundary>
          <ConsumptionPanel />
        </ErrorBoundary>
      </aside>
    );
  }
  if (step === 'connection') {
    return (
      <aside className="app__right">
        <ErrorBoundary>
          <ConnectionPanel />
          <ProductionPanel />
        </ErrorBoundary>
      </aside>
    );
  }
  return <LayoutPanels />;
}

function LayoutPanels() {
  const { t, i18n } = useTranslation();
  const colorMode = useViewStore((s) => s.colorMode);
  const setColorMode = useViewStore((s) => s.setColorMode);
  const showSurroundings = useViewStore((s) => s.showSurroundings);
  const showDrone = useViewStore((s) => s.showDrone);
  const setShowDrone = useViewStore((s) => s.setShowDrone);
  const hasDrone = useProjectStore((s) => s.summary?.drone != null);
  const hasSurveyModels = useViewStore((s) => s.surveyModels.length > 0);
  const showSurveyModels = useViewStore((s) => s.showSurveyModels);
  const setShowSurveyModels = useViewStore((s) => s.setShowSurveyModels);
  const setShowSurroundings = useViewStore((s) => s.setShowSurroundings);
  const count = useViewStore((s) => s.selectionCount);
  const wp = useProjectStore((s) => s.summary?.modulePeakPowerWp ?? 0);
  const kwp = new Intl.NumberFormat(i18n.language, {
    minimumFractionDigits: 2,
    maximumFractionDigits: 2,
  }).format((count * wp) / 1000);

  return (
    <aside className="app__right">
      <ErrorBoundary>
        <ArraysPanel />
        <Panel title={t('selection.title')}>
          <Stat label={t('selection.count')} value={t('selection.modules', { count })} />
          <Stat label={t('selection.power')} value={t('selection.kwp', { kwp })} />
        </Panel>
        <Panel title={t('display.title')}>
          <Select<ColorMode>
            label={t('display.colorMode')}
            value={colorMode}
            options={[
              { value: 'default', label: t('display.colorModes.default') },
              { value: 'string', label: t('display.colorModes.string') },
              { value: 'shading', label: t('display.colorModes.shading') },
            ]}
            onChange={setColorMode}
          />
          <Toggle
            label={t('display.surroundings')}
            checked={showSurroundings}
            onChange={setShowSurroundings}
          />
          {hasDrone && (
            <Toggle label={t('display.drone')} checked={showDrone} onChange={setShowDrone} />
          )}
          {hasSurveyModels && (
            <Toggle
              label={t('display.surveyModel')}
              checked={showSurveyModels}
              onChange={setShowSurveyModels}
            />
          )}
          <Button
            variant="secondary"
            onClick={() => {
              unwrap(api.exportDxf(null))
                .then((path) => {
                  if (path)
                    useToastStore.getState().push({ key: 'display.dxfSaved', params: { path } });
                })
                .catch((e: unknown) => {
                  useToastStore.getState().push(toCommandError(e));
                });
            }}
          >
            {t('display.exportDxf')}
          </Button>
        </Panel>
        <StaticsPanel />
        <BomPanel />
      </ErrorBoundary>
    </aside>
  );
}
