import type { PluginReview } from "../protocol";
import { useHive } from "../store";
import { transport } from "../transport";
import { CloseIcon } from "./icons";
import { openSettings } from "./SettingsDialog";
import { showModal } from "./WorktreeMenu";

// The install dialog (31.2i, `docs/spike/plugins.md` §6): the plugin the service fetched and
// checked, what it adds and every permission it asks for, by name, before anything is
// installed. An update says what it asks for that the installed version did not, and what
// stays off because the user had turned it off. Nothing is granted until Install; Cancel leaves
// nothing behind. Several waiting are answered one after the other, none ever dropped unanswered.

/** Where the plugin comes from, in words. */
export function reviewSource(review: PluginReview): string {
  const source = review.source;
  if (source.kind === "git")
    return `${source.url} at ${source.ref} (${source.commit.slice(0, 12)})`;
  if (source.kind === "dev") return `${source.path}, loaded in place for development`;
  return source.path;
}

/** Answers the dialog shown: the next one waiting shows, else Settings → Plugins. */
function answer(review: PluginReview, install: boolean): void {
  const rest = useHive.getState().plugins.reviews.filter((r) => r.review !== review.review);
  useHive.setState((s) => ({ plugins: { ...s.plugins, reviews: rest } }));
  if (rest.length === 0) openSettings("Plugins");
  if (install) void transport.confirmPlugin(review.review);
  else void transport.cancelPlugin(review.review);
}

export function PluginInstallDialog() {
  const review = useHive((s) => s.plugins.reviews[0]);
  if (!review) return null;
  const blocked = review.problems.length > 0;
  const update = review.update;
  const verb = update ? "Update" : "Install";
  const cancel = () => answer(review, false);
  const granting = update ? update.asks : review.asks;
  return (
    // Its own element for each review, so the next one opens as a dialog of its own.
    <dialog
      key={review.review}
      className="dialog plugin-install"
      aria-labelledby="plugin-install-title"
      // Opens on Cancel (32.18): Enter grants nothing.
      ref={showModal(".secondary")}
      onClose={cancel}
    >
      <form
        onSubmit={(e) => {
          e.preventDefault();
          if (!blocked) answer(review, true);
        }}
      >
        <header>
          <h2 id="plugin-install-title">
            {verb} {review.name}?
          </h2>
          <button type="button" className="ghost" title="Close (Esc)" onClick={cancel}>
            <CloseIcon />
          </button>
        </header>
        <div className="dialog-body">
          <p>
            <strong>{review.name}</strong> {update ? `${update.version || "?"} → ` : ""}
            {review.version} <span className="plugin-id">({review.id})</span>
          </p>
          {review.description && <p>{review.description}</p>}
          <p className="field-help">From {reviewSource(review)}</p>
          <p>Adds {review.adds}.</p>
          {update ? (
            <>
              <Lines
                title="It now also asks to"
                lines={update.asks}
                empty="Nothing new is asked."
              />
              {update.drops.length > 0 && (
                <Lines title="It no longer asks to" lines={update.drops} />
              )}
              {update.off.length > 0 && (
                <Lines title="Stays off, as you turned it off" lines={update.off} />
              )}
            </>
          ) : (
            <Lines title="It asks to" lines={review.asks} empty="It asks for no permission." />
          )}
          {blocked && (
            <div role="alert">
              <p className="field-error">It can't be installed:</p>
              <ul className="plugin-problems">
                {review.problems.map((p) => (
                  <li key={p}>{p}</li>
                ))}
              </ul>
            </div>
          )}
          {!blocked && granting.length > 0 && (
            <p className="field-help">
              {verb} grants these. Each can be revoked in Settings → Plugins.
            </p>
          )}
        </div>
        <footer>
          <button type="button" className="secondary" onClick={cancel}>
            {blocked ? "Close" : "Cancel"}
          </button>
          {!blocked && (
            <button type="submit" className="primary">
              {verb}
            </button>
          )}
        </footer>
      </form>
    </dialog>
  );
}

/** A titled list of permissions, or `empty` when there are none. */
function Lines(props: { title: string; lines: string[]; empty?: string }) {
  if (props.lines.length === 0) return props.empty ? <p>{props.empty}</p> : null;
  return (
    <>
      <p>{props.title}:</p>
      <ul className="plugin-asks">
        {props.lines.map((line) => (
          <li key={line}>{line}</li>
        ))}
      </ul>
    </>
  );
}
