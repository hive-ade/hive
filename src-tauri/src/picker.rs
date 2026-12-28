//! Pointing at an element of the previewed page (38.14, `docs/spike/element-picker.md`): the
//! user's pointer and keys stay on a layer of Hive's over the preview, and Hive asks the frame
//! what is under them. Nothing is left in the page, which can neither start a question nor
//! answer one that was not asked.
//!
//! - **The UI sends numbers and names** ([`Ask`]), never a script: the two scripts are constants
//!   of this binary, given only numbers and a word this module writes.
//! - **Only the preview's frame is asked**: the one the app last opened at a dev server
//!   ([`Picker::framed`]), and an answer counts only from the origin the UI shows.
//! - **One question at a time**, each within [`LIMIT`]. A page that never answers is asked
//!   nothing more until it does, or until a new frame takes its place.
//! - **The answer is the page's word**: bounded and of a strict shape here, cleaned and marked by
//!   the service when it becomes a text for an agent (`hive::quote`).
//!
//! How WebKit is asked is [`Preview`]'s, which `macos.rs` answers.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use hive_protocol::element::{Answer, Ask, Hint, Picked, Problem, Shown};
use serde_json::{json, Value};
use tokio::sync::oneshot;

/// Asks what is at a point or beside the current element, in Hive's world.
const ELEMENT: &str = include_str!("picker/element.js");
/// Asks which component wrote the current element, in the page's world.
const HINT: &str = include_str!("picker/hint.js");
/// How long the page may take to answer.
pub const LIMIT: Duration = Duration::from_secs(1);
/// Most bytes of an answer.
const ANSWER: usize = 16 << 10;
/// `WKErrorJavaScriptInvalidFrameTarget`: the frame asked is gone.
pub const FRAME_GONE: isize = 12;

/// Where a script runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum World {
    /// Hive's own: the page's document, and none of its objects.
    Hive,
    /// The page's.
    Page,
}

/// How this macOS's WebKit lets the app ask a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Means {
    /// Without a user gesture (a private message of WebKit's).
    Quiet,
    /// With one that WebKit takes back once the script ends (the public message, macOS 14 and
    /// later). The page's own world is not asked: code of the page could run during the script.
    Forced,
    /// Only by leaving the page a user gesture, which it could use to write the clipboard or
    /// open a file chooser: it is not asked.
    None,
}

/// Given the script's answer, or the code of WebKit's error; dropped when it never comes.
pub type Reply = Box<dyn FnOnce(Result<String, isize>) + Send>;

/// The previewed page, as the platform reaches it.
pub trait Preview: Send + Sync {
    /// Runs `script` in the kept frame's `world` and hands its answer to `done`.
    fn run(&self, world: World, script: String, done: Reply);
}

/// The questions about one frame of the preview.
#[derive(Default)]
struct Turn {
    /// Which frame, counted.
    frame: u64,
    asking: bool,
    /// The last element answered: its place among its parent's children, from the root down.
    current: Option<Vec<u32>>,
}

pub struct Picker {
    means: Means,
    preview: Box<dyn Preview>,
    turn: Mutex<Turn>,
    limit: Duration,
}

/// A question being answered: once it is dropped the frame can be asked again.
struct Asking {
    picker: Arc<Picker>,
    frame: u64,
}

impl Drop for Asking {
    fn drop(&mut self) {
        let mut turn = self.picker.turn();
        if turn.frame == self.frame {
            turn.asking = false;
        }
    }
}

impl Picker {
    pub fn new(means: Means, preview: impl Preview + 'static) -> Self {
        Self {
            means,
            preview: Box::new(preview),
            turn: Mutex::default(),
            limit: LIMIT,
        }
    }

    /// What the UI is told of it: ready, or this macOS is too old.
    pub fn told(&self) -> Value {
        json!({"type": "element_picker", "ready": self.means != Means::None})
    }

    /// Whether the frame navigating to `to`, asked by the frame at `source`, is the preview's:
    /// the app opens it at a dev server. A frame inside the page is asked for by the page. The
    /// frame is then the one to ask, and keeps answering wherever its page goes.
    pub fn framed(&self, source: &str, to: &str, dev_url: Option<&tauri::Url>) -> bool {
        let to = tauri::Url::parse(to).is_ok_and(|url| crate::dev_server_url(&url));
        let preview = to && crate::ipc_from_app(source, true, dev_url);
        if preview {
            let mut turn = self.turn();
            *turn = Turn {
                frame: turn.frame + 1,
                ..Turn::default()
            };
        }
        preview
    }

    /// The answer to `ask` for the UI, whose preview shows `http://localhost:{port}`.
    pub async fn answer(self: Arc<Self>, port: u16, ask: Ask) -> Value {
        match self.pick(port, ask).await {
            Ok(element) => json!({ "element": element }),
            Err(problem) => json!({ "problem": problem }),
        }
    }

    async fn pick(self: &Arc<Self>, port: u16, ask: Ask) -> Result<Option<Shown>, Problem> {
        if self.means == Means::None {
            return Err(Problem::Failed);
        }
        let (frame, current) = {
            let turn = self.turn();
            (turn.frame, turn.current.clone())
        };
        let arguments = match (ask, &current) {
            (Ask::Point { x, y }, _) => json!({"x": x, "y": y}),
            (_, None) => return Ok(None),
            (Ask::Step { to }, Some(path)) => json!({"path": path, "step": to}),
            (Ask::Choose, Some(path)) => json!({ "path": path }),
        };
        let answer = self.ask(World::Hive, ELEMENT, &arguments).await?;
        let answer: Answer = serde_json::from_str(&answer).map_err(|_| Problem::Failed)?;
        let shown = format!("http://localhost:{port}");
        // A frame whose server did not answer stays at the blank page it began with.
        if answer.origin == "null" {
            return Err(Problem::Gone);
        }
        if answer.origin != shown {
            return Err(Problem::Moved);
        }
        let Some(element) = answer.element else {
            return Ok(None);
        };
        {
            let mut turn = self.turn();
            // A page of a frame that is gone meanwhile.
            if turn.frame != frame {
                return Err(Problem::Gone);
            }
            turn.current = Some(element.path.clone());
        }
        let hint = match (ask, self.means) {
            (Ask::Choose, Means::Quiet) => self.hint(&element.path).await,
            _ => None,
        };
        Ok(Some(Shown {
            tag: element.tag,
            place: element.place,
            picked: Picked {
                page: shown + &answer.page,
                selector: element.selector,
                matches: element.matches,
                text: element.text,
                hint,
            },
        }))
    }

    /// What the page says of the component at `path`; nothing when it says nothing usable.
    async fn hint(self: &Arc<Self>, path: &[u32]) -> Option<Hint> {
        let answer = self.ask(World::Page, HINT, &json!({ "path": path })).await;
        let hint: Hint = serde_json::from_str(&answer.ok()?).ok()?;
        (hint.component.is_some() || hint.file.is_some()).then_some(hint)
    }

    /// Runs `script` with `arguments` (numbers, and a word of `element::Step`) in the frame.
    async fn ask(
        self: &Arc<Self>,
        world: World,
        script: &str,
        arguments: &Value,
    ) -> Result<String, Problem> {
        let asking = {
            let mut turn = self.turn();
            match (turn.frame, turn.asking) {
                (0, _) => return Err(Problem::Gone),
                (_, true) => return Err(Problem::Busy),
                (frame, false) => {
                    turn.asking = true;
                    Asking {
                        picker: Arc::clone(self),
                        frame,
                    }
                }
            }
        };
        let (answered, answer) = oneshot::channel();
        let done = move |given| {
            // Before the answer: whoever gets it may ask again at once.
            drop(asking);
            let _ = answered.send(given);
        };
        let script = format!("(\n{script})({arguments})");
        self.preview.run(world, script, Box::new(done));
        match tokio::time::timeout(self.limit, answer).await {
            Err(_) => Err(Problem::Slow),
            Ok(Ok(Ok(text))) if text.len() <= ANSWER => Ok(text),
            Ok(Ok(Err(FRAME_GONE)) | Err(_)) => Err(Problem::Gone),
            Ok(Ok(_)) => Err(Problem::Failed),
        }
    }

    fn turn(&self) -> MutexGuard<'_, Turn> {
        self.turn.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests;
