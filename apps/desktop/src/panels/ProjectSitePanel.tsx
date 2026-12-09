import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Button, Panel, Stat } from '@pv/ui';
import { events, type DroneProgress, type Place, type RoofModelImport } from '../bindings';
import { runApplied, toCommandError } from '../commands/runCommand';
import { api, unwrap } from '../ipc';
import { useProjectStore } from '../store/project';
import { useToastStore } from '../store/toast';

function report(e: unknown) {
  useToastStore.getState().push(toCommandError(e));
}

/**
 * The horizon profile from north to north, south in the middle; heights scaled to the
 * highest point (10° at least).
 */
function HorizonSketch({ points, label }: { points: [number, number][]; label: string }) {
  const w = 180;
  const h = 40;
  const top = Math.max(10, ...points.map((p) => p[1]));
  const xy = points.map(([az, el]) => `${String((az / 360) * w)},${String(h - (el / top) * h)}`);
  return (
    <svg
      className="horizon-sketch"
      viewBox={`0 0 ${String(w)} ${String(h)}`}
      role="img"
      aria-label={label}
    >
      <polygon points={`0,${String(h)} ${xy.join(' ')} ${String(w)},${String(h)}`} />
      <line x1={w / 2} x2={w / 2} y1={0} y2={h} />
    </svg>
  );
}

/**
 * Project location (address search on geo.admin.ch, terrain altitude) and its typical
 * weather year (nearest MeteoSwiss station). Both are stored in the project: it then
 * recomputes offline.
 */
export function ProjectSitePanel() {
  const { t, i18n } = useTranslation();
  const summary = useProjectStore((s) => s.summary);
  const [text, setText] = useState('');
  const [places, setPlaces] = useState<Place[]>([]);
  const [busy, setBusy] = useState(false);
  const [placed, setPlaced] = useState<RoofModelImport | null>(null);

  useEffect(() => {
    let live = true;
    const timer = setTimeout(() => {
      if (text.trim().length < 3) {
        setPlaces([]);
        return;
      }
      unwrap(api.siteSearch(text))
        .then((p) => {
          if (live) setPlaces(p);
        })
        .catch(report);
    }, 300);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [text]);

  if (!summary) return null;
  const fmt = (v: number, digits = 1) =>
    new Intl.NumberFormat(i18n.language, { maximumFractionDigits: digits }).format(v);
  const loc = summary.location ?? null;
  const weather = summary.weather ?? null;

  const locate = async (place: Place) => {
    setBusy(true);
    try {
      await runApplied('apply', () => unwrap(api.siteLocate(place)));
      setText('');
      setPlaces([]);
    } catch (e) {
      report(e);
    } finally {
      setBusy(false);
    }
  };
  const fetchWeather = async () => {
    setBusy(true);
    try {
      await runApplied('apply', () => unwrap(api.siteFetchWeather()));
    } catch (e) {
      report(e);
    } finally {
      setBusy(false);
    }
  };
  const horizon = summary.horizon ?? null;
  const fetchHorizon = async () => {
    setBusy(true);
    try {
      await runApplied('apply', () => unwrap(api.siteFetchHorizon()));
    } catch (e) {
      report(e);
    } finally {
      setBusy(false);
    }
  };

  const surroundings = summary.surroundingsSource ?? null;
  const fetchSurroundings = async () => {
    setBusy(true);
    try {
      await runApplied('apply', () => unwrap(api.siteFetchSurroundings()));
    } catch (e) {
      report(e);
    } finally {
      setBusy(false);
    }
  };

  const surveyBuilding = async () => {
    setBusy(true);
    try {
      await runApplied('apply', () => unwrap(api.siteAddSurveyedBuilding(null, null)));
    } catch (e) {
      report(e);
    } finally {
      setBusy(false);
    }
  };

  const importModel = async () => {
    setBusy(true);
    try {
      const r = await unwrap(api.siteImportRoofModel(null));
      if (r) {
        useProjectStore.getState().setCounters({
          canUndo: r.result.canUndo,
          canRedo: r.result.canRedo,
          activeModuleCount: r.result.activeModuleCount,
        });
        setPlaced(r);
      }
    } catch (e) {
      report(e);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Panel title={t('location.title')}>
      <input
        className="form-input"
        type="search"
        placeholder={t('location.search')}
        aria-label={t('location.search')}
        value={text}
        onChange={(e) => {
          setText(e.target.value);
        }}
      />
      {places.length > 0 && (
        <ul className="face-list">
          {places.map((p) => (
            <li key={`${p.label}-${String(p.latDeg)}`}>
              <button
                type="button"
                className="face-list__item"
                disabled={busy}
                onClick={() => void locate(p)}
              >
                {p.label}
              </button>
            </li>
          ))}
        </ul>
      )}
      {loc ? (
        <>
          <Stat label={t('location.address')} value={loc.label} />
          <Stat
            label={t('location.coordinates')}
            value={`${fmt(loc.eastM, 0)} / ${fmt(loc.northM, 0)}`}
          />
          <Stat label={t('location.altitude')} value={`${fmt(loc.altitudeM, 0)} m`} />
        </>
      ) : (
        <p className="panel-hint">{t('location.noLocation')}</p>
      )}
      {loc && (
        <>
          <Button variant="secondary" disabled={busy} onClick={() => void surveyBuilding()}>
            {busy ? t('location.loading') : t('location.surveyBuilding')}
          </Button>
          <p className="panel-hint">{t('location.surveyBuildingHint')}</p>
          <Button variant="secondary" disabled={busy} onClick={() => void importModel()}>
            {busy ? t('location.loading') : t('location.importModel')}
          </Button>
          <p className="panel-hint">
            {placed
              ? t('location.modelPlaced', {
                  turn: fmt(placed.turnDeg),
                  gap: fmt(placed.spreadM * 100, 0),
                })
              : t('location.importModelHint')}
          </p>
        </>
      )}
      {weather ? (
        <>
          <Stat
            label={t('location.irradiation')}
            value={`${fmt(weather.annualGhiKwhM2, 0)} kWh/m²`}
          />
          <Stat label={t('location.meanTemp')} value={`${fmt(weather.meanTempC)} °C`} />
          <p className="panel-hint">{weather.source}</p>
        </>
      ) : (
        loc && <p className="panel-hint">{t('location.noWeather')}</p>
      )}
      <Button variant="secondary" disabled={!loc || busy} onClick={() => void fetchWeather()}>
        {busy
          ? t('location.loading')
          : weather
            ? t('location.refreshWeather')
            : t('location.fetchWeather')}
      </Button>
      {horizon ? (
        <>
          <Stat
            label={t('location.horizon')}
            value={t('location.horizonMax', {
              value: fmt(Math.max(0, ...horizon.points.map((p) => p[1]))),
            })}
          />
          <HorizonSketch points={horizon.points} label={t('location.horizon')} />
          <p className="panel-hint">{horizon.source}</p>
        </>
      ) : (
        loc && <p className="panel-hint">{t('location.noHorizon')}</p>
      )}
      <Button variant="secondary" disabled={!loc || busy} onClick={() => void fetchHorizon()}>
        {busy
          ? t('location.loading')
          : horizon
            ? t('location.refreshHorizon')
            : t('location.fetchHorizon')}
      </Button>
      {surroundings ? (
        <>
          <Stat label={t('location.surroundings')} value={t('location.surroundingsDone')} />
          <p className="panel-hint">{surroundings}</p>
        </>
      ) : (
        loc && <p className="panel-hint">{t('location.noSurroundings')}</p>
      )}
      <Button
        variant="secondary"
        disabled={!loc || busy || summary.buildings.length === 0}
        onClick={() => void fetchSurroundings()}
      >
        {busy
          ? t('location.loading')
          : surroundings
            ? t('location.refreshSurroundings')
            : t('location.fetchSurroundings')}
      </Button>
      {loc && <DroneSection />}
      <p className="panel-hint">{t('location.attribution')}</p>
    </Panel>
  );
}

/**
 * The textured 3-D model from drone photos: import (a folder of photos, about an hour),
 * progress, and what the project holds.
 */
function DroneSection() {
  const { t, i18n } = useTranslation();
  const drone = useProjectStore((s) => s.summary?.drone ?? null);
  const [progress, setProgress] = useState<DroneProgress | null>(null);
  const [started, setStarted] = useState(false);
  useEffect(() => {
    // A reconstruction started elsewhere (or before the panel opened) shows too.
    const off = events.droneProgress.listen((e) => {
      setProgress(e.payload.stage === 'done' ? null : e.payload);
    });
    void api.droneStatus().then((p) => {
      if (p) setProgress((now) => now ?? p);
    });
    return () => {
      void off.then((f) => {
        f();
      });
    };
  }, []);
  const running = started || progress != null;
  // Whether COLMAP and OpenMVS are there (null: not known yet).
  const [ready, setReady] = useState<boolean | null>(null);
  useEffect(() => {
    void api.droneToolsReady().then(setReady);
  }, []);
  const install = async () => {
    setStarted(true);
    setProgress(null);
    try {
      await unwrap(api.droneInstallTools());
      setReady(true);
    } catch (e) {
      report(e);
    } finally {
      setStarted(false);
      setProgress(null);
    }
  };
  const status = progress
    ? progress.stage === 'download'
      ? t('drone.downloading', { done: progress.step, total: progress.steps })
      : t('drone.progress', {
          step: progress.step,
          steps: progress.steps,
          stage: t(`drone.stages.${progress.stage}`),
        })
    : t('drone.starting');
  const start = async () => {
    setStarted(true);
    setProgress(null);
    try {
      await unwrap(api.droneImport(null));
    } catch (e) {
      report(e);
    } finally {
      setStarted(false);
      setProgress(null);
    }
  };
  const cm = new Intl.NumberFormat(i18n.language, { maximumFractionDigits: 0 });
  return (
    <>
      {drone ? (
        <>
          <Stat
            label={t('drone.title')}
            value={t('drone.done', {
              date: drone.flightDate ?? '—',
              used: drone.photosUsed,
              photos: drone.photos,
            })}
          />
          <p className="panel-hint">
            {t('drone.registered', { spread: cm.format(drone.spreadM * 100) })}
          </p>
        </>
      ) : (
        <p className="panel-hint">{t('drone.none')}</p>
      )}
      {ready === false && !running && <p className="panel-hint">{t('drone.needTools')}</p>}
      {ready === false ? (
        <Button variant="secondary" disabled={running} onClick={() => void install()}>
          {running ? status : t('drone.install')}
        </Button>
      ) : (
        <Button variant="secondary" disabled={running} onClick={() => void start()}>
          {running ? status : drone ? t('drone.reimport') : t('drone.import')}
        </Button>
      )}
      {running && (
        <>
          <Button variant="secondary" onClick={() => void api.droneCancel()}>
            {t('drone.cancel')}
          </Button>
          <p className="panel-hint">{t('drone.long')}</p>
        </>
      )}
    </>
  );
}
