//! A `WKWebView` set up as Hive's (the app at `tauri://localhost`, the preview in a sandboxed
//! frame, `guard_frames` on its navigations) and in no window, through the Objective-C runtime
//! as `src-tauri/src/macos.rs` calls it: no crate.

use std::cell::RefCell;
use std::ffi::{c_char, c_int, c_ulong, c_void, CStr, CString};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::ptr::null_mut;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::{mpsc, Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use hive_lib::picker::{Means, Picker, Preview, Reply};
use hive_protocol::element::Ask;
use serde_json::Value;

pub type Id = *mut c_void;
type Sel = *const c_void;
type Bool = c_char;

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    fn sel_registerName(name: *const c_char) -> Sel;
    fn class_addMethod(class: Id, name: Sel, imp: *const c_void, types: *const c_char) -> bool;
    fn objc_allocateClassPair(superclass: Id, name: *const c_char, extra: usize) -> Id;
    fn objc_registerClassPair(class: Id);
    fn objc_autoreleasePoolPush() -> *mut c_void;
    fn objc_autoreleasePoolPop(pool: *mut c_void);
    fn objc_msgSend();
    static _NSConcreteStackBlock: [*const c_void; 32];
}

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {}

#[link(name = "WebKit", kind = "framework")]
unsafe extern "C" {}

#[link(name = "Foundation", kind = "framework")]
unsafe extern "C" {
    fn NSSetUncaughtExceptionHandler(handler: extern "C" fn(Id));
}

/// Everything but the window server: a process that cannot reach it cannot draw on the screen,
/// take the focus or have a Dock icon, whatever AppKit or WebKit do in it.
const NO_WINDOW_SERVER: &str = "(version 1)(allow default)\
    (deny mach-lookup (global-name \"com.apple.windowserver.active\"))";
/// Set in the process that runs without it.
const DENIED: &str = "HIVE_ELEMENT_PICKER_DENIED";

/// Starts this program again without the window server, unless this is that process already or
/// the human asked for a window. From outside: libraries reach the server before `main`, so a
/// process that denied it to itself would be too late.
pub fn deny_the_window_server() {
    if windowed() || std::env::var_os(DENIED).is_some() {
        return;
    }
    let program = std::env::current_exe().unwrap_or_default();
    let error = std::process::Command::new("/usr/bin/sandbox-exec")
        .args(["-p", NO_WINDOW_SERVER])
        .arg(program)
        .args(std::env::args_os().skip(1))
        .env(DENIED, "1")
        .exec();
    panic!("sandbox-exec: {error}");
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFRunLoopDefaultMode: Id;
    fn CFRunLoopRunInMode(mode: Id, seconds: f64, after_one: u8) -> i32;
}

/// `[object name:arguments…]`, each argument with its type (arm64 has no variadic messages).
macro_rules! send {
    ($object:expr, $name:literal $(, $argument:expr => $type:ty)* ; $answer:ty) => {{
        // SAFETY: the message's own signature, given at each use; nil answers zero.
        unsafe {
            let call: unsafe extern "C" fn(Id, Sel $(, $type)*) -> $answer =
                std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
            call($object, sel_registerName($name.as_ptr()) $(, $argument)*)
        }
    }};
}

fn class(name: &CStr) -> Id {
    // SAFETY: a C string.
    let class = unsafe { objc_getClass(name.as_ptr()) };
    assert!(!class.is_null(), "{name:?}");
    class
}

fn string(text: &str) -> Id {
    let Ok(text) = CString::new(text) else {
        panic!("a NUL in {text:?}");
    };
    send!(class(c"NSString"), c"stringWithUTF8String:", text.as_ptr() => *const c_char; Id)
}

fn text(string: Id) -> String {
    let utf8 = send!(string, c"UTF8String"; *const c_char);
    if utf8.is_null() {
        return String::new();
    }
    // SAFETY: a NUL-terminated string the object keeps while it lives.
    unsafe { CStr::from_ptr(utf8) }
        .to_string_lossy()
        .into_owned()
}

fn url(text: &str) -> Id {
    send!(class(c"NSURL"), c"URLWithString:", string(text) => Id; Id)
}

/// `NSApplicationActivationPolicyRegular` and `…Prohibited`.
const REGULAR: isize = 0;
const PROHIBITED: isize = 2;

/// Whether the human asked for a window (never an agent, never CI).
fn windowed() -> bool {
    std::env::var_os("HIVE_ELEMENT_PICKER_WINDOW").is_some_and(|value| value == "1")
}

fn application() -> Id {
    send!(class(c"NSApplication"), c"sharedApplication"; Id)
}

/// Readies the process, before anything asks where the home is: a temporary one (returned), an
/// end without a crash report for an Objective-C exception, and nothing on the screen: there is
/// no screen here, and AppKit is told to make no window.
pub fn start() -> PathBuf {
    let home = std::env::temp_dir().join(format!("hive-element-picker-{}", std::process::id()));
    assert!(std::fs::create_dir_all(&home).is_ok(), "{}", home.display());
    std::env::set_var("HOME", &home);
    std::env::set_var("CFFIXED_USER_HOME", &home);
    // SAFETY: a function of the handler's signature, for the process's life.
    unsafe { NSSetUncaughtExceptionHandler(uncaught) };
    // SAFETY: never popped: the pool of what the tests leave for the process's life.
    unsafe { objc_autoreleasePoolPush() };
    let screens = send!(class(c"NSScreen"), c"screens"; Id);
    let screens = send!(screens, c"count"; usize);
    assert_eq!(
        screens > 0,
        windowed(),
        "{screens} screens; nothing was opened"
    );
    let policy = if windowed() { REGULAR } else { PROHIBITED };
    send!(application(), c"setActivationPolicy:", policy => isize; Bool);
    let set = send!(application(), c"activationPolicy"; isize);
    assert_eq!(set, policy, "the activation policy; nothing was opened");
    home
}

/// How long the whole program may take: some ten times what it takes on a busy Mac.
const ENOUGH: Duration = Duration::from_secs(300);

/// Ends the program, as failed, after [`ENOUGH`]: a web view may hold the main thread for ever,
/// where no `until` gives up.
pub fn watch_the_clock() {
    unsafe extern "C" {
        fn _exit(status: c_int) -> !;
    }
    std::thread::spawn(|| {
        std::thread::sleep(ENOUGH);
        eprintln!("still running after {ENOUGH:?}: stopped");
        // SAFETY: ends the process at once; `exit` would wait on what the main thread holds.
        unsafe { _exit(124) }
    });
}

/// Whether this is macOS 26 or later, Hive's CI and its developers' (`NSOperatingSystemVersion`):
/// there every check must run, and a WebKit without the messages they need is a failure.
pub fn recent() -> bool {
    #[repr(C)]
    struct Version(isize, isize, isize);
    let process = send!(class(c"NSProcessInfo"), c"processInfo"; Id);
    send!(process, c"isOperatingSystemAtLeastVersion:", Version(26, 0, 0) => Version; Bool) != 0
}

extern "C" fn uncaught(exception: Id) {
    eprintln!(
        "Objective-C exception: {}",
        text(send!(exception, c"reason"; Id))
    );
    std::process::exit(101);
}

/// Runs the main run loop once: until it handled something, or for `wait`.
fn turn(wait: Duration) {
    // SAFETY: the main thread's run loop, in a pool of its own.
    unsafe {
        let pool = objc_autoreleasePoolPush();
        CFRunLoopRunInMode(kCFRunLoopDefaultMode, wait.as_secs_f64(), 1);
        objc_autoreleasePoolPop(pool);
    }
}

/// How long anything may take before the test gives up.
const PATIENCE: Duration = Duration::from_secs(30);

/// Runs the run loop until `done` answers.
pub fn until<T>(what: &str, mut done: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    while start.elapsed() < PATIENCE {
        if let Some(answer) = done() {
            return answer;
        }
        turn(Duration::from_millis(5));
    }
    panic!("gave up waiting: {what}");
}

/// The frame infos `guard_frames` was asked about, frames only, in order; each retained.
static FRAMES: Mutex<Vec<usize>> = Mutex::new(Vec::new());
/// How many file choosers WebKit asked for (each answered "cancelled").
static CHOOSERS: AtomicUsize = AtomicUsize::new(0);
/// The app's own picker, told of the preview's frames as the app tells it.
pub static PICKER: Mutex<Option<Arc<Picker>>> = Mutex::new(None);
/// The preview's address in the app's page.
static PREVIEW: Mutex<String> = Mutex::new(String::new());

/// A block literal's head (the Blocks ABI): what calling one with an argument needs.
#[repr(C)]
struct Head {
    isa: *const c_void,
    flags: c_int,
    reserved: c_int,
    invoke: unsafe extern "C" fn(Id, isize),
}

/// The navigation delegate's own method, wry's part: what `guard_frames` admitted is allowed.
/// It is given the action `guard_frames` read, so the frame kept here is the one it would keep.
unsafe extern "C" fn decide(_: Id, _: Sel, _: Id, action: Id, handler: Id) {
    let frame = send!(action, c"targetFrame"; Id);
    if !frame.is_null() && send!(frame, c"isMainFrame"; Bool) == 0 {
        let frame = send!(frame, c"retain"; Id);
        FRAMES
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(frame as usize);
    }
    // SAFETY: WebKit's decision block, given `WKNavigationActionPolicyAllow`.
    unsafe { ((*handler.cast::<Head>()).invoke)(handler, 1) };
}

/// The UI delegate's: a file chooser asked for is counted and cancelled, never shown.
unsafe extern "C" fn choose(_: Id, _: Sel, _: Id, _: Id, _: Id, handler: Id) {
    CHOOSERS.fetch_add(1, SeqCst);
    // SAFETY: WebKit's block, given nil: nothing chosen.
    unsafe { ((*handler.cast::<Head>()).invoke)(handler, 0) };
}

/// The `tauri` scheme's: the app's page, with the app's policy and the preview's frame as
/// `ScriptsView.tsx` makes it.
unsafe extern "C" fn serve(_: Id, _: Sel, _: Id, task: Id) {
    let page = format!(
        "<!DOCTYPE html><body style=\"margin:0\"><iframe width=\"800\" height=\"600\" \
         style=\"border:0;display:block\" src=\"{}\" \
         sandbox=\"allow-scripts allow-same-origin allow-forms\"></iframe>",
        PREVIEW.lock().unwrap_or_else(PoisonError::into_inner)
    );
    let headers = send!(class(c"NSMutableDictionary"), c"dictionary"; Id);
    for (name, value) in [
        ("Content-Type", "text/html; charset=utf-8"),
        (
            "Content-Security-Policy",
            "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; \
             frame-src http://localhost:*",
        ),
    ] {
        send!(headers, c"setObject:forKey:", string(value) => Id, string(name) => Id; ());
    }
    let request = send!(task, c"request"; Id);
    let address = send!(request, c"URL"; Id);
    let response = send!(class(c"NSHTTPURLResponse"), c"alloc"; Id);
    let response = send!(
        response, c"initWithURL:statusCode:HTTPVersion:headerFields:",
        address => Id, 200 => isize, string("HTTP/1.1") => Id, headers => Id; Id
    );
    let data = send!(
        class(c"NSData"), c"dataWithBytes:length:",
        page.as_ptr() => *const u8, page.len() => usize; Id
    );
    send!(task, c"didReceiveResponse:", response => Id; ());
    send!(task, c"didReceiveData:", data => Id; ());
    send!(task, c"didFinish"; ());
    send!(response, c"release"; ());
}

unsafe extern "C" fn stop(_: Id, _: Sel, _: Id, _: Id) {}

/// The one object that is the web views' delegates and the app's scheme.
fn delegate() -> Id {
    static DELEGATE: OnceLock<usize> = OnceLock::new();
    *DELEGATE.get_or_init(|| {
        let methods: [(&CStr, *const c_void, &CStr); 4] = [
            (
                c"webView:decidePolicyForNavigationAction:decisionHandler:",
                decide as *const c_void,
                c"v@:@@@?",
            ),
            (
                c"webView:runOpenPanelWithParameters:initiatedByFrame:completionHandler:",
                choose as *const c_void,
                c"v@:@@@@?",
            ),
            (
                c"webView:startURLSchemeTask:",
                serve as *const c_void,
                c"v@:@@",
            ),
            (
                c"webView:stopURLSchemeTask:",
                stop as *const c_void,
                c"v@:@@",
            ),
        ];
        // SAFETY: a new class, registered once, its methods of the signatures they say.
        let class = unsafe {
            let class = objc_allocateClassPair(class(c"NSObject"), c"HivePicker".as_ptr(), 0);
            for (name, method, types) in methods {
                let name = sel_registerName(name.as_ptr());
                assert!(class_addMethod(class, name, method, types.as_ptr()));
            }
            objc_registerClassPair(class);
            class
        };
        send!(class, c"new"; Id) as usize
    }) as Id
}

#[repr(C)]
struct Descriptor {
    reserved: c_ulong,
    size: c_ulong,
    signature: *const c_char,
}

// SAFETY: read-only, and its signature points to a static string.
unsafe impl Sync for Descriptor {}

/// What a script answered and when: its text, or the error's code.
type Answer = RefCell<Option<(Instant, Result<String, isize>)>>;

/// `evaluateJavaScript:…completionHandler:`'s block, copied by WebKit byte for byte and called
/// once.
#[repr(C)]
struct Completion {
    isa: *const c_void,
    flags: c_int,
    reserved: c_int,
    invoke: unsafe extern "C" fn(*const Completion, Id, Id),
    descriptor: &'static Descriptor,
    answer: *const Answer,
}

static COMPLETION: Descriptor = Descriptor {
    reserved: 0,
    size: size_of::<Completion>() as c_ulong,
    signature: c"v24@?0@8@16".as_ptr(),
};

unsafe extern "C" fn completed(block: *const Completion, result: Id, error: Id) {
    let at = Instant::now();
    // SAFETY: the reference `View::evaluate` gave this block, whose one call this is.
    let answer = unsafe { Rc::from_raw((*block).answer) };
    let given = if error.is_null() {
        Ok(text(result))
    } else {
        Err(send!(error, c"code"; isize))
    };
    *answer.borrow_mut() = Some((at, given));
}

/// The world a script runs in.
#[derive(Clone, Copy)]
pub enum World {
    Hive,
    Page,
}

/// Which message asks: WebKit's public one, which gives the script a user gesture, or its
/// private twin that can leave the gesture out.
#[derive(Clone, Copy)]
pub enum Gesture {
    Forced,
    None,
}

/// A frame to ask; `MAIN` is the app's page.
pub type Frame = Id;
pub const MAIN: Frame = null_mut();

#[repr(C)]
#[derive(Clone, Copy)]
struct Rect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

pub struct View {
    webview: Id,
    window: Id,
}

impl View {
    /// A web view at the app's page, whose preview is at `address`.
    pub fn open(address: &str) -> Self {
        address.clone_into(&mut PREVIEW.lock().unwrap_or_else(PoisonError::into_inner));
        FRAMES
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
        CHOOSERS.store(0, SeqCst);
        let size = Rect {
            x: 0.0,
            y: 0.0,
            width: 800.0,
            height: 600.0,
        };
        let configuration = send!(class(c"WKWebViewConfiguration"), c"new"; Id);
        let store = send!(class(c"WKWebsiteDataStore"), c"nonPersistentDataStore"; Id);
        send!(configuration, c"setWebsiteDataStore:", store => Id; ());
        send!(
            configuration, c"setURLSchemeHandler:forURLScheme:",
            delegate() => Id, string("tauri") => Id; ()
        );
        let webview = send!(class(c"WKWebView"), c"alloc"; Id);
        let webview = send!(
            webview, c"initWithFrame:configuration:",
            size => Rect, configuration => Id; Id
        );
        assert!(!webview.is_null());
        send!(configuration, c"release"; ());
        send!(webview, c"setNavigationDelegate:", delegate() => Id; ());
        send!(webview, c"setUIDelegate:", delegate() => Id; ());
        let check = |main: bool, current: &str, source: &str, to: &str| {
            hive_lib::frame_navigation(main, current, source, to, None)
        };
        let preview = |source: &str, to: &str| {
            let picker = PICKER
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            picker.is_some_and(|picker| picker.framed(source, to, None))
        };
        // SAFETY: a `WKWebView`, on the main thread.
        assert!(unsafe { hive_lib::macos::guard_frames(webview, check, preview) });
        let window = if windowed() {
            show(webview, size)
        } else {
            null_mut()
        };
        let request = send!(
            class(c"NSURLRequest"), c"requestWithURL:",
            url("tauri://localhost/index.html") => Id; Id
        );
        send!(webview, c"loadRequest:", request => Id; Id);
        Self { webview, window }
    }

    /// The frame infos kept so far, the oldest first.
    pub fn frames(&self) -> Vec<Frame> {
        let frames = FRAMES.lock().unwrap_or_else(PoisonError::into_inner);
        frames.iter().map(|&frame| frame as Frame).collect()
    }

    pub fn choosers(&self) -> usize {
        CHOOSERS.load(SeqCst)
    }

    /// Whether this WebKit can ask without a gesture ([`Gesture::None`]).
    pub fn asks_without_gesture(&self) -> bool {
        self.responds(
            c"_evaluateJavaScript:withSourceURL:inFrame:inContentWorld:withUserGesture:completionHandler:",
        )
    }

    fn responds(&self, name: &CStr) -> bool {
        // SAFETY: a C string.
        let name = unsafe { sel_registerName(name.as_ptr()) };
        send!(self.webview, c"respondsToSelector:", name => Sel; Bool) != 0
    }

    /// Makes WebKit leave the gesture behind after a script, as it did before macOS 14 (its own
    /// switch, private); false when this WebKit has none.
    pub fn leave_the_gesture(&self) -> bool {
        let known = self.responds(c"_setDontResetTransientActivationAfterRunJavaScript:");
        if known {
            send!(
                self.webview, c"_setDontResetTransientActivationAfterRunJavaScript:",
                1 => Bool; ()
            );
        }
        known
    }

    /// Runs `script` in `frame` and waits for its answer: the text, or the error's code; and
    /// how long the trip there and back took.
    pub fn evaluate(
        &self,
        frame: Frame,
        world: World,
        gesture: Gesture,
        script: &str,
    ) -> (Result<String, isize>, Duration) {
        let worlds = class(c"WKContentWorld");
        let world = match world {
            World::Hive => send!(worlds, c"worldWithName:", string("hive") => Id; Id),
            World::Page => send!(worlds, c"pageWorld"; Id),
        };
        let answer = Rc::new(Answer::default());
        let block = Completion {
            isa: (&raw const _NSConcreteStackBlock).cast(),
            // `BLOCK_HAS_SIGNATURE`.
            flags: 1 << 30,
            reserved: 0,
            invoke: completed,
            descriptor: &COMPLETION,
            answer: Rc::into_raw(answer.clone()),
        };
        let script = string(script);
        let start = Instant::now();
        match gesture {
            Gesture::Forced => send!(
                self.webview, c"evaluateJavaScript:inFrame:inContentWorld:completionHandler:",
                script => Id, frame => Id, world => Id, &raw const block => *const Completion; ()
            ),
            Gesture::None => send!(
                self.webview,
                c"_evaluateJavaScript:withSourceURL:inFrame:inContentWorld:withUserGesture:completionHandler:",
                script => Id, null_mut() => Id, frame => Id, world => Id, 0 => Bool,
                &raw const block => *const Completion; ()
            ),
        }
        let (at, given) = until("a script's answer", || answer.borrow_mut().take());
        (given, at - start)
    }

    /// Asks as the app does, its own code from the UI's question to its answer: `ask` about the
    /// preview of `port`, off the main thread, the page asked on it (`main.rs`'s part).
    pub fn pick(&self, desk: &Desk, port: u16, ask: Ask) -> Value {
        let picker = Arc::clone(&desk.picker);
        let (answered, answer) = mpsc::channel();
        std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_time()
                .build();
            let answer = runtime.map(|runtime| runtime.block_on(picker.answer(port, ask)));
            let _ = answered.send(answer);
        });
        let answer = until("the app's answer", || {
            for (world, script, done) in desk.asked.try_iter() {
                // SAFETY: the web view, on the main thread.
                unsafe {
                    hive_lib::macos::ask_preview(self.webview, desk.means, world, &script, done);
                }
            }
            answer.try_recv().ok()
        });
        answer.unwrap_or_else(|error| panic!("{error}"))
    }

    /// Ends the test: nothing was shown (unless the human asked for a window).
    pub fn close(self) {
        if self.window.is_null() {
            assert!(
                send!(self.webview, c"window"; Id).is_null(),
                "the web view is in a window"
            );
            // AppKit may keep a window object of its own (`TUINSWindow`, for text input).
            let windows = send!(application(), c"windows"; Id);
            for index in 0..send!(windows, c"count"; usize) {
                let window = send!(windows, c"objectAtIndex:", index => usize; Id);
                let name = text(send!(window, c"className"; Id));
                assert_eq!(send!(window, c"isVisible"; Bool), 0, "{name} is shown");
            }
            assert_eq!(
                send!(application(), c"isActive"; Bool),
                0,
                "the focus was taken"
            );
        }
        send!(self.window, c"orderOut:", null_mut() => Id; ());
        send!(self.window, c"setContentView:", null_mut() => Id; ());
        send!(self.webview, c"release"; ());
    }
}

/// A question on its way to the main thread.
type Asked = (hive_lib::picker::World, String, Reply);

/// The app's picker over a web view of the test's.
pub struct Desk {
    picker: Arc<Picker>,
    asked: mpsc::Receiver<Asked>,
    means: Means,
}

struct ToMain(mpsc::Sender<Asked>);

impl Preview for ToMain {
    fn run(&self, world: hive_lib::picker::World, script: String, done: Reply) {
        let _ = self.0.send((world, script, done));
    }
}

impl Desk {
    /// The one the next view's frames are kept for, asking by `means`.
    pub fn new(means: Means) -> Self {
        let (tx, asked) = mpsc::channel();
        let picker = Arc::new(Picker::new(means, ToMain(tx)));
        let kept = Some(Arc::clone(&picker));
        *PICKER.lock().unwrap_or_else(PoisonError::into_inner) = kept;
        Self {
            picker,
            asked,
            means,
        }
    }
}

/// Puts `webview` in a window in front: only for the human ([`windowed`]).
fn show(webview: Id, size: Rect) -> Id {
    let window = send!(class(c"NSWindow"), c"alloc"; Id);
    let window = send!(
        window, c"initWithContentRect:styleMask:backing:defer:",
        Rect { x: 200.0, y: 200.0, ..size } => Rect, 1 => usize, 2 => usize, 0 => Bool; Id
    );
    send!(window, c"setReleasedWhenClosed:", 0 => Bool; ());
    send!(window, c"setContentView:", webview => Id; ());
    send!(window, c"makeKeyAndOrderFront:", null_mut() => Id; ());
    send!(application(), c"activateIgnoringOtherApps:", 1 => Bool; ());
    window
}
