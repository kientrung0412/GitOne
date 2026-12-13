//! The main window: state, data loading, git operations and window chrome.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::Result;
use gpui::{
    actions, anchored, deferred, div, prelude::*, px, AnyElement, App, ClipboardItem, Context,
    Entity, FocusHandle, Focusable, KeyBinding, MouseButton, MouseDownEvent, PathPromptOptions,
    Pixels, Point, Subscription, UniformListScrollHandle, Window,
};

use crate::conflict::ConflictDoc;
use crate::diff::{self, FileDiff};
use crate::git::{
    self, Branches, ChangedFile, CommitInfo, FileStatus, LogFilter, OpState, Repo, ShelfEntry,
    StashEntry,
};
use crate::graph::{self, GraphRow};
use crate::text_input::{InputEvent, TextInput};
use crate::theme;
use crate::ui::{self, Btn};
use crate::views::checkout::CheckoutKind;

actions!(
    gitone,
    [
        Refresh,
        Fetch,
        CloseOverlay,
        OpenRepository,
        TabLog,
        TabCommit,
        TabStash,
        TabRebase,
        TabMerge,
        TabConflicts,
        TabBranches,
        TabSettings,
        SelectPrev,
        SelectNext,
        ExtendPrev,
        ExtendNext,
        SelectAllRows,
        Quit,
        ToggleTerminal,
        Pull,
        Push,
        NewBranch,
        BranchPopup,
        StashChanges,
        RollbackSelected,
        FocusFilter,
        ShowShortcuts,
        CheckSyntax,
        ShowDiff,
        DropSelected,
        CopySelected,
        SquashSelected,
        OpenSelected,
        FirstRow,
        LastRow,
        ToggleCheck,
    ]
);

/// Every keyboard shortcut: (keys as shown, what it does, where it works).
/// Shown by F1 and kept in step with `bind_keys`.
pub const SHORTCUTS: &[(&str, &str, &str)] = &[
    (
        "Ctrl+1 … Ctrl+8",
        "Log, Commit, Stash, Rebase, Merge, Conflicts, Branches, Settings",
        "Anywhere",
    ),
    ("Ctrl+K", "Commit screen, cursor in the message", "Anywhere"),
    ("Ctrl+Shift+K", "Push", "Anywhere"),
    ("Ctrl+T", "Pull (update the current branch)", "Anywhere"),
    ("Ctrl+Shift+F", "Fetch all remotes", "Anywhere"),
    ("F5 / Ctrl+R", "Refresh", "Anywhere"),
    ("Ctrl+B", "Branch popup", "Anywhere"),
    ("Ctrl+Shift+N", "New branch", "Anywhere"),
    ("Ctrl+Alt+S", "Stash local changes", "Anywhere"),
    (
        "Ctrl+F",
        "Search commits / filter files / filter branches",
        "Anywhere",
    ),
    ("Ctrl+`", "Show or hide the terminal", "Anywhere"),
    (
        "Ctrl+Alt+C",
        "Check the syntax of the changed files",
        "Anywhere",
    ),
    ("Ctrl+O", "Open repository", "Anywhere"),
    ("F1 / Ctrl+/", "This list", "Anywhere"),
    (
        "Esc",
        "Close menu or dialog; clear a multi-selection",
        "Anywhere",
    ),
    ("↑ ↓ / J K", "Previous / next commit", "Log"),
    ("Home / End", "First / last commit", "Log"),
    ("Shift+↑ ↓, Shift+click", "Select a range of commits", "Log"),
    (
        "Ctrl+click",
        "Add or remove a commit from the selection",
        "Log",
    ),
    ("Ctrl+A", "Select all loaded commits", "Log"),
    ("Enter / Ctrl+D", "Show the commit's diff", "Log"),
    ("Ctrl+Shift+C", "Copy revision numbers", "Log"),
    ("Ctrl+Shift+S", "Squash the selected commits", "Log"),
    ("Delete", "Drop the selected commits", "Log"),
    ("↑ ↓", "Previous / next file", "Commit"),
    ("Space", "Check or uncheck the file", "Commit"),
    (
        "Enter / Ctrl+D",
        "Open the file's diff in a window",
        "Commit",
    ),
    (
        "Delete / Ctrl+Alt+Z",
        "Rollback the checked files",
        "Commit",
    ),
    ("Ctrl+Enter", "Commit", "Commit message"),
    (
        "Tab / Ctrl+Space",
        "Insert / show completions",
        "Commit message",
    ),
    (
        "Ctrl+F, F3, Shift+F3",
        "Find in the diff, next / previous match",
        "Diff",
    ),
    (
        "Double-click",
        "Edit a line (Enter saves, Esc cancels)",
        "Diff",
    ),
    ("Ctrl+Shift+C / V", "Copy / paste", "Terminal"),
];

pub fn bind_keys(cx: &mut App) {
    let ctx = Some("Workspace");
    cx.bind_keys([
        KeyBinding::new("f5", Refresh, ctx),
        KeyBinding::new("ctrl-r", Refresh, ctx),
        KeyBinding::new("ctrl-shift-f", Fetch, ctx),
        KeyBinding::new("escape", CloseOverlay, ctx),
        KeyBinding::new("ctrl-o", OpenRepository, ctx),
        KeyBinding::new("ctrl-1", TabLog, ctx),
        KeyBinding::new("ctrl-2", TabCommit, ctx),
        KeyBinding::new("ctrl-3", TabStash, ctx),
        KeyBinding::new("ctrl-4", TabRebase, ctx),
        KeyBinding::new("ctrl-5", TabMerge, ctx),
        KeyBinding::new("ctrl-6", TabConflicts, ctx),
        KeyBinding::new("ctrl-7", TabBranches, ctx),
        KeyBinding::new("ctrl-8", TabSettings, ctx),
        KeyBinding::new("ctrl-,", TabSettings, ctx),
        KeyBinding::new("ctrl-q", Quit, ctx),
        KeyBinding::new("ctrl-`", ToggleTerminal, ctx),
        KeyBinding::new("ctrl-shift-`", ToggleTerminal, ctx),
        KeyBinding::new("ctrl-k", TabCommit, ctx),
        KeyBinding::new("ctrl-shift-k", Push, ctx),
        KeyBinding::new("ctrl-t", Pull, ctx),
        KeyBinding::new("ctrl-b", BranchPopup, ctx),
        KeyBinding::new("ctrl-shift-n", NewBranch, ctx),
        KeyBinding::new("ctrl-alt-s", StashChanges, ctx),
        KeyBinding::new("ctrl-alt-z", RollbackSelected, ctx),
        KeyBinding::new("ctrl-f", FocusFilter, ctx),
        KeyBinding::new("f1", ShowShortcuts, ctx),
        KeyBinding::new("ctrl-/", ShowShortcuts, ctx),
        KeyBinding::new("ctrl-alt-c", CheckSyntax, ctx),
        KeyBinding::new("enter", OpenSelected, Some("List")),
        KeyBinding::new("ctrl-d", ShowDiff, Some("List")),
        KeyBinding::new("delete", DropSelected, Some("List")),
        KeyBinding::new("ctrl-shift-c", CopySelected, Some("List")),
        KeyBinding::new("ctrl-shift-s", SquashSelected, Some("List")),
        KeyBinding::new("home", FirstRow, Some("List")),
        KeyBinding::new("end", LastRow, Some("List")),
        KeyBinding::new("space", ToggleCheck, Some("List")),
        KeyBinding::new("up", SelectPrev, Some("List")),
        KeyBinding::new("down", SelectNext, Some("List")),
        KeyBinding::new("k", SelectPrev, Some("List")),
        KeyBinding::new("j", SelectNext, Some("List")),
        KeyBinding::new("shift-up", ExtendPrev, Some("List")),
        KeyBinding::new("shift-down", ExtendNext, Some("List")),
        KeyBinding::new("ctrl-a", SelectAllRows, Some("List")),
    ]);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Log,
    Commit,
    Stash,
    Rebase,
    Merge,
    Conflicts,
    Branches,
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RebaseAction {
    Pick,
    Reword,
    Edit,
    Squash,
    Fixup,
    Drop,
}

impl RebaseAction {
    pub const ALL: [RebaseAction; 6] = [
        RebaseAction::Pick,
        RebaseAction::Reword,
        RebaseAction::Edit,
        RebaseAction::Squash,
        RebaseAction::Fixup,
        RebaseAction::Drop,
    ];

    pub fn name(self) -> &'static str {
        match self {
            RebaseAction::Pick => "pick",
            RebaseAction::Reword => "reword",
            RebaseAction::Edit => "edit",
            RebaseAction::Squash => "squash",
            RebaseAction::Fixup => "fixup",
            RebaseAction::Drop => "drop",
        }
    }

    pub fn color(self) -> gpui::Hsla {
        match self {
            RebaseAction::Pick => theme::text(),
            RebaseAction::Reword => theme::blue(),
            RebaseAction::Edit => theme::yellow(),
            RebaseAction::Squash => theme::purple(),
            RebaseAction::Fixup => theme::purple_light(),
            RebaseAction::Drop => theme::red_light(),
        }
    }
}

pub struct RebaseRow {
    pub action: RebaseAction,
    pub commit: CommitInfo,
    pub message: Entity<TextInput>,
}

pub struct RebasePlan {
    pub onto: String,
    pub onto_hash: String,
    pub base: String,
    pub rows: Vec<RebaseRow>,
    pub selected: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StashMode {
    Stashes,
    Shelf,
}

#[derive(Clone, Default)]
pub struct MergeOpts {
    pub no_ff: bool,
    pub ff_only: bool,
    pub squash: bool,
    pub no_commit: bool,
    pub no_verify: bool,
}

#[derive(Clone, Default)]
pub struct MergePreview {
    pub branch: String,
    pub commits: Vec<(String, String)>,
    pub total: usize,
    pub can_ff: bool,
    pub up_to_date: bool,
    pub overlap: Vec<String>,
}

#[derive(Clone)]
pub struct CommitDetail {
    pub hash: String,
    pub message: String,
    pub files: Vec<ChangedFile>,
    /// `None` while `git branch --contains` still runs (slow on huge histories).
    pub branches: Option<Vec<String>>,
}

/// Everything read from the repository in one background pass.
#[derive(Default)]
pub struct Snapshot {
    /// Untracked files are listed by folder (big repository or by choice).
    pub untracked_grouped: bool,
    pub head_branch: Option<String>,
    pub head_hash: Option<String>,
    pub branches: Branches,
    pub commits: Vec<CommitInfo>,
    pub graph: Vec<GraphRow>,
    pub status: Vec<ChangedFile>,
    pub stashes: Vec<StashEntry>,
    pub shelves: Vec<ShelfEntry>,
    pub op: Option<OpState>,
    pub conflicts: Vec<String>,
    pub merge_source: Option<String>,
    pub rebase_onto: Option<String>,
    pub rebase_head: Option<String>,
    pub recent: Vec<String>,
    pub authors: Vec<String>,
    pub ahead: u32,
    pub behind: u32,
    pub upstream: Option<String>,
    pub default_branch: Option<String>,
    pub error: Option<String>,
}

impl Snapshot {
    pub fn op(&self) -> OpState {
        self.op.unwrap_or(OpState::None)
    }

    pub fn current(&self) -> String {
        self.head_branch.clone().unwrap_or_else(|| {
            self.head_hash
                .as_ref()
                .map(|h| format!("detached {}", &h[..h.len().min(7)]))
                .unwrap_or_else(|| "no commits".into())
        })
    }
}

/// Commits read per batch: the first screenful appears at once, more follow on scroll.
pub const LOG_FIRST_BATCH: usize = 1500;
pub const LOG_BATCH: usize = 5000;

/// The running `git log` plus the graph state for the rows read so far.
pub struct LogFeed {
    pub stream: git::LogStream,
    pub graph: graph::GraphBuilder,
}

/// The first page of a freshly started log.
pub struct LogPage {
    pub key: String,
    pub feed: Option<Arc<Mutex<LogFeed>>>,
    pub commits: Vec<CommitInfo>,
    pub graph: Vec<GraphRow>,
    pub more: bool,
    pub authors: Vec<String>,
}

fn start_log(repo: &Repo, filter: &LogFilter, key: String) -> Result<LogPage> {
    let filtered = filter.author.is_some() || filter.since.is_some() || filter.path.is_some();
    // `--date-order` walks the whole history before printing anything (about a second
    // per few hundred thousand commits, even with a commit-graph); on big repositories
    // stream in git's default order instead.
    let ordered = repo.object_count() < 300_000;
    let mut stream = repo.log_stream(filter, ordered)?;
    let commits = stream.next_batch(LOG_FIRST_BATCH);
    let mut builder = graph::GraphBuilder::new(filtered);
    let more = !stream.done;
    let graph = builder.push(&commits, more);
    let feed = more.then(|| {
        Arc::new(Mutex::new(LogFeed {
            stream,
            graph: builder,
        }))
    });
    Ok(LogPage {
        key,
        feed,
        commits,
        graph,
        more,
        authors: repo.authors(),
    })
}

/// Read repository state. The log is only restarted when refs, HEAD or the filter
/// changed (`log_key`), so refreshing after focus changes stays cheap on huge histories.
fn load_snapshot(
    repo: &Repo,
    filter: &LogFilter,
    log_key: &str,
    force_log: bool,
    view: UntrackedView,
    expanded: Vec<String>,
    may_write_index: bool,
) -> (Snapshot, Option<LogPage>) {
    let mut s = Snapshot::default();
    repo.repair_fsmonitor_hook();
    s.head_branch = repo.head_branch();
    s.head_hash = repo.head_hash();
    match repo.branches() {
        Ok(b) => s.branches = b,
        Err(e) => s.error = Some(e.to_string()),
    }
    let key = format!("{:?}|{}|{:?}", s.head_hash, s.branches.signature, filter);
    let page = if force_log || key != log_key {
        match start_log(repo, filter, key) {
            Ok(p) => Some(p),
            Err(e) => {
                s.error = Some(e.to_string());
                None
            }
        }
    } else {
        None
    };
    let group_untracked = match view {
        UntrackedView::Files => false,
        UntrackedView::Folders => true,
        UntrackedView::Auto => repo.index_size() > BIG_INDEX,
    };
    s.untracked_grouped = group_untracked;
    s.status = repo
        .status_with(&git::StatusOpts {
            group_untracked,
            expanded,
            write_index: may_write_index && repo.index_speedups(),
        })
        .unwrap_or_default();
    let mut stashes = repo.stashes();
    for st in stashes.iter_mut().take(10) {
        st.files = repo.stash_files(&st.reference).len();
    }
    s.stashes = stashes;
    s.shelves = repo.shelves();
    let op = repo.op_state();
    s.op = Some(op);
    s.conflicts = repo.conflicted_files();
    if op == OpState::Merging {
        s.merge_source = repo.merge_source();
    }
    if op == OpState::Rebasing {
        s.rebase_onto = repo.rebase_onto();
        s.rebase_head = repo.rebase_head_name();
    }
    s.recent = repo.recent_branches(3);
    if let Some(b) = s.branches.local.iter().find(|b| b.is_head) {
        s.ahead = b.ahead;
        s.behind = b.behind;
        s.upstream = b.upstream.clone();
    }
    s.default_branch = repo.default_branch(&s.branches);
    (s, page)
}

#[derive(Clone)]
pub enum Act {
    // commits
    CopyHash(String),
    CheckoutRevision(String),
    NewBranchAt(String),
    NewTagAt(String),
    CherryPick(String),
    Revert(String),
    EditMessage(String),
    RebaseFrom(String),
    ResetTo(String, &'static str),
    ShowCommitDiff(String, Option<String>),
    // several commits (newest first)
    CopyHashes(Vec<String>),
    CherryPickMany(Vec<String>),
    RevertMany(Vec<String>),
    SquashCommits(Vec<String>),
    DropCommits(Vec<String>),
    // branches
    Checkout(String),
    CheckoutRemote(String),
    NewBranchFrom(String),
    CheckoutAndRebase(String),
    Compare(String),
    DiffWithWorking(String),
    RebaseCurrentOnto(String),
    MergeIntoCurrent(String),
    PushBranch(String),
    RenameBranch(String),
    DeleteBranch(String),
    DeleteRemoteBranch(String),
    DeleteTag(String),
    PushTag(String),
    PromptNewBranch,
    PromptCheckoutRevision,
    // log filters
    SetLogBranch(Option<String>),
    SetLogAuthor(Option<String>),
    SetLogSince(Option<String>, &'static str),
    PromptPathFilter,
    ClearPathFilter,
    // repository
    OpenRepoPicker,
    OpenRepo(PathBuf),
    // rebase / merge
    SetRebaseAction(usize, RebaseAction),
    SetRebaseOnto(String),
    SetMergeBranch(String),
    // working tree
    DiscardFiles(Vec<String>),
    ExpandUntracked(String),
    CollapseUntracked(String),
    PromptStash,
    PromptShelve,
    // settings
    SetUiFont(String),
    SetConfig(String, Option<String>),
}

#[derive(Clone)]
pub struct MenuItem {
    pub label: String,
    pub act: Option<Act>,
    pub danger: bool,
    pub separator: bool,
    pub hint: Option<String>,
    pub checked: bool,
}

impl MenuItem {
    pub fn new(label: impl Into<String>, act: Act) -> Self {
        MenuItem {
            label: label.into(),
            act: Some(act),
            danger: false,
            separator: false,
            hint: None,
            checked: false,
        }
    }
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
    pub fn checked(mut self, c: bool) -> Self {
        self.checked = c;
        self
    }
    pub fn hint(mut self, h: impl Into<String>) -> Self {
        self.hint = Some(h.into());
        self
    }
    pub fn sep() -> Self {
        MenuItem {
            label: String::new(),
            act: None,
            danger: false,
            separator: true,
            hint: None,
            checked: false,
        }
    }
    pub fn header(label: impl Into<String>) -> Self {
        MenuItem {
            label: label.into(),
            act: None,
            danger: false,
            separator: false,
            hint: None,
            checked: false,
        }
    }
}

pub struct Menu {
    pub position: Point<Pixels>,
    pub items: Vec<MenuItem>,
    pub min_width: f32,
}

#[derive(Clone)]
pub enum InputPurpose {
    NewBranch { from: String },
    RenameBranch { old: String },
    CheckoutRevision,
    EditMessage { hash: String },
    StashBranch { reference: String },
    NewTag { at: String },
    PathFilter,
    Stash,
    Shelve { files: Vec<ChangedFile> },
    ConfigValue { key: String },
    NewConfig,
    RemoteUrl { name: String },
    AddRemote,
}

#[derive(Clone)]
pub enum ConfirmPurpose {
    DeleteBranch(String, bool),
    DeleteRemoteBranch(String),
    DeleteTag(String),
    DropStash(String),
    DeleteShelf(usize),
    Discard(Vec<String>),
    Reset(String, &'static str),
    DropCommits(Vec<String>),
    AbortOp,
    RemoveRemote(String),
    UnsetConfig(String),
    Checkout(crate::views::checkout::CheckoutKind),
}

pub enum Modal {
    Input {
        title: String,
        message: Option<String>,
        input: Entity<TextInput>,
        confirm: String,
        purpose: InputPurpose,
        flags: Vec<(String, bool)>,
    },
    Confirm {
        title: String,
        message: String,
        confirm: String,
        danger: bool,
        purpose: ConfirmPurpose,
    },
    Shortcuts,
    /// A checkout git refused because local files are in the way.
    SmartCheckout {
        kind: crate::views::checkout::CheckoutKind,
        blocked: crate::views::checkout::Blocked,
    },
    /// Syntax check results; `commit` is set when they hold up a commit (and push).
    Syntax {
        files: Vec<(String, Vec<crate::syntax_check::Issue>)>,
        checked: usize,
        hidden: usize,
        commit: Option<bool>,
    },
    Diff {
        title: String,
        files: Vec<ChangedFile>,
        selected: usize,
        from: String,
        to: Option<String>,
        diff: Option<FileDiff>,
        unified: bool,
    },
}

pub struct Toast {
    pub message: String,
    pub error: bool,
    pub id: usize,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Settings {
    pub recent: Vec<PathBuf>,
    #[serde(default)]
    pub ui_font: Option<String>,
    #[serde(default)]
    pub layout: Layout,
    /// Changed files as a flat list instead of a directory tree.
    #[serde(default)]
    pub commit_flat: bool,
    /// Branches as a flat list instead of grouped by prefix / task.
    #[serde(default)]
    pub branches_flat: bool,
    /// Commit without checking the syntax of the files first.
    #[serde(default)]
    pub skip_syntax_check: bool,
    /// How untracked files are listed.
    #[serde(default)]
    pub untracked_view: UntrackedView,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum UntrackedView {
    /// Folders on big repositories (index over `BIG_INDEX` bytes), files otherwise.
    #[default]
    Auto,
    Files,
    Folders,
}

/// Seconds between refreshes that may update the index (see `StatusOpts::write_index`).
const INDEX_WRITE_EVERY: u64 = 20;

/// An index this large means hundreds of thousands of tracked files.
pub const BIG_INDEX: u64 = 16 << 20;

/// Sizes of resizable panels, remembered between sessions.
#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Layout {
    pub commit_list_w: f32,
    pub commit_msg_h: f32,
    pub log_sidebar_w: f32,
    pub log_detail_w: f32,
    pub terminal_h: f32,
}

impl Default for Layout {
    fn default() -> Self {
        Layout {
            commit_list_w: 320.,
            commit_msg_h: 118.,
            log_sidebar_w: 220.,
            log_detail_w: 320.,
            terminal_h: 280.,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Split {
    CommitList,
    CommitMsg,
    LogSidebar,
    LogDetail,
    Terminal,
}

impl Settings {
    fn path() -> PathBuf {
        git::config_dir().join("settings.json")
    }
    pub fn load() -> Settings {
        std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }
    pub fn save(&self) {
        let p = Self::path();
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(p, s);
        }
    }
}

pub struct Workspace {
    pub focus: FocusHandle,
    pub repo: Option<Repo>,
    pub snap: Snapshot,
    pub loading: bool,
    load_generation: usize,
    pub tab: Tab,
    pub settings: Settings,

    // log
    pub log_filter: LogFilter,
    pub log_since_label: &'static str,
    pub search: Entity<TextInput>,
    pub log_rows: Vec<usize>,
    pub log_key: String,
    pub log_feed: Option<Arc<Mutex<LogFeed>>>,
    pub log_more: bool,
    pub log_fetching: bool,
    pub detail_generation: u64,
    pub log_sel: Option<String>,
    /// Commits selected together with Ctrl/Shift (always includes `log_sel`).
    pub log_selected: HashSet<String>,
    /// Where a Shift range starts.
    pub log_anchor: Option<String>,
    pub log_detail: Option<CommitDetail>,
    pub log_scroll: UniformListScrollHandle,
    pub collapsed: HashSet<&'static str>,
    /// Open state of folders in the changed-files tree.
    pub commit_tree_open: HashMap<String, bool>,
    pub commit_filter: Entity<TextInput>,
    pub commit_rows: Vec<crate::views::commit::CommitRow>,
    /// Open state of branch groups (Branches page, sidebar, popup).
    pub branch_tree_open: HashMap<String, bool>,

    // commit
    pub commit_checked: HashSet<String>,
    pub known_paths: HashSet<String>,
    /// Syntax check results of changed files, by path.
    pub syntax: HashMap<String, crate::views::syntax::SyntaxEntry>,
    pub syntax_gen: usize,
    pub syntax_running: bool,
    /// Grouped untracked folders the user opened to list their files.
    pub untracked_expanded: HashSet<String>,
    /// Text and fraction of the running git command's progress.
    pub busy_progress: Option<(String, Option<f32>)>,
    last_index_write: Option<std::time::Instant>,
    pub commit_file: Option<String>,
    pub commit_pane: Entity<crate::views::diff_pane::DiffPane>,
    /// Splitter being dragged: (which, mouse start, value at start).
    pub dragging: Option<(Split, f32, f32)>,
    pub diff_unified: bool,
    pub ignore_ws: bool,
    pub commit_msg: Entity<TextInput>,
    pub amend: bool,
    pub saved_msg: Option<String>,

    // stash / shelf
    pub stash_mode: StashMode,
    pub stash_sel: usize,
    pub stash_files: Vec<ChangedFile>,
    pub stash_file_sel: usize,
    pub stash_diff: Option<FileDiff>,
    pub shelf_patches: Vec<(String, String, char)>,
    pub reinstate_index: bool,

    // rebase
    pub rebase: Option<RebasePlan>,

    // merge
    pub merge_branch: Option<String>,
    pub merge_opts: MergeOpts,
    pub merge_msg: Entity<TextInput>,
    pub merge_preview: Option<MergePreview>,
    pub merge_msg_auto: bool,

    // conflicts
    pub conflict_sel: Option<String>,
    pub conflict_doc: Option<ConflictDoc>,

    // branches
    pub branch_popup: bool,
    pub branch_search: Entity<TextInput>,
    pub branch_page_search: Entity<TextInput>,
    pub branch_sub: Option<(String, bool, Point<Pixels>)>,

    // settings
    pub git_cfg: Option<crate::views::settings::GitConfigState>,

    // overlays
    pub menu: Option<Menu>,
    pub modal: Option<Modal>,
    pub toast: Option<Toast>,
    toast_counter: usize,
    pub busy: Option<String>,
    /// When the running action started (for the elapsed time).
    pub busy_since: Option<Instant>,
    pub last_fetch: Option<String>,
    _subs: Vec<Subscription>,
    modal_sub: Option<Subscription>,

    // terminal
    pub terminal: Option<Entity<crate::views::terminal::TerminalView>>,
    pub terminal_open: bool,
    terminal_sub: Option<Subscription>,
}

impl Focusable for Workspace {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Workspace {
    pub fn new(path: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| TextInput::new(cx, "Text or hash", false).small());
        let commit_msg = cx.new(|cx| TextInput::new(cx, "Commit message", true).mono().rows(5));
        let merge_msg = cx.new(|cx| {
            TextInput::new(cx, "Merge commit message", true)
                .mono()
                .rows(4)
        });
        let branch_search = cx.new(|cx| TextInput::new(cx, "Search branches and actions", false));
        let branch_page_search = cx.new(|cx| TextInput::new(cx, "Filter branches", false).small());
        let commit_filter = cx.new(|cx| TextInput::new(cx, "Filter files", false).small());

        let mut subs = Vec::new();
        let commit_pane = cx.new(|cx| crate::views::diff_pane::DiffPane::new(true, cx));
        subs.push(cx.subscribe(
            &commit_pane,
            |this: &mut Self, _, ev: &crate::views::diff_pane::DiffPaneEvent, cx| {
                this.on_pane_event(ev, cx)
            },
        ));
        subs.push(cx.subscribe_in(
            &search,
            window,
            |this: &mut Self, _, ev: &InputEvent, _w, cx| {
                if let InputEvent::Changed = ev {
                    this.apply_search(cx);
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &commit_msg,
            window,
            |this: &mut Self, _, ev: &InputEvent, window, cx| {
                if let InputEvent::Submit = ev {
                    this.do_commit(false, window, cx);
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &merge_msg,
            window,
            |this: &mut Self, _, ev: &InputEvent, _w, _cx| {
                if let InputEvent::Changed = ev {
                    this.merge_msg_auto = false;
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &branch_search,
            window,
            |this: &mut Self, _, ev: &InputEvent, window, cx| {
                match ev {
                    InputEvent::Changed => {
                        this.branch_sub = None;
                        cx.notify();
                    }
                    InputEvent::Cancel => this.close_overlays(window, cx),
                    InputEvent::Submit => {
                        // Enter checks out the first matching branch.
                        let q = this.branch_search.read(cx).text().to_lowercase();
                        let first = this
                            .snap
                            .branches
                            .local
                            .iter()
                            .map(|b| (b.name.clone(), false))
                            .chain(
                                this.snap
                                    .branches
                                    .remote
                                    .iter()
                                    .map(|b| (b.name.clone(), true)),
                            )
                            .find(|(n, _)| n.to_lowercase().contains(&q));
                        if let Some((name, remote)) = first {
                            this.close_overlays(window, cx);
                            let act = if remote {
                                Act::CheckoutRemote(name)
                            } else {
                                Act::Checkout(name)
                            };
                            this.dispatch(act, window, cx);
                        }
                    }
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &branch_page_search,
            window,
            |_this: &mut Self, _, _ev: &InputEvent, _w, cx| {
                cx.notify();
            },
        ));
        subs.push(cx.subscribe_in(
            &commit_filter,
            window,
            |_this: &mut Self, _, _ev: &InputEvent, _w, cx| {
                cx.notify();
            },
        ));
        subs.push(
            cx.observe_window_activation(window, |this: &mut Self, window, cx| {
                if window.is_window_active() && this.modal.is_none() {
                    this.reload(cx);
                }
            }),
        );

        let mut ws = Workspace {
            focus: cx.focus_handle(),
            repo: None,
            snap: Snapshot::default(),
            loading: false,
            load_generation: 0,
            tab: Tab::Log,
            settings: Settings::load(),
            log_filter: LogFilter::default(),
            log_since_label: "Date",
            search,
            log_rows: Vec::new(),
            log_sel: None,
            log_selected: HashSet::new(),
            log_anchor: None,
            log_detail: None,
            log_scroll: UniformListScrollHandle::new(),
            log_key: String::new(),
            log_feed: None,
            log_more: false,
            log_fetching: false,
            detail_generation: 0,
            collapsed: HashSet::new(),
            commit_tree_open: HashMap::new(),
            commit_filter,
            commit_rows: Vec::new(),
            branch_tree_open: HashMap::new(),
            commit_checked: HashSet::new(),
            known_paths: HashSet::new(),
            syntax: HashMap::new(),
            syntax_gen: 0,
            syntax_running: false,
            untracked_expanded: HashSet::new(),
            busy_progress: None,
            last_index_write: None,
            commit_file: None,
            commit_pane,
            dragging: None,
            diff_unified: false,
            ignore_ws: false,
            commit_msg,
            amend: false,
            saved_msg: None,
            stash_mode: StashMode::Stashes,
            stash_sel: 0,
            stash_files: Vec::new(),
            stash_file_sel: 0,
            stash_diff: None,
            shelf_patches: Vec::new(),
            reinstate_index: false,
            rebase: None,
            merge_branch: None,
            merge_opts: MergeOpts {
                no_ff: true,
                ..Default::default()
            },
            merge_msg,
            merge_preview: None,
            merge_msg_auto: true,
            conflict_sel: None,
            conflict_doc: None,
            branch_popup: false,
            branch_search,
            branch_page_search,
            branch_sub: None,
            git_cfg: None,
            menu: None,
            modal: None,
            toast: None,
            toast_counter: 0,
            busy: None,
            busy_since: None,
            last_fetch: None,
            _subs: subs,
            modal_sub: None,
            terminal: None,
            terminal_open: false,
            terminal_sub: None,
        };

        let start = path
            .or_else(|| ws.settings.recent.first().cloned())
            .or_else(|| std::env::current_dir().ok());
        if let Some(p) = start {
            ws.open_repo(p, window, cx, false);
        }
        ws
    }

    // ------------------------------------------------------------- loading

    pub fn open_repo(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
        report: bool,
    ) {
        match Repo::open(&path) {
            Ok(repo) => {
                let root = repo.root.clone();
                self.settings.recent.retain(|p| p != &root);
                self.settings.recent.insert(0, root);
                self.settings.recent.truncate(12);
                self.settings.save();
                window.set_window_title(&format!("{} — GitOne", repo.name()));
                self.repo = Some(repo);
                self.snap = Snapshot::default();
                self.log_key.clear();
                self.log_feed = None;
                self.log_more = false;
                self.log_filter = LogFilter::default();
                self.log_since_label = "Date";
                self.log_sel = None;
                self.log_detail = None;
                self.commit_checked.clear();
                self.known_paths.clear();
                self.commit_file = None;
                let r = self.repo.clone();
                self.commit_pane.update(cx, |p, _| p.set_repo(r));
                self.rebase = None;
                self.merge_branch = None;
                self.merge_preview = None;
                self.conflict_sel = None;
                self.conflict_doc = None;
                self.stash_sel = 0;
                self.git_cfg = None;
                self.tab = Tab::Log;
                // The shell belongs to the previous repository: start over.
                self.terminal = None;
                self.terminal_sub = None;
                if self.terminal_open {
                    self.show_terminal(window, cx);
                }
                self.reload(cx);
            }
            Err(e) => {
                if report {
                    self.show_toast(e.to_string(), true, cx);
                }
            }
        }
    }

    pub fn reload(&mut self, cx: &mut Context<Self>) {
        self.reload_with(false, cx);
    }

    /// Reload and restart the log even if no ref moved (e.g. after `git commit-graph write`).
    pub fn reload_log(&mut self, cx: &mut Context<Self>) {
        self.reload_with(true, cx);
    }

    fn reload_with(&mut self, force_log: bool, cx: &mut Context<Self>) {
        let Some(repo) = self.repo.clone() else {
            return;
        };
        self.load_generation += 1;
        let generation = self.load_generation;
        let filter = self.log_filter.clone();
        let key = self.log_key.clone();
        let view = self.settings.untracked_view;
        let expanded: Vec<String> = self.untracked_expanded.iter().cloned().collect();
        // Now and then let status save what fsmonitor / the untracked cache learnt.
        let may_write_index = self
            .last_index_write
            .is_none_or(|t| t.elapsed() > std::time::Duration::from_secs(INDEX_WRITE_EVERY));
        if may_write_index {
            self.last_index_write = Some(std::time::Instant::now());
        }
        self.loading = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (snap, page) = cx
                .background_executor()
                .spawn(async move {
                    load_snapshot(
                        &repo,
                        &filter,
                        &key,
                        force_log,
                        view,
                        expanded,
                        may_write_index,
                    )
                })
                .await;
            this.update(cx, |this, cx| {
                if this.load_generation != generation {
                    return;
                }
                this.loading = false;
                this.apply_snapshot(snap, page, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Read the next batch of the running log (called when the list nears its end).
    pub fn load_more_log(&mut self, cx: &mut Context<Self>) {
        if !self.log_more || self.log_fetching {
            return;
        }
        let Some(feed) = self.log_feed.clone() else {
            return;
        };
        self.log_fetching = true;
        cx.spawn(async move |this, cx| {
            let f2 = feed.clone();
            let (commits, rows, done) = cx
                .background_executor()
                .spawn(async move {
                    let mut f = f2.lock().unwrap();
                    let commits = f.stream.next_batch(LOG_BATCH);
                    let done = f.stream.done;
                    let rows = f.graph.push(&commits, !done);
                    (commits, rows, done)
                })
                .await;
            this.update(cx, |this, cx| {
                this.log_fetching = false;
                // A newer log replaced this one meanwhile.
                if !this
                    .log_feed
                    .as_ref()
                    .is_some_and(|f| Arc::ptr_eq(f, &feed))
                {
                    return;
                }
                let start = this.snap.commits.len();
                this.snap.commits.extend(commits);
                this.snap.graph.extend(rows);
                if done {
                    this.log_more = false;
                    this.log_feed = None;
                }
                if this.search.read(cx).text().trim().is_empty() {
                    this.log_rows.extend(start..this.snap.commits.len());
                    cx.notify();
                } else {
                    this.apply_search(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn apply_snapshot(
        &mut self,
        mut snap: Snapshot,
        page: Option<LogPage>,
        cx: &mut Context<Self>,
    ) {
        if let Some(err) = &snap.error {
            if self.snap.error.as_ref() != Some(err) {
                self.show_toast(err.clone(), true, cx);
            }
        }
        let log_changed = page.is_some();
        match page {
            Some(p) => {
                snap.commits = p.commits;
                snap.graph = p.graph;
                snap.authors = p.authors;
                self.log_key = p.key;
                self.log_feed = p.feed;
                self.log_more = p.more;
                self.log_fetching = false;
            }
            None => {
                snap.commits = std::mem::take(&mut self.snap.commits);
                snap.graph = std::mem::take(&mut self.snap.graph);
                snap.authors = std::mem::take(&mut self.snap.authors);
            }
        }
        self.snap = snap;

        // Default selection for newly seen changed files: tracked changes on, untracked off.
        let current: HashSet<String> = self.snap.status.iter().map(|f| f.path.clone()).collect();
        for f in &self.snap.status {
            if !self.known_paths.contains(&f.path) && f.status != FileStatus::Untracked {
                self.commit_checked.insert(f.path.clone());
            }
        }
        self.commit_checked.retain(|p| current.contains(p));
        let paths_changed = current != self.known_paths;
        self.known_paths = current;
        self.refresh_syntax(crate::views::syntax::After::Nothing, cx);
        if paths_changed || log_changed {
            self.refresh_completer(cx);
        }
        if self
            .commit_file
            .as_ref()
            .map_or(true, |p| !self.known_paths.contains(p))
        {
            self.commit_file = self.snap.status.first().map(|f| f.path.clone());
        }
        self.load_commit_diff(cx);

        self.apply_search(cx);
        // The selected commit may have been rewritten (rebase, amend): fall back to HEAD.
        if let Some(sel) = &self.log_sel {
            if !self.snap.commits.iter().any(|c| &c.hash == sel) {
                self.log_sel = None;
            }
        }
        if self.log_selected.len() > 1 {
            let commits = &self.snap.commits;
            self.log_selected
                .retain(|h| commits.iter().any(|c| &c.hash == h));
        }
        if let Some(sel) = &self.log_sel {
            if self.log_selected.len() <= 1 {
                self.log_selected = HashSet::from([sel.clone()]);
            }
        }
        // Refs moved: branch membership of the selected commit may have changed.
        if log_changed {
            self.log_detail = None;
        }
        if self.log_sel.is_none() {
            let head = self.snap.head_hash.clone();
            self.log_sel = head.or_else(|| self.snap.commits.first().map(|c| c.hash.clone()));
        }
        self.load_log_detail(cx);

        // stash/shelf
        self.load_stash_detail();

        // conflicts
        if self
            .conflict_sel
            .as_ref()
            .map_or(true, |p| !self.snap.conflicts.contains(p))
        {
            self.conflict_sel = self.snap.conflicts.first().cloned();
            self.conflict_doc = None;
        }
        if self
            .conflict_doc
            .as_ref()
            .map(|d| Some(&d.path) != self.conflict_sel.as_ref())
            .unwrap_or(true)
        {
            self.load_conflict_doc();
        }

        // merge
        if self.merge_branch.is_none() {
            self.merge_branch = self
                .snap
                .default_branch
                .clone()
                .filter(|b| Some(b) != self.snap.head_branch.as_ref());
        }
        // The preview runs several git queries; only keep it fresh while it is visible.
        if self.tab == Tab::Merge {
            self.load_merge_preview(cx);
        }

        // rebase plan refers to old commits after HEAD moved; rebuild lazily.
        if let Some(plan) = &self.rebase {
            let tip_matches = plan
                .rows
                .last()
                .map(|r| Some(&r.commit.hash) == self.snap.head_hash.as_ref())
                .unwrap_or(true);
            if !tip_matches {
                self.rebase = None;
            }
        }
        if self.tab == Tab::Rebase && self.rebase.is_none() {
            self.build_default_rebase_plan(cx);
        }
        if self.tab == Tab::Conflicts
            && self.snap.conflicts.is_empty()
            && self.snap.op() == OpState::None
        {
            // nothing to show; keep tab but view renders empty state
        }
        cx.notify();
    }

    // ---------------------------------------------------------- operations

    /// Run a git operation on a background thread, then report and reload.
    pub fn run_git<F>(&mut self, label: impl Into<String>, cx: &mut Context<Self>, f: F)
    where
        F: FnOnce(&Repo) -> Result<String> + Send + 'static,
    {
        self.run_git_then(label, cx, f, |_, _, _| {});
    }

    pub fn run_git_then<F, D>(
        &mut self,
        label: impl Into<String>,
        cx: &mut Context<Self>,
        f: F,
        done: D,
    ) where
        F: FnOnce(&Repo) -> Result<String> + Send + 'static,
        D: FnOnce(&mut Self, &Result<String>, &mut Context<Self>) + 'static,
    {
        let Some(repo) = self.repo.clone() else {
            return;
        };
        let label: String = label.into();
        self.busy = Some(label.clone());
        self.busy_since = Some(Instant::now());
        self.busy_progress = None;
        git::clear_progress();
        cx.notify();
        let mut shown_secs = 0;
        // Show the command's progress ("Updating files: 45%") while it runs.
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(120))
                .await;
            let Ok(running) = this.update(cx, |this, cx| {
                if this.busy.is_none() {
                    this.busy_progress = None;
                    return false;
                }
                let p = git::progress();
                // Redraw when the progress changes, and each second for the elapsed time.
                let secs = this.busy_since.map_or(0, |t| t.elapsed().as_secs());
                if p != this.busy_progress || secs != shown_secs {
                    this.busy_progress = p;
                    shown_secs = secs;
                    cx.notify();
                }
                true
            }) else {
                break;
            };
            if !running {
                break;
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { f(&repo) })
                .await;
            this.update(cx, |this, cx| {
                this.busy = None;
                this.busy_since = None;
                this.busy_progress = None;
                match &result {
                    Ok(out) => {
                        let out = out.trim();
                        let msg = if out.is_empty() || out.lines().count() > 3 {
                            format!("{label}: done")
                        } else {
                            format!("{label}: {out}")
                        };
                        this.show_toast(msg, false, cx);
                    }
                    // A blocked checkout opens the smart checkout dialog instead.
                    Err(e) if e.downcast_ref::<crate::views::checkout::Blocked>().is_some() => {}
                    Err(e) => this.show_toast(format!("{label} failed:\n{e}"), true, cx),
                }
                done(this, &result, cx);
                this.reload(cx);
            })
            .ok();
        })
        .detach();
    }

    // ---------------------------------------------------------- layout

    pub fn start_drag(&mut self, split: Split, pos: Point<Pixels>) {
        let l = &self.settings.layout;
        let (mouse, value) = match split {
            Split::CommitList => (f32::from(pos.x), l.commit_list_w),
            Split::LogSidebar => (f32::from(pos.x), l.log_sidebar_w),
            Split::LogDetail => (f32::from(pos.x), l.log_detail_w),
            Split::CommitMsg => (f32::from(pos.y), l.commit_msg_h),
            Split::Terminal => (f32::from(pos.y), l.terminal_h),
        };
        self.dragging = Some((split, mouse, value));
    }

    fn drag_to(
        &mut self,
        split: Split,
        start: f32,
        value: f32,
        pos: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let (x, y) = (f32::from(pos.x), f32::from(pos.y));
        let l = &mut self.settings.layout;
        match split {
            Split::CommitList => l.commit_list_w = (value + x - start).clamp(220., 900.),
            Split::LogSidebar => l.log_sidebar_w = (value + x - start).clamp(140., 520.),
            Split::LogDetail => l.log_detail_w = (value - (x - start)).clamp(240., 900.),
            Split::CommitMsg => l.commit_msg_h = (value - (y - start)).clamp(48., 600.),
            Split::Terminal => l.terminal_h = (value - (y - start)).clamp(80., 1200.),
        }
        cx.notify();
    }

    fn end_drag(&mut self) {
        self.dragging = None;
        self.settings.save();
    }

    /// A thin divider with a wider invisible grab area.
    pub fn splitter(
        &self,
        id: &'static str,
        split: Split,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let vertical = matches!(split, Split::CommitMsg | Split::Terminal);
        let active = self.dragging.map(|d| d.0) == Some(split);
        let hit = div()
            .id(id)
            .absolute()
            .when(!vertical, |d| {
                d.top_0()
                    .bottom_0()
                    .left(px(-3.))
                    .w(px(7.))
                    .cursor_col_resize()
            })
            .when(vertical, |d| {
                d.left_0()
                    .right_0()
                    .top(px(-3.))
                    .h(px(7.))
                    .cursor_row_resize()
            })
            .hover(|s| s.bg(theme::accent()))
            .when(active, |d| d.bg(theme::accent()))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.start_drag(split, ev.position);
                    cx.notify();
                }),
            );
        div()
            .relative()
            .flex_none()
            .bg(theme::border())
            .when(!vertical, |d| d.w(px(1.)).h_full())
            .when(vertical, |d| d.h(px(1.)).w_full())
            .child(hit)
    }

    /// Rollback the checked files (Commit screen), after confirmation.
    pub fn rollback_checked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths: Vec<String> = self
            .snap
            .status
            .iter()
            .filter(|f| self.commit_checked.contains(&f.path))
            .map(|f| f.path.clone())
            .collect();
        if paths.is_empty() {
            self.show_toast("No files are checked", false, cx);
            return;
        }
        self.dispatch(Act::DiscardFiles(paths), window, cx);
    }

    // ---------------------------------------------------------- completion

    /// Commit message completion: changed files plus words from recent commits.
    fn refresh_completer(&mut self, cx: &mut Context<Self>) {
        let paths: Vec<String> = self
            .snap
            .status
            .iter()
            .take(5000)
            .map(|f| f.path.clone())
            .collect();
        let subjects: Vec<&str> = self
            .snap
            .commits
            .iter()
            .take(3000)
            .map(|c| c.subject.as_str())
            .collect();
        let completer = Arc::new(crate::completion::Completer::new(&paths, &subjects));
        for input in [self.commit_msg.clone(), self.merge_msg.clone()] {
            let c = completer.clone();
            input.update(cx, |i, cx| i.set_completer(c, cx));
        }
    }

    // ---------------------------------------------------------- terminal

    pub fn toggle_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focused = self
            .terminal
            .as_ref()
            .is_some_and(|t| t.focus_handle(cx).is_focused(window));
        if self.terminal_open && focused {
            self.terminal_open = false;
            window.focus(&self.focus);
        } else {
            self.show_terminal(window, cx);
        }
        cx.notify();
    }

    fn show_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.terminal.is_none() {
            let cwd = self
                .repo
                .as_ref()
                .map(|r| r.root.clone())
                .or_else(dirs::home_dir)
                .unwrap_or_else(|| PathBuf::from("."));
            match crate::views::terminal::TerminalView::spawn(&cwd) {
                Ok(p) => {
                    let t = cx.new(|cx| crate::views::terminal::TerminalView::new(p, cx));
                    self.terminal_sub = Some(cx.subscribe(
                        &t,
                        |this: &mut Self, _, _: &crate::views::terminal::TerminalEvent, cx| {
                            this.terminal = None;
                            this.terminal_sub = None;
                            this.terminal_open = false;
                            cx.notify();
                        },
                    ));
                    self.terminal = Some(t);
                }
                Err(e) => {
                    self.show_toast(format!("Cannot start terminal: {e}"), true, cx);
                    return;
                }
            }
        }
        self.terminal_open = true;
        if let Some(t) = &self.terminal {
            window.focus(&t.focus_handle(cx));
        }
    }

    fn close_terminal(&mut self, kill: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.terminal_open = false;
        if kill {
            self.terminal = None;
            self.terminal_sub = None;
        }
        window.focus(&self.focus);
        cx.notify();
    }

    fn render_terminal_panel(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.terminal_open {
            return None;
        }
        let term = self.terminal.clone()?;
        let title = term.read(cx).title.clone();
        let cwd = self
            .repo
            .as_ref()
            .map(|r| r.root.display().to_string())
            .unwrap_or_default();
        Some(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .h(px(self.settings.layout.terminal_h))
                .child(self.splitter("split-terminal", Split::Terminal, cx))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(8.))
                        .h(px(28.))
                        .px(px(10.))
                        .bg(theme::panel())
                        .border_b_1()
                        .border_color(theme::border())
                        .text_size(px(12.))
                        .child(ui::icon("icons/terminal.svg", 13., theme::text_muted()))
                        .child(div().text_color(theme::text()).child("Terminal"))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_color(theme::text_faint())
                                .child(if title.is_empty() { cwd } else { title }),
                        )
                        .child(ui::link("term-new", "Restart").on_click(cx.listener(
                            |this, _, w, cx| {
                                this.terminal = None;
                                this.terminal_sub = None;
                                this.show_terminal(w, cx);
                                cx.notify();
                            },
                        )))
                        .child(ui::link("term-hide", "Hide").on_click(
                            cx.listener(|this, _, w, cx| this.close_terminal(false, w, cx)),
                        ))
                        .child(ui::link("term-kill", "Close").on_click(
                            cx.listener(|this, _, w, cx| this.close_terminal(true, w, cx)),
                        )),
                )
                .child(div().flex_1().min_h_0().child(term))
                .into_any_element(),
        )
    }

    // ---------------------------------------------------------- diff windows

    fn on_pane_event(
        &mut self,
        ev: &crate::views::diff_pane::DiffPaneEvent,
        cx: &mut Context<Self>,
    ) {
        use crate::views::diff_pane::DiffPaneEvent;
        match ev {
            DiffPaneEvent::FileChanged => self.reload(cx),
            DiffPaneEvent::PopOut(src) => self.open_diff_window(src.clone(), cx),
        }
    }

    /// Open a diff in its own resizable window.
    pub fn open_diff_window(
        &mut self,
        source: crate::views::diff_pane::DiffSource,
        cx: &mut Context<Self>,
    ) {
        use crate::views::diff_pane::{DiffPane, DiffWindow};
        let Some(repo) = self.repo.clone() else {
            return;
        };
        let title = format!("{} — {} — GitOne", source.path(), repo.name());
        let bounds = gpui::Bounds::centered(None, gpui::size(px(1100.), px(760.)), cx);
        let opened = cx.open_window(
            gpui::WindowOptions {
                window_bounds: Some(gpui::WindowBounds::Windowed(bounds)),
                titlebar: Some(gpui::TitlebarOptions {
                    title: Some(title.into()),
                    ..Default::default()
                }),
                window_min_size: Some(gpui::size(px(480.), px(300.))),
                app_id: Some("gitone".into()),
                focus: true,
                show: true,
                ..Default::default()
            },
            |window, cx| {
                let pane = cx.new(|cx| {
                    let mut p = DiffPane::new(false, cx);
                    p.set_repo(Some(repo));
                    p
                });
                pane.update(cx, |p, cx| p.set_source(Some(source), cx));
                window.focus(&pane.focus_handle(cx));
                cx.new(|_| DiffWindow { pane })
            },
        );
        match opened {
            Ok(handle) => {
                if let Ok(root) = handle.update(cx, |w, _, _| w.pane.clone()) {
                    self._subs
                        .push(cx.subscribe(&root, |this: &mut Self, _, ev, cx| {
                            this.on_pane_event(ev, cx)
                        }));
                }
            }
            Err(e) => self.show_toast(format!("Could not open a window: {e}"), true, cx),
        }
    }

    pub fn show_toast(&mut self, message: impl Into<String>, error: bool, cx: &mut Context<Self>) {
        self.toast_counter += 1;
        let id = self.toast_counter;
        self.toast = Some(Toast {
            message: message.into(),
            error,
            id,
        });
        cx.notify();
        let delay = if error { 12 } else { 5 };
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(delay))
                .await;
            this.update(cx, |this, cx| {
                if this.toast.as_ref().map(|t| t.id) == Some(id) {
                    this.toast = None;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub fn switch_tab(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        self.tab = tab;
        self.close_overlays(window, cx);
        match tab {
            Tab::Rebase if self.rebase.is_none() => self.build_default_rebase_plan(cx),
            Tab::Merge => self.load_merge_preview(cx),
            Tab::Conflicts => self.load_conflict_doc(),
            Tab::Branches => window.focus(&self.branch_page_search.focus_handle(cx)),
            Tab::Settings => self.load_git_config(window, cx),
            Tab::Commit => window.focus(&self.commit_msg.focus_handle(cx)),
            _ => {}
        }
        cx.notify();
    }

    pub fn close_overlays(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        self.branch_popup = false;
        self.branch_sub = None;
        if self.modal.is_some() {
            self.modal = None;
            self.modal_sub = None;
        }
        window.focus(&self.focus);
        cx.notify();
    }

    pub fn open_menu(
        &mut self,
        position: Point<Pixels>,
        items: Vec<MenuItem>,
        cx: &mut Context<Self>,
    ) {
        self.menu = Some(Menu {
            position,
            items,
            min_width: 200.,
        });
        cx.notify();
    }

    pub fn open_input(
        &mut self,
        title: impl Into<String>,
        message: Option<String>,
        initial: &str,
        confirm: impl Into<String>,
        purpose: InputPurpose,
        flags: Vec<(String, bool)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        self.branch_popup = false;
        self.branch_sub = None;
        let input = cx.new(|cx| TextInput::new(cx, "", false));
        input.update(cx, |i, cx| {
            i.set_text(initial, cx);
            i.select_all_text(cx);
        });
        window.focus(&input.focus_handle(cx));
        self.modal_sub = Some(cx.subscribe_in(
            &input,
            window,
            |this: &mut Self, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::Submit => this.confirm_modal(window, cx),
                InputEvent::Cancel => this.close_overlays(window, cx),
                _ => {}
            },
        ));
        self.modal = Some(Modal::Input {
            title: title.into(),
            message,
            input,
            confirm: confirm.into(),
            purpose,
            flags,
        });
        cx.notify();
    }

    pub fn open_confirm(
        &mut self,
        title: impl Into<String>,
        message: impl Into<String>,
        confirm: impl Into<String>,
        danger: bool,
        purpose: ConfirmPurpose,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        self.branch_popup = false;
        self.branch_sub = None;
        self.modal = Some(Modal::Confirm {
            title: title.into(),
            message: message.into(),
            confirm: confirm.into(),
            danger,
            purpose,
        });
        window.focus(&self.focus);
        cx.notify();
    }

    pub fn open_diff_modal(
        &mut self,
        title: String,
        from: String,
        to: Option<String>,
        files: Vec<ChangedFile>,
        selected: usize,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        self.branch_popup = false;
        self.branch_sub = None;
        self.modal = Some(Modal::Diff {
            title,
            files,
            selected,
            from,
            to,
            diff: None,
            unified: false,
        });
        self.load_modal_diff(cx);
    }

    pub fn load_modal_diff(&mut self, cx: &mut Context<Self>) {
        let Some(repo) = self.repo.clone() else {
            return;
        };
        let ignore_ws = self.ignore_ws;
        if let Some(Modal::Diff {
            files,
            selected,
            from,
            to,
            diff,
            ..
        }) = &mut self.modal
        {
            if let Some(f) = files.get(*selected) {
                let text = if from == "<commit>" {
                    repo.commit_file_diff(to.as_deref().unwrap_or("HEAD"), &f.path, ignore_ws)
                } else {
                    repo.diff_revs(from, to.as_deref(), &f.path, ignore_ws)
                };
                *diff = Some(match text {
                    Ok(t) => diff::parse(&t),
                    Err(_) => FileDiff::default(),
                });
            }
        }
        cx.notify();
    }

    pub fn confirm_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(modal) = self.modal.take() else {
            return;
        };
        self.modal_sub = None;
        window.focus(&self.focus);
        match modal {
            Modal::Input {
                input,
                purpose,
                flags,
                ..
            } => {
                let text = input.read(cx).text();
                let flag = |i: usize| flags.get(i).map(|f| f.1).unwrap_or(false);
                let value = text.trim().to_string();
                match purpose {
                    InputPurpose::NewBranch { from } => {
                        if value.is_empty() {
                            return;
                        }
                        let checkout = flag(0);
                        self.run_git(format!("Create branch {value}"), cx, move |r| {
                            if checkout {
                                r.run(["switch", "-c", &value, &from])
                            } else {
                                r.run(["branch", &value, &from])
                            }
                        });
                    }
                    InputPurpose::RenameBranch { old } => {
                        if value.is_empty() || value == old {
                            return;
                        }
                        self.run_git(format!("Rename {old}"), cx, move |r| {
                            r.run(["branch", "-m", &old, &value])
                        });
                    }
                    InputPurpose::CheckoutRevision => {
                        if value.is_empty() {
                            return;
                        }
                        self.checkout(CheckoutKind::Revision(value), cx);
                    }
                    InputPurpose::EditMessage { hash } => {
                        if value.is_empty() {
                            return;
                        }
                        let msg = text.clone();
                        self.run_git("Edit message", cx, move |r| r.reword(&hash, &msg));
                    }
                    InputPurpose::StashBranch { reference } => {
                        if value.is_empty() {
                            return;
                        }
                        self.run_git(format!("Unstash as branch {value}"), cx, move |r| {
                            r.run(["stash", "branch", &value, &reference])
                        });
                    }
                    InputPurpose::NewTag { at } => {
                        if value.is_empty() {
                            return;
                        }
                        self.run_git(format!("Create tag {value}"), cx, move |r| {
                            r.run(["tag", &value, &at])
                        });
                    }
                    InputPurpose::PathFilter => {
                        self.log_filter.path = if value.is_empty() { None } else { Some(value) };
                        self.log_sel = None;
                        self.reload(cx);
                    }
                    InputPurpose::Stash => {
                        let keep = flag(0);
                        let untracked = flag(1);
                        self.run_git("Stash changes", cx, move |r| {
                            r.stash_push(&value, keep, untracked)
                        });
                    }
                    InputPurpose::ConfigValue { key } => {
                        self.run_git_then(
                            format!("Set {key}"),
                            cx,
                            move |r| r.config_set(&key, &value),
                            |this, _, cx| {
                                this.refresh_git_config(cx);
                                this.fill_identity(cx);
                            },
                        );
                    }
                    InputPurpose::NewConfig => {
                        let Some((key, v)) = value.split_once('=') else {
                            self.show_toast("Use the form key=value", true, cx);
                            return;
                        };
                        let (key, v) = (key.trim().to_string(), v.trim().to_string());
                        self.run_git_then(
                            format!("Set {key}"),
                            cx,
                            move |r| r.config_set(&key, &v),
                            |this, _, cx| this.refresh_git_config(cx),
                        );
                    }
                    InputPurpose::RemoteUrl { name } => {
                        if value.is_empty() {
                            return;
                        }
                        self.run_git_then(
                            format!("Set URL of {name}"),
                            cx,
                            move |r| r.run(["remote", "set-url", &name, &value]),
                            |this, _, cx| this.refresh_git_config(cx),
                        );
                    }
                    InputPurpose::AddRemote => {
                        let mut parts = value.split_whitespace();
                        let (Some(name), Some(url)) = (parts.next(), parts.next()) else {
                            self.show_toast("Enter a remote name followed by its URL", true, cx);
                            return;
                        };
                        let (name, url) = (name.to_string(), url.to_string());
                        self.run_git_then(
                            format!("Add remote {name}"),
                            cx,
                            move |r| r.run(["remote", "add", &name, &url]),
                            |this, _, cx| this.refresh_git_config(cx),
                        );
                    }
                    InputPurpose::Shelve { files } => {
                        self.run_git_then(
                            "Shelve changes",
                            cx,
                            move |r| r.shelve(&value, &files).map(|_| String::new()),
                            |this, res, cx| {
                                if res.is_ok() {
                                    this.stash_mode = StashMode::Shelf;
                                    this.stash_sel = 0;
                                    cx.notify();
                                }
                            },
                        );
                    }
                }
            }
            Modal::Confirm { purpose, .. } => match purpose {
                ConfirmPurpose::DeleteBranch(name, force) => {
                    self.run_git(format!("Delete {name}"), cx, move |r| {
                        r.run(["branch", if force { "-D" } else { "-d" }, &name])
                    });
                }
                ConfirmPurpose::DeleteRemoteBranch(name) => {
                    self.run_git(format!("Delete {name}"), cx, move |r| {
                        let (remote, branch) =
                            name.split_once('/').unwrap_or(("origin", name.as_str()));
                        r.run(["push", remote, "--delete", branch])
                    });
                }
                ConfirmPurpose::DeleteTag(name) => {
                    self.run_git(format!("Delete tag {name}"), cx, move |r| {
                        r.run(["tag", "-d", &name])
                    });
                }
                ConfirmPurpose::DropStash(reference) => {
                    self.run_git(format!("Drop {reference}"), cx, move |r| {
                        r.run(["stash", "drop", &reference])
                    });
                    self.stash_sel = self.stash_sel.saturating_sub(1);
                }
                ConfirmPurpose::DeleteShelf(i) => {
                    if let Some(e) = self.snap.shelves.get(i).cloned() {
                        self.run_git("Delete shelf", cx, move |r| {
                            r.delete_shelf(&e).map(|_| String::new())
                        });
                        self.stash_sel = self.stash_sel.saturating_sub(1);
                    }
                }
                ConfirmPurpose::Discard(paths) => {
                    let files: Vec<ChangedFile> = self
                        .snap
                        .status
                        .iter()
                        .filter(|f| paths.contains(&f.path))
                        .cloned()
                        .collect();
                    self.run_git("Rollback", cx, move |r| {
                        r.discard(&files).map(|_| String::new())
                    });
                }
                ConfirmPurpose::DropCommits(hashes) => {
                    let n = hashes.len();
                    self.log_selected.clear();
                    self.run_git_then(
                        format!("Drop {n} commit{}", if n == 1 { "" } else { "s" }),
                        cx,
                        move |r| r.drop_commits(&hashes),
                        Self::after_conflicting_op,
                    );
                }
                ConfirmPurpose::Reset(hash, mode) => {
                    self.run_git(format!("Reset ({mode})"), cx, move |r| {
                        r.run(["reset", &format!("--{mode}"), &hash])
                    });
                }
                ConfirmPurpose::AbortOp => self.abort_operation(cx),
                ConfirmPurpose::Checkout(kind) => self.checkout_now(kind, cx),
                ConfirmPurpose::RemoveRemote(name) => {
                    self.run_git_then(
                        format!("Remove remote {name}"),
                        cx,
                        move |r| r.run(["remote", "remove", &name]),
                        |this, _, cx| this.refresh_git_config(cx),
                    );
                }
                ConfirmPurpose::UnsetConfig(key) => {
                    self.run_git_then(
                        format!("Unset {key}"),
                        cx,
                        move |r| r.config_unset(&key),
                        |this, _, cx| {
                            this.refresh_git_config(cx);
                            this.fill_identity(cx);
                        },
                    );
                }
            },
            Modal::Diff { .. } | Modal::Shortcuts => {}
            // Enter does not commit past syntax errors: that takes the button.
            m @ Modal::Syntax { .. } => self.modal = Some(m),
            Modal::SmartCheckout { kind, blocked } => {
                if blocked.untracked.is_empty() {
                    self.smart_checkout(kind, cx);
                } else {
                    // Only Force Checkout is offered, and that takes the button.
                    self.modal = Some(Modal::SmartCheckout { kind, blocked });
                }
            }
        }
        cx.notify();
    }

    pub fn abort_operation(&mut self, cx: &mut Context<Self>) {
        let op = self.snap.op();
        let cmd = match op {
            OpState::Merging => "merge",
            OpState::Rebasing => "rebase",
            OpState::CherryPicking => "cherry-pick",
            OpState::Reverting => "revert",
            OpState::None => return,
        };
        self.conflict_doc = None;
        self.run_git(format!("Abort {cmd}"), cx, move |r| r.run([cmd, "--abort"]));
    }

    pub fn continue_operation(&mut self, cx: &mut Context<Self>) {
        let op = self.snap.op();
        let env = [("GIT_EDITOR", "true".to_string())];
        match op {
            OpState::Merging => self.run_git("Commit merge", cx, move |r| {
                r.run_env(["commit", "--no-edit"], &env)
            }),
            OpState::Rebasing => self.run_git("Continue rebase", cx, move |r| {
                r.run_env(["rebase", "--continue"], &env)
            }),
            OpState::CherryPicking => self.run_git("Continue cherry-pick", cx, move |r| {
                r.run_env(["cherry-pick", "--continue"], &env)
            }),
            OpState::Reverting => self.run_git("Continue revert", cx, move |r| {
                r.run_env(["revert", "--continue"], &env)
            }),
            OpState::None => {}
        }
    }

    pub fn after_conflicting_op(this: &mut Self, res: &Result<String>, cx: &mut Context<Self>) {
        if let Err(e) = res {
            let e = e.to_string();
            if e.contains("CONFLICT") || e.contains("conflict") {
                this.tab = Tab::Conflicts;
                this.conflict_doc = None;
                this.conflict_sel = None;
                cx.notify();
            }
        }
    }

    pub fn do_fetch(&mut self, cx: &mut Context<Self>) {
        self.run_git_then(
            "Fetch",
            cx,
            |r| r.run(["fetch", "--all", "--prune", "--tags"]),
            |this, res, _| {
                if res.is_ok() {
                    this.last_fetch = Some(ui::clock_now());
                }
            },
        );
    }

    pub fn do_pull(&mut self, cx: &mut Context<Self>) {
        self.run_git_then(
            "Pull",
            cx,
            |r| r.run(["pull", "--no-edit"]),
            Self::after_conflicting_op,
        );
    }

    pub fn do_push(&mut self, cx: &mut Context<Self>) {
        let has_upstream = self.snap.upstream.is_some();
        let remote = self
            .snap
            .branches
            .remotes
            .first()
            .cloned()
            .unwrap_or_else(|| "origin".into());
        self.run_git("Push", cx, move |r| {
            if has_upstream {
                r.run(["push"])
            } else {
                r.run(["push", "-u", &remote, "HEAD"])
            }
        });
    }

    pub fn do_commit(&mut self, and_push: bool, window: &mut Window, cx: &mut Context<Self>) {
        let message = self.commit_msg.read(cx).text();
        if message.trim().is_empty() {
            self.show_toast("Enter a commit message first.", true, cx);
            window.focus(&self.commit_msg.focus_handle(cx));
            return;
        }
        self.commit_step(and_push, false, cx);
    }

    /// Commits the checked files; unless `verified`, checks their syntax first
    /// and stops to show any errors.
    pub fn commit_step(&mut self, and_push: bool, verified: bool, cx: &mut Context<Self>) {
        let message = self.commit_msg.read(cx).text();
        if !verified
            && !self.settings.skip_syntax_check
            && self
                .snap
                .status
                .iter()
                .any(|f| self.commit_checked.contains(&f.path))
        {
            self.refresh_syntax(crate::views::syntax::After::Commit(and_push), cx);
            return;
        }
        let mut paths: Vec<String> = Vec::new();
        for f in &self.snap.status {
            if self.commit_checked.contains(&f.path) {
                paths.push(f.path.clone());
                if let Some(o) = &f.old_path {
                    paths.push(o.clone());
                }
            }
        }
        let amend = self.amend;
        if paths.is_empty() && !amend && self.snap.op() == OpState::None {
            self.show_toast("Select at least one file to commit.", true, cx);
            return;
        }
        let has_upstream = self.snap.upstream.is_some();
        let remote = self
            .snap
            .branches
            .remotes
            .first()
            .cloned()
            .unwrap_or_else(|| "origin".into());
        self.run_git_then(
            if and_push {
                "Commit and push"
            } else {
                "Commit"
            },
            cx,
            move |r| {
                let out = r.commit(&message, &paths, amend)?;
                if and_push {
                    if has_upstream {
                        r.run(["push"])?;
                    } else {
                        r.run(["push", "-u", &remote, "HEAD"])?;
                    }
                }
                Ok(out.lines().next().unwrap_or_default().to_string())
            },
            |this, res, cx| {
                if res.is_ok() {
                    this.commit_msg.update(cx, |i, cx| i.set_text("", cx));
                    this.amend = false;
                    this.saved_msg = None;
                }
            },
        );
    }

    // ------------------------------------------------------------- dispatch

    pub fn dispatch(&mut self, act: Act, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        self.branch_popup = false;
        self.branch_sub = None;
        let current = self.snap.current();
        match act {
            Act::CopyHash(h) => {
                cx.write_to_clipboard(ClipboardItem::new_string(h.clone()));
                self.show_toast(format!("Copied {}", &h[..h.len().min(12)]), false, cx);
            }
            Act::CheckoutRevision(h) => self.checkout(CheckoutKind::Detach(h), cx),
            Act::NewBranchAt(h) => self.open_input(
                "New Branch",
                Some(format!("Create a branch at {}", &h[..h.len().min(7)])),
                "",
                "Create",
                InputPurpose::NewBranch { from: h },
                vec![("Checkout branch".into(), true)],
                window,
                cx,
            ),
            Act::NewTagAt(h) => self.open_input(
                "New Tag",
                Some(format!("Create a tag at {}", &h[..h.len().min(7)])),
                "",
                "Create Tag",
                InputPurpose::NewTag { at: h },
                vec![],
                window,
                cx,
            ),
            Act::CherryPick(h) => self.run_git_then(
                format!("Cherry-pick {}", &h[..h.len().min(7)]),
                cx,
                move |r| r.run(["cherry-pick", &h]),
                Self::after_conflicting_op,
            ),
            Act::Revert(h) => self.run_git_then(
                format!("Revert {}", &h[..h.len().min(7)]),
                cx,
                move |r| r.run(["revert", "--no-edit", &h]),
                Self::after_conflicting_op,
            ),
            Act::EditMessage(h) => {
                let msg = self
                    .repo
                    .as_ref()
                    .and_then(|r| r.commit_message(&h).ok())
                    .unwrap_or_default();
                self.open_input(
                    "Edit Commit Message",
                    Some(format!(
                        "Commit {}. Commits after it are rewritten.",
                        &h[..h.len().min(7)]
                    )),
                    &msg.lines().next().unwrap_or_default().to_string(),
                    "Save",
                    InputPurpose::EditMessage { hash: h },
                    vec![],
                    window,
                    cx,
                );
                // Keep the body: append it back when saving (single-line field edits the subject).
                if let Some(Modal::Input { input, .. }) = &self.modal {
                    let body: String = msg.splitn(2, '\n').nth(1).unwrap_or_default().to_string();
                    if !body.trim().is_empty() {
                        let input = input.clone();
                        self.modal_sub = Some(cx.subscribe_in(
                            &input,
                            window,
                            move |this: &mut Self, inp, ev: &InputEvent, window, cx| match ev {
                                InputEvent::Submit => {
                                    let subject = inp.read(cx).text();
                                    inp.update(cx, |i, cx| {
                                        i.set_text(format!("{subject}\n{body}"), cx)
                                    });
                                    this.confirm_modal(window, cx);
                                }
                                InputEvent::Cancel => this.close_overlays(window, cx),
                                _ => {}
                            },
                        ));
                    }
                }
            }
            Act::CopyHashes(hs) => {
                let n = hs.len();
                cx.write_to_clipboard(ClipboardItem::new_string(hs.join("\n")));
                self.show_toast(format!("Copied {n} revision numbers"), false, cx);
            }
            Act::CherryPickMany(mut hs) => {
                // Oldest first, so they apply in their original order.
                hs.reverse();
                let n = hs.len();
                self.run_git_then(
                    format!("Cherry-pick {n} commits"),
                    cx,
                    move |r| {
                        let mut args = vec!["cherry-pick".to_string()];
                        args.extend(hs);
                        r.run(args)
                    },
                    Self::after_conflicting_op,
                );
            }
            Act::RevertMany(hs) => {
                let n = hs.len();
                self.run_git_then(
                    format!("Revert {n} commits"),
                    cx,
                    move |r| {
                        let mut args = vec!["revert".to_string(), "--no-edit".to_string()];
                        args.extend(hs);
                        r.run(args)
                    },
                    Self::after_conflicting_op,
                );
            }
            Act::SquashCommits(hs) => {
                let n = hs.len();
                self.log_selected.clear();
                self.run_git_then(
                    format!("Squash {n} commits"),
                    cx,
                    move |r| r.squash_commits(&hs),
                    Self::after_conflicting_op,
                );
            }
            Act::DropCommits(hs) => {
                let n = hs.len();
                let list: String = hs
                    .iter()
                    .take(8)
                    .map(|h| {
                        let subject = self
                            .snap
                            .commits
                            .iter()
                            .find(|c| &c.hash == h)
                            .map(|c| c.subject.clone())
                            .unwrap_or_default();
                        format!("\n  {}  {}", &h[..h.len().min(7)], subject)
                    })
                    .collect();
                let more = if n > 8 {
                    format!("\n  … and {} more", n - 8)
                } else {
                    String::new()
                };
                self.open_confirm(
                    if n == 1 { "Drop Commit".to_string() } else { format!("Drop {n} Commits") },
                    format!(
                        "Remove from ‘{current}’:{list}{more}\n\nLater commits are kept and rewritten. Local changes are stashed and restored. Undo with git reflog."
                    ),
                    "Drop",
                    true,
                    ConfirmPurpose::DropCommits(hs),
                    window,
                    cx,
                );
            }
            Act::RebaseFrom(h) => {
                self.build_rebase_plan_from(&h, cx);
                self.tab = Tab::Rebase;
            }
            Act::ResetTo(h, mode) => self.open_confirm(
                format!("Reset {current}"),
                format!(
                    "Reset the current branch to {} using --{mode}.{}",
                    &h[..h.len().min(7)],
                    if mode == "hard" {
                        " Uncommitted changes will be lost."
                    } else {
                        ""
                    }
                ),
                "Reset",
                mode == "hard",
                ConfirmPurpose::Reset(h, mode),
                window,
                cx,
            ),
            Act::ShowCommitDiff(h, file) => {
                let files = self
                    .repo
                    .as_ref()
                    .and_then(|r| r.commit_files(&h).ok())
                    .unwrap_or_default();
                let sel = file
                    .and_then(|f| files.iter().position(|x| x.path == f))
                    .unwrap_or(0);
                let subject = self
                    .snap
                    .commits
                    .iter()
                    .find(|c| c.hash == h)
                    .map(|c| c.subject.clone())
                    .unwrap_or_default();
                self.open_diff_modal(
                    format!("{} · {}", &h[..h.len().min(7)], subject),
                    "<commit>".into(),
                    Some(h),
                    files,
                    sel,
                    cx,
                );
            }
            Act::Checkout(b) => self.checkout(CheckoutKind::Branch(b), cx),
            Act::ExpandUntracked(d) => self.expand_untracked(d, cx),
            Act::CollapseUntracked(d) => self.collapse_untracked(d, cx),
            Act::CheckoutRemote(rb) => {
                let local = rb
                    .split_once('/')
                    .map(|x| x.1.to_string())
                    .unwrap_or(rb.clone());
                let exists = self.snap.branches.local.iter().any(|b| b.name == local);
                self.checkout(
                    CheckoutKind::Remote {
                        remote: rb,
                        local,
                        exists,
                    },
                    cx,
                )
            }
            Act::NewBranchFrom(b) => self.open_input(
                "New Branch",
                Some(format!("Create a branch from '{b}'")),
                "",
                "Create",
                InputPurpose::NewBranch { from: b },
                vec![("Checkout branch".into(), true)],
                window,
                cx,
            ),
            Act::CheckoutAndRebase(b) => {
                let onto = current.clone();
                self.run_git_then(
                    format!("Checkout {b} and rebase onto {onto}"),
                    cx,
                    move |r| {
                        r.run(["switch", &b])?;
                        r.run(["rebase", &onto])
                    },
                    Self::after_conflicting_op,
                )
            }
            Act::Compare(b) => {
                self.log_filter.revision = Some(format!("{current}...{b}"));
                self.log_sel = None;
                self.tab = Tab::Log;
                self.reload(cx);
            }
            Act::DiffWithWorking(b) => {
                let files = self
                    .repo
                    .as_ref()
                    .and_then(|r| r.diff_names(&b, None).ok())
                    .unwrap_or_default();
                if files.is_empty() {
                    self.show_toast(
                        format!("No differences between {b} and the working tree."),
                        false,
                        cx,
                    );
                } else {
                    self.open_diff_modal(format!("{b} ↔ working tree"), b, None, files, 0, cx);
                }
            }
            Act::RebaseCurrentOnto(b) => self.run_git_then(
                format!("Rebase {current} onto {b}"),
                cx,
                move |r| r.run(["rebase", &b]),
                Self::after_conflicting_op,
            ),
            Act::MergeIntoCurrent(b) => {
                self.merge_branch = Some(b);
                self.merge_msg_auto = true;
                self.tab = Tab::Merge;
                self.load_merge_preview(cx);
            }
            Act::PushBranch(b) => {
                let remote = self
                    .snap
                    .branches
                    .remotes
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "origin".into());
                self.run_git(format!("Push {b}"), cx, move |r| {
                    r.run(["push", "-u", &remote, &b])
                })
            }
            Act::RenameBranch(b) => self.open_input(
                "Rename Branch",
                Some(format!("New name for '{b}'")),
                &b.clone(),
                "Rename",
                InputPurpose::RenameBranch { old: b },
                vec![],
                window,
                cx,
            ),
            Act::DeleteBranch(b) => {
                let merged = self
                    .repo
                    .as_ref()
                    .and_then(|r| {
                        r.run(["branch", "--merged", "HEAD", "--format=%(refname:short)"])
                            .ok()
                    })
                    .map(|s| s.lines().any(|l| l.trim() == b))
                    .unwrap_or(false);
                self.open_confirm(
                    "Delete Branch",
                    if merged {
                        format!("Delete local branch '{b}'?")
                    } else {
                        format!(
                            "'{b}' is not fully merged. Delete it anyway? Its commits may be lost."
                        )
                    },
                    "Delete",
                    true,
                    ConfirmPurpose::DeleteBranch(b, !merged),
                    window,
                    cx,
                )
            }
            Act::DeleteRemoteBranch(b) => self.open_confirm(
                "Delete Remote Branch",
                format!("Delete '{b}' on the remote server?"),
                "Delete",
                true,
                ConfirmPurpose::DeleteRemoteBranch(b),
                window,
                cx,
            ),
            Act::DeleteTag(t) => self.open_confirm(
                "Delete Tag",
                format!("Delete local tag '{t}'?"),
                "Delete",
                true,
                ConfirmPurpose::DeleteTag(t),
                window,
                cx,
            ),
            Act::PushTag(t) => {
                let remote = self
                    .snap
                    .branches
                    .remotes
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "origin".into());
                self.run_git(format!("Push tag {t}"), cx, move |r| {
                    r.run(["push", &remote, &format!("refs/tags/{t}")])
                })
            }
            Act::PromptNewBranch => {
                let from = self
                    .snap
                    .head_branch
                    .clone()
                    .unwrap_or_else(|| "HEAD".into());
                self.dispatch(Act::NewBranchFrom(from), window, cx);
            }
            Act::PromptCheckoutRevision => self.open_input(
                "Checkout Tag or Revision",
                Some("Enter a tag, branch, or commit hash.".into()),
                "",
                "Checkout",
                InputPurpose::CheckoutRevision,
                vec![],
                window,
                cx,
            ),
            Act::SetLogBranch(b) => {
                self.log_filter.revision = b;
                self.log_sel = None;
                self.reload(cx);
            }
            Act::SetLogAuthor(a) => {
                self.log_filter.author = a;
                self.log_sel = None;
                self.reload(cx);
            }
            Act::SetLogSince(s, label) => {
                self.log_filter.since = s;
                self.log_since_label = label;
                self.log_sel = None;
                self.reload(cx);
            }
            Act::PromptPathFilter => {
                let current = self.log_filter.path.clone().unwrap_or_default();
                self.open_input(
                    "Filter by Path",
                    Some("Show only commits touching this file or folder (relative to the repository root).".into()),
                    &current,
                    "Apply",
                    InputPurpose::PathFilter,
                    vec![],
                    window,
                    cx,
                );
            }
            Act::ClearPathFilter => {
                self.log_filter.path = None;
                self.reload(cx);
            }
            Act::OpenRepoPicker => {
                let rx = cx.prompt_for_paths(PathPromptOptions {
                    files: false,
                    directories: true,
                    multiple: false,
                    prompt: Some("Open Repository".into()),
                });
                cx.spawn_in(window, async move |this, cx| {
                    if let Ok(Ok(Some(paths))) = rx.await {
                        if let Some(p) = paths.into_iter().next() {
                            this.update_in(cx, |this, window, cx| {
                                this.open_repo(p, window, cx, true)
                            })
                            .ok();
                        }
                    }
                })
                .detach();
            }
            Act::OpenRepo(p) => self.open_repo(p, window, cx, true),
            Act::SetRebaseAction(i, a) => {
                if let Some(plan) = &mut self.rebase {
                    if let Some(row) = plan.rows.get_mut(i) {
                        row.action = a;
                        plan.selected = i;
                        if a == RebaseAction::Reword {
                            window.focus(&row.message.focus_handle(cx));
                        }
                    }
                }
            }
            Act::SetRebaseOnto(b) => {
                self.build_rebase_plan_onto(&b, cx);
            }
            Act::SetMergeBranch(b) => {
                self.merge_branch = Some(b);
                self.merge_msg_auto = true;
                self.load_merge_preview(cx);
            }
            Act::DiscardFiles(paths) => {
                let n = paths.len();
                self.open_confirm(
                    "Rollback Changes",
                    format!(
                        "Discard local changes in {n} file{}? This cannot be undone.",
                        if n == 1 { "" } else { "s" }
                    ),
                    "Rollback",
                    true,
                    ConfirmPurpose::Discard(paths),
                    window,
                    cx,
                );
            }
            Act::PromptStash => {
                let msg = self
                    .commit_msg
                    .read(cx)
                    .text()
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .to_string();
                self.open_input(
                    "Stash Changes",
                    Some(format!("Put local changes on {current} aside.")),
                    &msg,
                    "Stash",
                    InputPurpose::Stash,
                    vec![
                        ("Keep index".into(), false),
                        ("Include untracked files".into(), true),
                    ],
                    window,
                    cx,
                );
            }
            Act::SetUiFont(name) => {
                crate::theme::set_ui_font(&name);
                self.settings.ui_font = Some(name);
                self.settings.save();
                window.refresh();
            }
            Act::SetConfig(key, value) => {
                self.run_git_then(
                    format!("Set {key}"),
                    cx,
                    move |r| match value {
                        Some(v) => r.config_set(&key, &v),
                        None => r.config_unset(&key),
                    },
                    |this, _, cx| this.refresh_git_config(cx),
                );
            }
            Act::PromptShelve => {
                let files: Vec<ChangedFile> = self
                    .snap
                    .status
                    .iter()
                    .filter(|f| self.commit_checked.contains(&f.path))
                    .cloned()
                    .collect();
                let n = if files.is_empty() {
                    self.snap.status.len()
                } else {
                    files.len()
                };
                let msg = self
                    .commit_msg
                    .read(cx)
                    .text()
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .to_string();
                self.open_input(
                    "Shelve Changes",
                    Some(format!(
                        "Save {n} file{} as a temporary commit (patch) and revert them.",
                        if n == 1 { "" } else { "s" }
                    )),
                    &msg,
                    "Shelve",
                    InputPurpose::Shelve { files },
                    vec![],
                    window,
                    cx,
                );
            }
        }
        cx.notify();
    }

    // ------------------------------------------------------------ menus

    pub fn commit_menu_items(&self, hash: &str) -> Vec<MenuItem> {
        let h = hash.to_string();
        let is_head = self.snap.head_hash.as_deref() == Some(hash);
        let mut items = vec![
            MenuItem::new("Copy Revision Number", Act::CopyHash(h.clone())),
            MenuItem::new("Show Diff", Act::ShowCommitDiff(h.clone(), None)),
            MenuItem::sep(),
            MenuItem::new("Cherry-Pick", Act::CherryPick(h.clone())),
            MenuItem::new("Revert Commit", Act::Revert(h.clone())),
            MenuItem::new("Edit Commit Message…", Act::EditMessage(h.clone())),
            MenuItem::new(
                "Interactively Rebase from Here…",
                Act::RebaseFrom(h.clone()),
            )
            .hint("Squash, fixup, drop"),
            MenuItem::new("Drop Commit…", Act::DropCommits(vec![h.clone()]))
                .danger()
                .hint("Del"),
            MenuItem::sep(),
            MenuItem::new("Checkout Revision", Act::CheckoutRevision(h.clone())),
            MenuItem::new("New Branch…", Act::NewBranchAt(h.clone())),
            MenuItem::new("New Tag…", Act::NewTagAt(h.clone())),
        ];
        if !is_head {
            items.push(MenuItem::sep());
            items.push(MenuItem::new(
                "Reset Current Branch to Here (soft)",
                Act::ResetTo(h.clone(), "soft"),
            ));
            items.push(MenuItem::new(
                "Reset Current Branch to Here (mixed)",
                Act::ResetTo(h.clone(), "mixed"),
            ));
            items.push(
                MenuItem::new(
                    "Reset Current Branch to Here (hard)",
                    Act::ResetTo(h, "hard"),
                )
                .danger(),
            );
        }
        items
    }

    /// Selected commits, newest first (log order).
    pub fn selected_commits(&self) -> Vec<String> {
        if self.log_selected.len() <= 1 {
            return self.log_sel.iter().cloned().collect();
        }
        self.snap
            .commits
            .iter()
            .filter(|c| self.log_selected.contains(&c.hash))
            .map(|c| c.hash.clone())
            .collect()
    }

    pub fn multi_commit_menu_items(&self, hashes: Vec<String>) -> Vec<MenuItem> {
        let n = hashes.len();
        let oldest = hashes.last().cloned().unwrap_or_default();
        vec![
            MenuItem::header(format!("{n} commits selected")),
            MenuItem::new("Copy Revision Numbers", Act::CopyHashes(hashes.clone()))
                .hint("Ctrl+Shift+C"),
            MenuItem::sep(),
            MenuItem::new(
                format!("Cherry-Pick {n} Commits"),
                Act::CherryPickMany(hashes.clone()),
            ),
            MenuItem::new(
                format!("Revert {n} Commits"),
                Act::RevertMany(hashes.clone()),
            ),
            MenuItem::new(
                format!("Squash {n} Commits"),
                Act::SquashCommits(hashes.clone()),
            )
            .hint("Ctrl+Shift+S"),
            MenuItem::new("Interactively Rebase from Oldest…", Act::RebaseFrom(oldest)),
            MenuItem::sep(),
            MenuItem::new(format!("Drop {n} Commits…"), Act::DropCommits(hashes))
                .danger()
                .hint("Del"),
        ]
    }

    pub fn branch_menu_items(&self, name: &str, remote: bool) -> Vec<MenuItem> {
        let cur = self.snap.current();
        let n = name.to_string();
        let is_current = !remote && self.snap.head_branch.as_deref() == Some(name);
        let mut items = Vec::new();
        if !is_current {
            items.push(MenuItem::new(
                "Checkout",
                if remote {
                    Act::CheckoutRemote(n.clone())
                } else {
                    Act::Checkout(n.clone())
                },
            ));
        }
        items.push(MenuItem::new(
            format!("New Branch from ‘{name}’…"),
            Act::NewBranchFrom(n.clone()),
        ));
        if !is_current && !remote {
            items.push(MenuItem::new(
                format!("Checkout and Rebase onto ‘{cur}’"),
                Act::CheckoutAndRebase(n.clone()),
            ));
        }
        items.push(MenuItem::sep());
        if !is_current {
            items.push(MenuItem::new(
                format!("Compare with ‘{cur}’"),
                Act::Compare(n.clone()),
            ));
        }
        items.push(MenuItem::new(
            "Show Diff with Working Tree",
            Act::DiffWithWorking(n.clone()),
        ));
        if !is_current {
            items.push(MenuItem::sep());
            items.push(
                MenuItem::new(
                    format!("Rebase ‘{cur}’ onto ‘{name}’"),
                    Act::RebaseCurrentOnto(n.clone()),
                )
                .hint("→"),
            );
            items.push(
                MenuItem::new(
                    format!("Merge ‘{name}’ into ‘{cur}’"),
                    Act::MergeIntoCurrent(n.clone()),
                )
                .hint("→"),
            );
        }
        items.push(MenuItem::sep());
        if remote {
            items.push(MenuItem::new("Delete on Remote…", Act::DeleteRemoteBranch(n)).danger());
        } else {
            items.push(MenuItem::new("Push…", Act::PushBranch(n.clone())));
            items.push(MenuItem::new("Rename…", Act::RenameBranch(n.clone())));
            if !is_current {
                items.push(MenuItem::new("Delete", Act::DeleteBranch(n)).danger());
            }
        }
        items
    }

    pub fn tag_menu_items(&self, tag: &str) -> Vec<MenuItem> {
        vec![
            MenuItem::new("Checkout", Act::CheckoutRevision(tag.to_string())),
            MenuItem::new("New Branch from Tag…", Act::NewBranchFrom(tag.to_string())),
            MenuItem::new(
                format!("Merge ‘{tag}’ into ‘{}’", self.snap.current()),
                Act::MergeIntoCurrent(tag.to_string()),
            ),
            MenuItem::sep(),
            MenuItem::new("Push Tag", Act::PushTag(tag.to_string())),
            MenuItem::new("Delete Tag", Act::DeleteTag(tag.to_string())).danger(),
        ]
    }

    // ------------------------------------------------------------ chrome

    fn render_top_bar(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let repo_name = self
            .repo
            .as_ref()
            .map(|r| r.name())
            .unwrap_or_else(|| "Open repository".into());
        let op = self.snap.op();
        let branch_label = if op != OpState::None {
            format!(
                "{} · {}",
                self.snap
                    .head_branch
                    .clone()
                    .or(self.snap.rebase_head.clone())
                    .unwrap_or_else(|| "HEAD".into()),
                op.label()
            )
        } else {
            self.snap.current()
        };
        let changes = self.snap.status.len();
        let stashes = self.snap.stashes.len() + self.snap.shelves.len();
        let conflicts = self.snap.conflicts.len();

        let tab = |this: &Self,
                   id: &'static str,
                   label: &'static str,
                   t: Tab,
                   badge: Option<(usize, gpui::Hsla)>,
                   cx: &mut Context<Self>| {
            let active = this.tab == t;
            div()
                .id(id)
                .flex()
                .items_center()
                .gap(px(6.))
                .px(px(10.))
                .py(px(6.))
                .rounded(px(6.))
                .cursor_pointer()
                .text_color(if active {
                    theme::white()
                } else {
                    theme::text_muted()
                })
                .when(active, |d| d.bg(theme::active_tab()))
                .when(!active, |d| {
                    d.hover(|s| s.bg(theme::hover()).text_color(theme::text()))
                })
                .child(ui::icon(
                    match t {
                        Tab::Log => "icons/history.svg",
                        Tab::Commit => "icons/commit.svg",
                        Tab::Stash => "icons/archive.svg",
                        Tab::Rebase => "icons/rebase.svg",
                        Tab::Merge => "icons/merge.svg",
                        Tab::Conflicts => "icons/warning.svg",
                        Tab::Branches => "icons/branch.svg",
                        Tab::Settings => "icons/settings.svg",
                    },
                    13.,
                    if active {
                        theme::white()
                    } else {
                        theme::text_faint()
                    },
                ))
                .child(label)
                .when_some(badge.filter(|b| b.0 > 0), |d, (n, c)| {
                    d.child(ui::count_badge(n, c))
                })
                .on_click(cx.listener(move |this, _, window, cx| this.switch_tab(t, window, cx)))
        };

        let push_n = self.snap.ahead;
        let pull_n = self.snap.behind;
        let busy = self.busy.is_some();

        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .h(px(44.))
            .px(px(12.))
            .bg(theme::panel())
            .border_b_1()
            .border_color(theme::border())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .size(px(24.))
                            .rounded(px(6.))
                            .bg(theme::accent())
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(ui::icon("icons/logo.svg", 14., theme::white())),
                    )
                    .child(div().font_weight(gpui::FontWeight::BOLD).child("GitOne")),
            )
            .child(
                div()
                    .id("repo-button")
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .h(px(30.))
                    .px(px(10.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(theme::border_strong())
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::hover()))
                    .child(repo_name)
                    .child(ui::icon("icons/chevron-down.svg", 10., theme::text()))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, ev: &MouseDownEvent, _w, cx| {
                            let mut items: Vec<MenuItem> =
                                vec![MenuItem::header("RECENT REPOSITORIES")];
                            for p in this.settings.recent.iter().take(10) {
                                let name = p
                                    .file_name()
                                    .map(|s| s.to_string_lossy().to_string())
                                    .unwrap_or_default();
                                let current =
                                    this.repo.as_ref().map(|r| &r.root == p).unwrap_or(false);
                                items.push(
                                    MenuItem::new(name, Act::OpenRepo(p.clone()))
                                        .hint(
                                            p.parent()
                                                .map(|x| x.display().to_string())
                                                .unwrap_or_default(),
                                        )
                                        .checked(current),
                                );
                            }
                            items.push(MenuItem::sep());
                            items.push(
                                MenuItem::new("Open Repository…", Act::OpenRepoPicker)
                                    .hint("Ctrl+O"),
                            );
                            let pos = Point::new(ev.position.x - px(60.), px(40.));
                            this.open_menu(pos, items, cx);
                            cx.stop_propagation();
                        }),
                    ),
            )
            .child(
                div()
                    .id("branch-button")
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .h(px(30.))
                    .px(px(10.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(if op != OpState::None {
                        theme::orange()
                    } else if self.branch_popup {
                        theme::accent()
                    } else {
                        theme::border_strong()
                    })
                    .when(self.branch_popup, |d| d.bg(theme::selected()))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::hover()))
                    .child(ui::icon(
                        "icons/branch.svg",
                        14.,
                        if op != OpState::None {
                            theme::orange()
                        } else {
                            theme::green()
                        },
                    ))
                    .child(branch_label)
                    .child(ui::icon("icons/chevron-down.svg", 10., theme::text()))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _ev: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            if this.branch_popup {
                                this.close_overlays(window, cx);
                            } else {
                                this.menu = None;
                                this.branch_popup = true;
                                this.branch_sub = None;
                                this.branch_search.update(cx, |i, cx| i.set_text("", cx));
                                window.focus(&this.branch_search.focus_handle(cx));
                                cx.notify();
                            }
                        }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap(px(2.))
                    .ml(px(8.))
                    .child(tab(self, "tab-log", "Log", Tab::Log, None, cx))
                    .child(tab(
                        self,
                        "tab-commit",
                        "Commit",
                        Tab::Commit,
                        Some((changes, theme::accent())),
                        cx,
                    ))
                    .child(tab(
                        self,
                        "tab-stash",
                        "Stash",
                        Tab::Stash,
                        Some((stashes, theme::badge_grey())),
                        cx,
                    ))
                    .child(tab(self, "tab-rebase", "Rebase", Tab::Rebase, None, cx))
                    .child(tab(self, "tab-merge", "Merge", Tab::Merge, None, cx))
                    .child(tab(
                        self,
                        "tab-conflicts",
                        "Conflicts",
                        Tab::Conflicts,
                        Some((conflicts, theme::orange_dark())),
                        cx,
                    ))
                    .child(tab(
                        self,
                        "tab-branches",
                        "Branches",
                        Tab::Branches,
                        None,
                        cx,
                    ))
                    .child(tab(
                        self,
                        "tab-settings",
                        "Settings",
                        Tab::Settings,
                        None,
                        cx,
                    )),
            )
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    .child(
                        div()
                            .id("fetch")
                            .flex()
                            .items_center()
                            .justify_center()
                            .h(px(30.))
                            .w(px(34.))
                            .rounded(px(6.))
                            .border_1()
                            .border_color(theme::border_strong())
                            .cursor_pointer()
                            .hover(|s| s.bg(theme::hover()))
                            .child(ui::icon("icons/refresh.svg", 15., theme::text()))
                            .when(busy, |d| d.opacity(0.5))
                            .on_click(cx.listener(|this, _, _, cx| this.do_fetch(cx))),
                    )
                    .child(
                        ui::button(
                            "pull",
                            format!(
                                "Pull{}",
                                if pull_n > 0 {
                                    format!(" {pull_n}")
                                } else {
                                    String::new()
                                }
                            ),
                            Btn::Default,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.do_pull(cx))),
                    )
                    .child(
                        ui::button(
                            "push",
                            format!(
                                "Push{}",
                                if push_n > 0 {
                                    format!(" {push_n}")
                                } else {
                                    String::new()
                                }
                            ),
                            Btn::Primary,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.do_push(cx))),
                    ),
            )
    }

    fn render_status_bar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let left = if let Some(b) = &self.busy {
            // The time shows once an action takes a while.
            let secs = self.busy_since.map_or(0, |t| t.elapsed().as_secs());
            let time = if secs >= 2 {
                format!(" · {}", ui::format_secs(secs))
            } else {
                String::new()
            };
            match &self.busy_progress {
                Some((p, _)) => format!("⟳ {b} · {p}{time}"),
                None => format!("⟳ {b}…{time}"),
            }
        } else if self.loading {
            "Loading…".into()
        } else {
            match self.tab {
                Tab::Commit => {
                    let tracked = self
                        .snap
                        .status
                        .iter()
                        .filter(|f| f.status != FileStatus::Untracked)
                        .count();
                    let un = self.snap.status.len() - tracked;
                    format!(
                        "{tracked} modified file{}, {un} unversioned",
                        if tracked == 1 { "" } else { "s" }
                    )
                }
                Tab::Stash => format!(
                    "{} local changes on {}",
                    self.snap.status.len(),
                    self.snap.current()
                ),
                Tab::Log if self.log_selected.len() > 1 => {
                    format!("{} commits selected", self.log_selected.len())
                }
                _ => match &self.last_fetch {
                    Some(t) => format!("✓ Fetched at {t}"),
                    None if self.log_more => format!("{}+ commits loaded", self.snap.commits.len()),
                    None => format!("{} commits", self.snap.commits.len()),
                },
            }
        };
        let track = if self.snap.upstream.is_some() {
            format!(
                "{} ↑{} ↓{}",
                self.snap.current(),
                self.snap.ahead,
                self.snap.behind
            )
        } else {
            self.snap.current()
        };
        let crlf = self.commit_pane.read(cx).crlf();
        let _ = cx;
        let bar = self.busy.as_ref().map(|_| {
            let frac = self.busy_progress.as_ref().and_then(|(_, f)| *f);
            ui::progress_bar("status-progress", frac)
                .w(px(140.))
                .h(px(5.))
                .flex_none()
                .rounded(px(3.))
                .bg(theme::border())
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(18.))
            .h(px(24.))
            .px(px(12.))
            .bg(theme::panel())
            .border_t_1()
            .border_color(theme::border())
            .text_size(px(12.))
            .text_color(theme::text_muted())
            .children(bar)
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(left),
            )
            .child(track)
            .child(div().flex_1())
            .when_some(self.repo.as_ref(), |d, r| {
                d.child(r.root.display().to_string())
            })
            .child(
                div()
                    .id("toggle-terminal")
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .px(px(6.))
                    .rounded(px(3.))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::hover()).text_color(theme::text()))
                    .when(self.terminal_open, |d| d.text_color(theme::text()))
                    .child(ui::icon(
                        "icons/terminal.svg",
                        12.,
                        if self.terminal_open {
                            theme::text()
                        } else {
                            theme::text_muted()
                        },
                    ))
                    .child("Terminal")
                    .on_click(cx.listener(|this, _, w, cx| this.toggle_terminal(w, cx))),
            )
            .child("UTF-8")
            .child(if crlf { "CRLF" } else { "LF" })
    }

    fn render_menu(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.menu.as_ref()?;
        let items = menu.items.clone();
        let min_w = menu.min_width;
        let pos = menu.position;
        Some(
            deferred(
                anchored()
                    .position(pos)
                    .snap_to_window_with_margin(px(8.))
                    .child(render_menu_panel("ctx-menu", items, min_w, cx)),
            )
            .with_priority(2)
            .into_any_element(),
        )
    }

    fn render_toast(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = self.toast.as_ref()?;
        let lines: Vec<String> = t.message.lines().take(10).map(String::from).collect();
        Some(
            div()
                .absolute()
                .bottom(px(36.))
                .right(px(16.))
                .max_w(px(520.))
                .child(
                    div()
                        .id("toast")
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .px(px(14.))
                        .py(px(10.))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(if t.error {
                            theme::red()
                        } else {
                            theme::border_strong()
                        })
                        .bg(if t.error {
                            theme::error_bg()
                        } else {
                            theme::panel()
                        })
                        .shadow_lg()
                        .text_size(px(12.5))
                        .cursor_pointer()
                        .children(lines.into_iter().enumerate().map(|(i, l)| {
                            div()
                                .when(i == 0, |d| d.font_weight(gpui::FontWeight::MEDIUM))
                                .when(i > 0, |d| {
                                    d.font_family(theme::MONO_FONT)
                                        .text_size(px(11.5))
                                        .text_color(theme::text_muted())
                                })
                                .child(l)
                        }))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toast = None;
                            cx.notify();
                        })),
                )
                .into_any_element(),
        )
    }

    fn render_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let modal = self.modal.as_ref()?;
        let body: AnyElement = match modal {
            Modal::Input {
                title,
                message,
                input,
                confirm,
                flags,
                ..
            } => {
                let flags = flags.clone();
                div()
                    .w(px(460.))
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .p(px(20.))
                    .child(
                        div()
                            .text_size(px(16.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(title.clone()),
                    )
                    .when_some(message.clone(), |d, m| {
                        d.child(div().text_color(theme::text_muted()).child(m))
                    })
                    .child(input.clone())
                    .children(flags.into_iter().enumerate().map(|(i, (label, on))| {
                        div()
                            .id(("flag", i))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .cursor_pointer()
                            .child(ui::checkbox(("flagbox", i), on))
                            .child(label)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(Modal::Input { flags, .. }) = &mut this.modal {
                                    if let Some(f) = flags.get_mut(i) {
                                        f.1 = !f.1;
                                    }
                                }
                                cx.notify();
                            }))
                    }))
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(8.))
                            .mt(px(4.))
                            .child(
                                ui::button("modal-cancel", "Cancel", Btn::Default).on_click(
                                    cx.listener(|this, _, w, cx| this.close_overlays(w, cx)),
                                ),
                            )
                            .child(
                                ui::button("modal-ok", confirm.clone(), Btn::Primary).on_click(
                                    cx.listener(|this, _, w, cx| this.confirm_modal(w, cx)),
                                ),
                            ),
                    )
                    .into_any_element()
            }
            Modal::Confirm {
                title,
                message,
                confirm,
                danger,
                ..
            } => div()
                .w(px(440.))
                .flex()
                .flex_col()
                .gap(px(12.))
                .p(px(20.))
                .child(
                    div()
                        .text_size(px(16.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(title.clone()),
                )
                .child(div().text_color(theme::text_muted()).child(message.clone()))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.))
                        .mt(px(4.))
                        .child(
                            ui::button("modal-cancel", "Cancel", Btn::Default)
                                .on_click(cx.listener(|this, _, w, cx| this.close_overlays(w, cx))),
                        )
                        .child(
                            ui::button(
                                "modal-ok",
                                confirm.clone(),
                                if *danger { Btn::Danger } else { Btn::Primary },
                            )
                            .when(*danger, |b| b.bg(theme::error_bg()))
                            .on_click(cx.listener(|this, _, w, cx| this.confirm_modal(w, cx))),
                        ),
                )
                .into_any_element(),
            Modal::Diff { .. } => self.render_diff_modal(window, cx),
            Modal::Shortcuts => render_shortcuts(cx),
            Modal::Syntax { .. } => self.render_syntax_modal(cx),
            Modal::SmartCheckout { .. } => self.render_smart_checkout_modal(cx),
        };
        Some(
            div()
                .id("modal-overlay")
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(theme::overlay())
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, w, cx| this.close_overlays(w, cx)),
                )
                .child(
                    div()
                        .id("modal")
                        .bg(theme::panel())
                        .border_1()
                        .border_color(theme::border_strong())
                        .rounded(px(10.))
                        .shadow_lg()
                        .text_size(px(13.))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(body),
                )
                .into_any_element(),
        )
    }

    fn render_diff_modal(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(Modal::Diff {
            title,
            files,
            selected,
            diff,
            unified,
            ..
        }) = &self.modal
        else {
            return div().into_any_element();
        };
        let selected = *selected;
        let unified = *unified;
        let files = files.clone();
        let file_path = files
            .get(selected)
            .map(|f| f.path.clone())
            .unwrap_or_default();
        let d = diff.clone().unwrap_or_default();
        div()
            .w(px(1180.))
            .h(px(720.))
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .h(px(46.))
                    .px(px(16.))
                    .border_b_1()
                    .border_color(theme::border())
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(title.clone()),
                    )
                    .child(div().flex_1())
                    .child(self.render_diff_mode_switch(unified, true, cx))
                    .child(
                        ui::icon_button("popout-diff", "icons/popout.svg")
                            .tooltip(ui::tooltip("Open in a separate window"))
                            .on_click(cx.listener(|this, _, w, cx| {
                                let Some(Modal::Diff {
                                    files,
                                    selected,
                                    from,
                                    to,
                                    ..
                                }) = &this.modal
                                else {
                                    return;
                                };
                                let Some(f) = files.get(*selected) else {
                                    return;
                                };
                                use crate::views::diff_pane::DiffSource;
                                let src = if from == "<commit>" {
                                    DiffSource::Commit {
                                        rev: to.clone().unwrap_or_else(|| "HEAD".into()),
                                        path: f.path.clone(),
                                    }
                                } else {
                                    DiffSource::Revs {
                                        from: from.clone(),
                                        to: to.clone(),
                                        path: f.path.clone(),
                                    }
                                };
                                this.close_overlays(w, cx);
                                this.open_diff_window(src, cx);
                            })),
                    )
                    .child(
                        ui::icon_button("close-diff", "icons/close.svg")
                            .on_click(cx.listener(|this, _, w, cx| this.close_overlays(w, cx))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id("diff-modal-files")
                            .w(px(280.))
                            .flex_none()
                            .border_r_1()
                            .border_color(theme::border())
                            .overflow_y_scroll()
                            .p(px(6.))
                            .children(files.iter().enumerate().map(|(i, f)| {
                                let (name, dir) = ui::split_path(&f.path);
                                div()
                                    .id(("dmf", i))
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .px(px(8.))
                                    .h(px(26.))
                                    .rounded(px(4.))
                                    .cursor_pointer()
                                    .when(i == selected, |d| d.bg(theme::selected()))
                                    .when(i != selected, |d| d.hover(|s| s.bg(theme::hover())))
                                    .child(
                                        div()
                                            .w(px(10.))
                                            .font_family(theme::MONO_FONT)
                                            .text_size(px(12.))
                                            .text_color(ui::status_color(f.status))
                                            .child(f.status.letter()),
                                    )
                                    .child(
                                        div()
                                            .text_color(ui::status_color(f.status))
                                            .whitespace_nowrap()
                                            .child(name),
                                    )
                                    .child(
                                        div()
                                            .text_color(theme::text_faint())
                                            .text_size(px(12.))
                                            .whitespace_nowrap()
                                            .overflow_hidden()
                                            .child(dir),
                                    )
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(Modal::Diff { selected, .. }) = &mut this.modal
                                        {
                                            *selected = i;
                                        }
                                        this.load_modal_diff(cx);
                                    }))
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .h(px(34.))
                                    .px(px(12.))
                                    .border_b_1()
                                    .border_color(theme::border())
                                    .font_family(theme::MONO_FONT)
                                    .text_size(px(12.5))
                                    .child(file_path)
                                    .child(
                                        div()
                                            .text_color(theme::green())
                                            .child(format!("+{}", d.added)),
                                    )
                                    .child(
                                        div()
                                            .text_color(theme::red())
                                            .child(format!("−{}", d.removed)),
                                    ),
                            )
                            .child(crate::views::diff_view::render_diff(
                                &d,
                                unified,
                                "Before",
                                "After",
                                "diff-modal-body",
                            )),
                    ),
            )
            .into_any_element()
    }

    pub fn render_diff_mode_switch(
        &self,
        unified: bool,
        modal: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let seg = |id: &'static str, label: &'static str, active: bool| {
            div()
                .id(id)
                .px(px(10.))
                .h(px(26.))
                .flex()
                .items_center()
                .rounded(px(5.))
                .cursor_pointer()
                .text_color(if active {
                    theme::white()
                } else {
                    theme::text()
                })
                .when(active, |d| d.bg(theme::active_tab()))
                .child(label)
        };
        div()
            .flex()
            .p(px(1.))
            .rounded(px(6.))
            .border_1()
            .border_color(theme::border_strong())
            .child(
                seg("mode-split", "Side-by-side", !unified).on_click(cx.listener(
                    move |this, _, _, cx| {
                        if modal {
                            if let Some(Modal::Diff { unified, .. }) = &mut this.modal {
                                *unified = false;
                            }
                        } else {
                            this.diff_unified = false;
                        }
                        cx.notify();
                    },
                )),
            )
            .child(
                seg("mode-unified", "Unified", unified).on_click(cx.listener(
                    move |this, _, _, cx| {
                        if modal {
                            if let Some(Modal::Diff { unified, .. }) = &mut this.modal {
                                *unified = true;
                            }
                        } else {
                            this.diff_unified = true;
                        }
                        cx.notify();
                    },
                )),
            )
    }

    fn render_empty(&mut self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_1()
            .items_center()
            .justify_center()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(14.))
                    .child(ui::icon("icons/folder.svg", 40., theme::text_faint()))
                    .child(
                        div()
                            .text_size(px(18.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("No repository open"),
                    )
                    .child(
                        div()
                            .text_color(theme::text_muted())
                            .child("Open a folder that contains a Git repository."),
                    )
                    .child(
                        ui::button("open-repo", "Open Repository…", Btn::Primary).on_click(
                            cx.listener(|this, _, w, cx| this.dispatch(Act::OpenRepoPicker, w, cx)),
                        ),
                    )
                    .children(
                        self.settings
                            .recent
                            .iter()
                            .take(6)
                            .enumerate()
                            .map(|(i, p)| {
                                let p2 = p.clone();
                                ui::link(("recent", i), p.display().to_string()).on_click(
                                    cx.listener(move |this, _, w, cx| {
                                        this.open_repo(p2.clone(), w, cx, true)
                                    }),
                                )
                            }),
                    ),
            )
            .into_any_element()
    }
}

pub fn render_menu_panel(
    id: &'static str,
    items: Vec<MenuItem>,
    min_w: f32,
    cx: &mut Context<Workspace>,
) -> impl IntoElement {
    div()
        .id(id)
        .min_w(px(min_w))
        .max_w(px(460.))
        .py(px(6.))
        .bg(theme::panel())
        .border_1()
        .border_color(theme::border_strong())
        .rounded(px(8.))
        .shadow_lg()
        .text_size(px(13.))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .children(items.into_iter().enumerate().map(|(i, item)| {
            if item.separator {
                return div()
                    .h(px(1.))
                    .my(px(5.))
                    .mx(px(10.))
                    .bg(theme::border())
                    .into_any_element();
            }
            let Some(act) = item.act.clone() else {
                return div()
                    .px(px(14.))
                    .pt(px(6.))
                    .pb(px(4.))
                    .text_size(px(11.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(theme::text_muted())
                    .child(item.label)
                    .into_any_element();
            };
            div()
                .id(("menu-item", i))
                .flex()
                .items_center()
                .gap(px(10.))
                .mx(px(6.))
                .px(px(10.))
                .h(px(28.))
                .rounded(px(5.))
                .cursor_pointer()
                .hover(|s| s.bg(theme::selected()))
                .text_color(if item.danger {
                    theme::red()
                } else {
                    theme::text()
                })
                .child(
                    div()
                        .w(px(14.))
                        .flex()
                        .flex_none()
                        .justify_center()
                        .when(item.checked, |d| {
                            d.child(ui::icon("icons/check.svg", 11., theme::text()))
                        })
                        .when(!item.checked, |d| {
                            d.when_some(act_icon(&act), |d, name| {
                                d.child(ui::icon(
                                    name,
                                    13.,
                                    if item.danger {
                                        theme::red()
                                    } else {
                                        theme::text_muted()
                                    },
                                ))
                            })
                        }),
                )
                .child(div().whitespace_nowrap().child(item.label.clone()))
                .child(div().flex_1())
                .when_some(item.hint.clone(), |d, h| {
                    d.child(
                        div()
                            .text_size(px(11.5))
                            .text_color(if h == "→" {
                                theme::blue()
                            } else {
                                theme::text_faint()
                            })
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .max_w(px(220.))
                            .child(h),
                    )
                })
                .on_click(
                    cx.listener(move |this, _, window, cx| this.dispatch(act.clone(), window, cx)),
                )
                .into_any_element()
        }))
}

/// The icon of a menu action. Choices in a list (a branch to filter by, a
/// font…) have none, so the list stays easy to scan.
fn act_icon(act: &Act) -> Option<&'static str> {
    Some(match act {
        Act::CopyHash(_) | Act::CopyHashes(_) => "icons/copy.svg",
        Act::CheckoutRevision(_)
        | Act::Checkout(_)
        | Act::CheckoutRemote(_)
        | Act::PromptCheckoutRevision => "icons/checkout.svg",
        Act::NewBranchAt(_) | Act::NewBranchFrom(_) | Act::PromptNewBranch => {
            "icons/branch-plus.svg"
        }
        Act::NewTagAt(_) => "icons/tag.svg",
        Act::CherryPick(_) | Act::CherryPickMany(_) => "icons/cherry.svg",
        Act::Revert(_) | Act::RevertMany(_) => "icons/revert.svg",
        Act::EditMessage(_) | Act::RenameBranch(_) => "icons/edit.svg",
        Act::RebaseFrom(_) | Act::RebaseCurrentOnto(_) | Act::CheckoutAndRebase(_) => {
            "icons/rebase.svg"
        }
        Act::ResetTo(..) => "icons/reset.svg",
        Act::ShowCommitDiff(..) | Act::DiffWithWorking(_) => "icons/diff.svg",
        Act::SquashCommits(_) => "icons/squash.svg",
        Act::DropCommits(_)
        | Act::DeleteBranch(_)
        | Act::DeleteRemoteBranch(_)
        | Act::DeleteTag(_) => "icons/trash.svg",
        Act::DiscardFiles(_) => "icons/undo.svg",
        Act::Compare(_) => "icons/compare.svg",
        Act::MergeIntoCurrent(_) => "icons/merge.svg",
        Act::PushBranch(_) | Act::PushTag(_) => "icons/push.svg",
        Act::PromptPathFilter => "icons/filter.svg",
        Act::ClearPathFilter => "icons/close.svg",
        Act::OpenRepoPicker => "icons/folder-open.svg",
        Act::PromptStash => "icons/archive.svg",
        Act::PromptShelve => "icons/inbox.svg",
        Act::ExpandUntracked(_) => "icons/list.svg",
        Act::CollapseUntracked(_) => "icons/folder.svg",
        Act::SetLogBranch(_)
        | Act::SetLogAuthor(_)
        | Act::SetLogSince(..)
        | Act::OpenRepo(_)
        | Act::SetRebaseAction(..)
        | Act::SetRebaseOnto(_)
        | Act::SetMergeBranch(_)
        | Act::SetUiFont(_)
        | Act::SetConfig(..) => return None,
    })
}

fn render_shortcuts(cx: &mut Context<Workspace>) -> AnyElement {
    let mut body = div()
        .id("shortcuts")
        .flex()
        .flex_col()
        .max_h(px(620.))
        .overflow_y_scroll()
        .px(px(20.))
        .pb(px(16.));
    let mut last = "";
    for (i, (keys, what, place)) in SHORTCUTS.iter().enumerate() {
        if *place != last {
            last = place;
            body = body.child(
                div()
                    .pt(px(12.))
                    .pb(px(4.))
                    .child(ui::section_label(place.to_uppercase())),
            );
        }
        body = body.child(
            div()
                .id(("shortcut", i))
                .flex()
                .items_center()
                .gap(px(16.))
                .h(px(26.))
                .child(
                    div().w(px(190.)).flex_none().child(
                        div()
                            .px(px(6.))
                            .py(px(1.))
                            .rounded(px(4.))
                            .bg(theme::input_bg())
                            .border_1()
                            .border_color(theme::border())
                            .font_family(theme::MONO_FONT)
                            .text_size(px(12.))
                            .text_color(theme::text())
                            .child(*keys),
                    ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_color(theme::text_muted())
                        .child(*what),
                ),
        );
    }
    div()
        .w(px(780.))
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .items_center()
                .h(px(48.))
                .px(px(20.))
                .border_b_1()
                .border_color(theme::border())
                .child(
                    div()
                        .flex_1()
                        .text_size(px(16.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child("Keyboard Shortcuts"),
                )
                .child(
                    ui::icon_button("shortcuts-close", "icons/close.svg")
                        .on_click(cx.listener(|this, _, w, cx| this.close_overlays(w, cx))),
                ),
        )
        .child(body)
        .into_any_element()
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content: AnyElement = if self.repo.is_none() {
            self.render_empty(cx)
        } else {
            match self.tab {
                Tab::Log => self.render_log(window, cx),
                Tab::Commit => self.render_commit(window, cx),
                Tab::Stash => self.render_stash(window, cx),
                Tab::Rebase => self.render_rebase(window, cx),
                Tab::Merge => self.render_merge(window, cx),
                Tab::Conflicts => self.render_conflicts(window, cx),
                Tab::Branches => self.render_branches_page(window, cx),
                Tab::Settings => self.render_settings(window, cx),
            }
        };
        let overlay_open = self.menu.is_some() || self.branch_popup;
        let branch_popup = if self.branch_popup {
            Some(self.render_branch_popup(window, cx))
        } else {
            None
        };
        let menu = self.render_menu(cx);
        let modal = self.render_modal(window, cx);
        let toast = self.render_toast(cx);
        let top = self.render_top_bar(window, cx);
        let status = self.render_status_bar(cx);
        let terminal = self.render_terminal_panel(cx);
        // A thin line under the toolbar while an action runs.
        let top_line = self.busy.as_ref().map(|_| {
            let frac = self.busy_progress.as_ref().and_then(|(_, f)| *f);
            ui::progress_bar("top-progress", frac)
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .h(px(2.))
        });

        div()
            .id("workspace")
            .key_context("Workspace")
            .track_focus(&self.focus)
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(theme::bg())
            .text_color(theme::text())
            .font_family(theme::ui_font())
            .text_size(px(13.))
            .on_action(cx.listener(|this, _: &Refresh, _, cx| this.reload(cx)))
            .on_action(cx.listener(|this, _: &Fetch, _, cx| this.do_fetch(cx)))
            .on_action(cx.listener(|this, _: &CloseOverlay, w, cx| {
                let had_overlay = this.menu.is_some() || this.modal.is_some() || this.branch_popup;
                if !had_overlay && this.log_selected.len() > 1 {
                    this.log_selected = this.log_sel.iter().cloned().collect();
                }
                this.close_overlays(w, cx)
            }))
            .on_action(cx.listener(|this, _: &OpenRepository, w, cx| {
                this.dispatch(Act::OpenRepoPicker, w, cx)
            }))
            .on_action(cx.listener(|this, _: &TabLog, w, cx| this.switch_tab(Tab::Log, w, cx)))
            .on_action(
                cx.listener(|this, _: &TabCommit, w, cx| this.switch_tab(Tab::Commit, w, cx)),
            )
            .on_action(cx.listener(|this, _: &TabStash, w, cx| this.switch_tab(Tab::Stash, w, cx)))
            .on_action(
                cx.listener(|this, _: &TabRebase, w, cx| this.switch_tab(Tab::Rebase, w, cx)),
            )
            .on_action(cx.listener(|this, _: &TabMerge, w, cx| this.switch_tab(Tab::Merge, w, cx)))
            .on_action(
                cx.listener(|this, _: &TabConflicts, w, cx| this.switch_tab(Tab::Conflicts, w, cx)),
            )
            .on_action(
                cx.listener(|this, _: &TabBranches, w, cx| this.switch_tab(Tab::Branches, w, cx)),
            )
            .on_action(
                cx.listener(|this, _: &TabSettings, w, cx| this.switch_tab(Tab::Settings, w, cx)),
            )
            .on_action(cx.listener(|_, _: &Quit, _, cx| cx.quit()))
            .on_action(cx.listener(|this, _: &ToggleTerminal, w, cx| this.toggle_terminal(w, cx)))
            .on_action(cx.listener(|this, _: &Pull, _, cx| this.do_pull(cx)))
            .on_action(cx.listener(|this, _: &Push, _, cx| this.do_push(cx)))
            .on_action(
                cx.listener(|this, _: &NewBranch, w, cx| {
                    this.dispatch(Act::PromptNewBranch, w, cx)
                }),
            )
            .on_action(
                cx.listener(|this, _: &StashChanges, w, cx| this.dispatch(Act::PromptStash, w, cx)),
            )
            .on_action(
                cx.listener(|this, _: &RollbackSelected, w, cx| this.rollback_checked(w, cx)),
            )
            .on_action(cx.listener(|this, _: &BranchPopup, w, cx| {
                this.menu = None;
                this.modal = None;
                this.branch_popup = true;
                this.branch_sub = None;
                this.branch_search.update(cx, |i, cx| i.set_text("", cx));
                w.focus(&this.branch_search.focus_handle(cx));
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &CheckSyntax, w, cx| {
                this.close_overlays(w, cx);
                this.refresh_syntax(crate::views::syntax::After::ShowResults, cx);
            }))
            .on_action(cx.listener(|this, _: &ShowShortcuts, w, cx| {
                this.close_overlays(w, cx);
                this.modal = Some(Modal::Shortcuts);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &FocusFilter, w, cx| {
                let input = match this.tab {
                    Tab::Commit => Some(this.commit_filter.clone()),
                    Tab::Branches => Some(this.branch_page_search.clone()),
                    Tab::Log => Some(this.search.clone()),
                    _ => None,
                };
                if let Some(i) = input {
                    w.focus(&i.focus_handle(cx));
                    i.update(cx, |i, cx| i.select_all_text(cx));
                }
            }))
            .on_mouse_move(cx.listener(|this, ev: &gpui::MouseMoveEvent, _, cx| {
                if let Some((split, start, value)) = this.dragging {
                    if ev.pressed_button != Some(MouseButton::Left) {
                        this.end_drag();
                        cx.notify();
                        return;
                    }
                    this.drag_to(split, start, value, ev.position, cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.dragging.is_some() {
                        this.end_drag();
                        cx.notify();
                    }
                }),
            )
            .when(self.dragging.is_some(), |d| {
                let vertical = matches!(
                    self.dragging,
                    Some((Split::CommitMsg | Split::Terminal, _, _))
                );
                d.cursor(if vertical {
                    gpui::CursorStyle::ResizeUpDown
                } else {
                    gpui::CursorStyle::ResizeLeftRight
                })
            })
            .child(top)
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(content)
                    .children(top_line),
            )
            .children(terminal)
            .child(status)
            .when(overlay_open, |d| {
                d.child(
                    div()
                        .id("overlay-catcher")
                        .absolute()
                        .inset_0()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, w, cx| this.close_overlays(w, cx)),
                        )
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(|this, _, w, cx| this.close_overlays(w, cx)),
                        ),
                )
            })
            .children(branch_popup)
            .children(menu)
            .children(modal)
            .children(toast)
    }
}
