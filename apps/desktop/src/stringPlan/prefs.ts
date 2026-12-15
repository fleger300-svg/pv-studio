import type { PlanTitle_Deserialize } from '../bindings';

/** The kinds of house plans. */
export type PlanKind = 'strings' | 'ballast';

export type TitleFields = Pick<
  PlanTitle_Deserialize,
  'author' | 'projectNo' | 'index' | 'description' | 'alignRoof'
>;

const AUTHOR_KEY = 'pv.stringPlan.author';
export const hiddenKey = (kind: PlanKind) => `pv.plans.hidden.${kind}`;

/** Layers switched off on a kind of plan (remembered for every project). */
export function loadHidden(kind: PlanKind): Set<string> {
  try {
    const raw = JSON.parse(localStorage.getItem(hiddenKey(kind)) ?? '[]') as unknown;
    return new Set(Array.isArray(raw) ? raw.filter((x): x is string => typeof x === 'string') : []);
  } catch {
    return new Set();
  }
}
const projectKey = (id: string) => `pv.stringPlan.title.${id}`;

/** Title-block fields: the author is remembered for every project, the rest per project. */
export function loadTitle(projectId: string): TitleFields {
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
    alignRoof: own.alignRoof === true,
  };
}

export function storeTitle(projectId: string, f: TitleFields) {
  localStorage.setItem(AUTHOR_KEY, f.author ?? '');
  const { projectNo, index, description, alignRoof } = f;
  localStorage.setItem(
    projectKey(projectId),
    JSON.stringify({ projectNo, index, description, alignRoof }),
  );
}
