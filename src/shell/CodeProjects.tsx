import { useEffect } from "react";
import type { CodeAnswer, CodeProject } from "../protocol";
import { useHive } from "../store";
import { transport } from "../transport";

// Settings → Plugins (38.21d): which language servers may run in each of this Mac's projects,
// one never asked about too. The service keeps the answers and says them; the editor asks.

/** One project's answers in a few words, for its closed row. */
export function answersText(project: CodeProject): string {
  if (project.refused) return "No language allowed";
  const parts = [STATE.true, STATE.before, STATE.beforeLimited, STATE.limited, STATE.false].flatMap(
    (state) => {
      const names = project.languages.filter((l) => stateOf(l) === state).map((l) => l.name);
      return names.length > 0 ? [`${state}: ${names.join(", ")}`] : [];
    },
  );
  return parts.join(" · ") || STATE.null;
}

const STATE = {
  true: "Allowed",
  // One answer for every language, from before each had its own. It is not about Hive's copy, which
  // asks, or starts in its sandbox where it can (TypeScript's and Python's on a Mac).
  before: "Allowed for a server of your own",
  beforeLimited: "Allowed for a server of your own; Hive's is limited to the project",
  // Never asked: Hive's own copy, in its sandbox (38.21c).
  limited: "Limited to the project",
  false: "Not allowed",
  null: "Not asked yet",
} as const;

function stateOf({ allowed, before, limited }: CodeAnswer): string {
  if (before) return limited ? STATE.beforeLimited : STATE.before;
  return allowed === null && limited ? STATE.limited : STATE[`${allowed}` as const];
}

/** The section. */
export function CodeProjects() {
  const projects = useHive((s) => s.codeLanguages?.projects);
  // Asked as the section opens, and again after any answer, the editor's too.
  const settings = useHive((s) => s.settings.projects);
  const answers = (projects ?? []).flatMap((project) => project.languages);
  const limited = [...new Set(answers.filter((l) => l.limited).map((l) => l.name))];
  // biome-ignore lint/correctness/useExhaustiveDependencies: asked again when they change.
  useEffect(() => void transport.listCodeLanguages(), [settings]);
  return (
    <section className="field settings-group" aria-labelledby="code-projects-title">
      <h4 id="code-projects-title">Language servers in your projects</h4>
      <p className="field-help">
        A language's server can run a project's code and any program, as you. Hive asks once for
        each project and language; installing one allows nothing.
      </p>
      {limited.length > 0 && (
        <p className="field-help">
          {new Intl.ListFormat("en").format(limited)}: Hive's own server starts without asking. It
          reads the project's files. macOS stops it from reading your other files, starting programs
          and using the network. Allowed, it runs without these limits.
        </p>
      )}
      {projects === undefined ? (
        <p className="field-help">Loading projects…</p>
      ) : projects.length === 0 ? (
        <p className="field-help">No projects yet.</p>
      ) : (
        <ul className="code-projects">
          {projects.map((project) => (
            <li key={project.id}>
              <ProjectAnswers project={project} />
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

/** One project, closed at first: its languages, each allowed or not. */
function ProjectAnswers({ project }: { project: CodeProject }) {
  const { id, name, refused, languages } = project;
  const all = refused ? "Ask for each language" : "Don't allow any";
  return (
    <details className="code-project">
      <summary>
        <span className="code-project-name" title={id}>
          {name}
        </span>
        <span className="code-project-state">{answersText(project)}</span>
      </summary>
      <ul>
        {languages.map((answer) => (
          <Answer key={answer.language} project={project} answer={answer} />
        ))}
      </ul>
      <button
        type="button"
        className="secondary"
        aria-label={`${all} in ${name}`}
        onClick={() => void transport.trustProject(id, null, refused, null)}
      >
        {all}
      </button>
    </details>
  );
}

/** A language's answer in `project`, and the ones it is not. */
function Answer({ project, answer }: { project: CodeProject; answer: CodeAnswer }) {
  const { allowed } = answer;
  const change = (to: boolean) => {
    const label = to ? "Allow" : "Don't allow";
    return (
      <button
        type="button"
        className="secondary"
        aria-label={`${label} ${answer.name} in ${project.name}`}
        // Not `disabled`: the one just pressed keeps the focus. Only the language's own answer
        // is one to keep: an old one for the whole project is not.
        aria-disabled={allowed === to}
        onClick={() => {
          if (allowed === to) return;
          void transport.trustProject(project.id, answer.language, to, null);
        }}
      >
        {label}
      </button>
    );
  };
  return (
    <li className="code-answer">
      <span className="code-project-name">{answer.name}</span>
      <span className="code-project-state">{stateOf(answer)}</span>
      {change(true)}
      {change(false)}
    </li>
  );
}
