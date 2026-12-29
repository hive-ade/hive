//! An element of a worktree's previewed page (38.14, `docs/spike/element-picker.md`): what the UI
//! asks the app about the page, what the app's scripts answer there, and the element the user
//! picked, as the UI hands it to the service to make a text for an agent of it. All that comes
//! from the page is its own word.

use serde::{Deserialize, Serialize};

/// What the UI asks the app about the previewed page: numbers and names, never a script.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Ask {
    /// The element at a point of the frame, in CSS pixels.
    Point { x: f64, y: f64 },
    /// The one beside the last element answered, which stays when there is none; beside the
    /// page's root when none was answered.
    Step { to: Step },
    /// The last element answered: where it is now.
    Again,
    /// The last element answered, again, with the component that wrote it.
    Choose,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    Parent,
    Child,
    Next,
    Previous,
}

/// Why the page gave no answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Problem {
    /// The preview has no page to ask: none was opened, no server answered, or its frame is gone.
    Gone,
    /// The page is at another address than the one shown.
    Moved,
    /// The last element answered is not there any more: the page was loaded again, or changed.
    Changed,
    /// It took too long.
    Slow,
    /// The question before this one is still unanswered.
    Busy,
    /// It answered something else, or the script failed there.
    Failed,
}

/// What the app's script answers from the page.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Answer {
    pub origin: String,
    /// The page's path, without its query.
    pub page: String,
    /// None where there is nothing.
    pub element: Option<Found>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Found {
    /// The element's place among its parent's children, from the page's root down.
    pub path: Vec<u32>,
    pub tag: String,
    pub selector: String,
    /// How many elements `selector` matches; 0 when they could not be counted.
    pub matches: u32,
    pub text: String,
    /// Its left, top, width and height in the frame, in CSS pixels.
    #[serde(rename = "box")]
    pub place: [f64; 4],
}

/// An element of the page, as the UI outlines it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Shown {
    pub tag: String,
    #[serde(rename = "box")]
    pub place: [f64; 4],
    pub picked: Picked,
}

/// An element of the page, as an agent is told of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Picked {
    /// The page's address, without its query.
    pub page: String,
    pub selector: String,
    pub matches: u32,
    pub text: String,
    pub hint: Option<Hint>,
}

/// Which component wrote an element, as the framework's development build says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hint {
    pub component: Option<String>,
    /// As the page has it: a path of the disk, or one of its dev server.
    pub file: Option<String>,
    pub line: Option<u32>,
    /// `file` is where the component is used, not where it is written.
    pub used: bool,
}
