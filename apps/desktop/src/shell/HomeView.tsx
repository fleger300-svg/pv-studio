import { useTranslation } from 'react-i18next';
import { Button } from '@pv/ui';
import { useProjectStore } from '../store/project';
import { useRecentStore } from '../store/recent';

/** Home screen (no project open): start a project, or reopen a recent one. */
export function HomeView() {
  const { t, i18n } = useTranslation();
  const loading = useProjectStore((s) => s.loading);
  const error = useProjectStore((s) => s.error);
  const newProject = useProjectStore((s) => s.newProject);
  const openProject = useProjectStore((s) => s.openProject);
  const importPvsol = useProjectStore((s) => s.importPvsol);
  const recent = useRecentStore((s) => s.projects);
  const forget = useRecentStore((s) => s.remove);
  const busy = loading !== null;
  const date = new Intl.DateTimeFormat(i18n.language, { dateStyle: 'medium', timeStyle: 'short' });
  return (
    <section className="home" aria-labelledby="home-title">
      <h2 id="home-title" className="home__title">
        {t('home.title')}
      </h2>
      <p className="home__lead">{t('home.lead')}</p>
      <div className="home__actions">
        <Button disabled={busy} onClick={() => void newProject()}>
          {t('project.new')}
        </Button>
        <Button variant="secondary" disabled={busy} onClick={() => void openProject()}>
          {t('project.open')}
        </Button>
        <Button variant="secondary" disabled={busy} onClick={() => void importPvsol()}>
          {loading === 'import' ? t('project.importing') : t('project.importPvsol')}
        </Button>
      </div>
      {error && (
        <p role="alert" className="home__error">
          {t(error.key, error.params)}
        </p>
      )}
      <h3 className="home__subtitle">{t('home.recent')}</h3>
      {recent.length === 0 ? (
        <p className="home__empty">{t('home.noRecent')}</p>
      ) : (
        <ul className="home__recent" aria-label={t('home.recent')}>
          {recent.map((r) => (
            <li key={r.path} className="home__recent-item">
              <button
                type="button"
                className="home__recent-open"
                disabled={busy}
                title={r.path}
                onClick={() => void openProject(r.path)}
              >
                <span className="home__recent-name">{r.name}</span>
                <span className="home__recent-meta">
                  {t('home.openedAt', { date: date.format(new Date(r.openedAt)) })} · {r.path}
                </span>
              </button>
              <button
                type="button"
                className="home__recent-forget"
                aria-label={t('home.forget', { name: r.name })}
                title={t('home.forget', { name: r.name })}
                onClick={() => {
                  forget(r.path);
                }}
              >
                ×
              </button>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
