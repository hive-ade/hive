import { useEffect } from "react";
import type { CodeAnswer, CodeProject } from "../protocol";
import { useHive } from "../store";
import { transport } from "../transport";

// Settings → Plugins (38.21d): which language servers may run in each of this Mac's projects,
// one never asked about too. The service keeps the answers and says them; the editor asks.

/** One project's answers in a few words, for its closed row. */
export function answersText(project: CodeProject): string {
  if (project.refused) return "No language allowed";
  const named = (allowed: boolean) =>
    project.languages.filter((l) => l.allowed === allowed).map((l) => l.name);
  const [yes, no] = [named(true), named(false)];
  const parts = [
    yes.length > 0 && `Allowed: ${yes.join(", ")}`,
    no.length > 0 && `Not allowed: ${no.join(", ")}`,
  ].filter(Boolean);
  return parts.join(" · ") || "Not asked yet";
}

const STATE = { true: "Allowed", false: "Not allowed", null: "Not asked yet" } as const;

/** The section. */
export function CodeProjects() {
  const projects = useHive((s) => s.codeLanguages?.projects);
  // Asked as the section opens, and again after any answer, the editor's too.
  const settings = useHive((s) => s.settings.projects);
  // biome-ignore lint/correctness/useExhaustiveDependencies: asked again when they change.
  useEffect(() => void transport.listCodeLanguages(), [settings]);
  return (
    <section className="field settings-group" aria-labelledby="code-projects-title">
      <h4 id="code-projects-title">Language servers in your projects</h4>
      <p className="field-help">
        A language's server can run a project's code and any program, as you. Hive asks once for
        each project and language; installing one allows nothing.
      </p>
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
  const allowed = project.refused ? false : answer.allowed;
  const change = (to: boolean) => {
    const label = to ? "Allow" : "Don't allow";
    return (
      <button
        type="button"
        className="secondary"
        aria-label={`${label} ${answer.name} in ${project.name}`}
        // Not `disabled`: the one just pressed keeps the focus.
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
      <span className="code-project-state">{STATE[`${allowed}`]}</span>
      {change(true)}
      {change(false)}
    </li>
  );
}
