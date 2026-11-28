#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod address;
mod adblock;
mod focus;
mod storage;

#[cfg(target_os = "macos")]
use objc2::rc::Retained;
#[cfg(target_os = "macos")]
use objc2_app_kit::NSWorkspace;
#[cfg(target_os = "macos")]
use objc2_foundation::NSProgress;
#[cfg(target_os = "macos")]
use objc2_foundation::{NSArray, NSString, NSURL};
use serde::{Deserialize, Serialize};
use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    collections::HashSet,
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};
#[cfg(target_os = "macos")]
use std::collections::HashMap;
#[cfg(target_os = "windows")]
use wry::{WebContext, WebViewBuilderExtWindows};
use storage::{Bookmark, Preferences, Theme};
use tao::{
    dpi::{LogicalPosition, LogicalSize},
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    window::{Window, WindowBuilder},
};
use wry::{NewWindowResponse, PageLoadEvent, PermissionResponse, Rect, WebView, WebViewBuilder};

const CHROME_HEIGHT: f64 = 102.0;
const TOOLBAR: &str = include_str!("../ui/toolbar.html");
const HOME: &str = include_str!("../ui/home.html");
const HOME_URL: &str = "current://home/";
const TOOLBAR_URL: &str = "current://toolbar/";
#[cfg(target_os = "windows")]
const HOME_ORIGIN: &str = "https://current.home/";
#[cfg(not(target_os = "windows"))]
const HOME_ORIGIN: &str = HOME_URL;
#[cfg(target_os = "windows")]
const TOOLBAR_ORIGIN: &str = "https://current.toolbar/";
#[cfg(not(target_os = "windows"))]
const TOOLBAR_ORIGIN: &str = TOOLBAR_URL;
const SHORTCUTS: &str = "document.addEventListener('keydown', function(e) { if ((e.metaKey || e.ctrlKey) && !e.altKey && e.key.toLowerCase() === 'l') { e.preventDefault(); window.ipc.postMessage(JSON.stringify({action:'focus'})); } }); window.addEventListener('hashchange', () => window.ipc.postMessage(JSON.stringify({action:'location',value:location.href})));";

#[derive(Debug, Deserialize)]
struct Command {
    action: String,
    #[serde(default)]
    value: String,
}

enum BrowserEvent {
    Command(Command),
    Location {
        id: u64,
        url: String,
    },
    Load {
        id: u64,
        url: String,
        loading: bool,
    },
    Title {
        id: u64,
        title: String,
    },
    Open(String),
    Blocked(String),
    DownloadStarted {
        id: u64,
        url: String,
        path: PathBuf,
    },
    DownloadFinished {
        id: u64,
        url: String,
        path: Option<PathBuf>,
        success: bool,
    },
    #[cfg(target_os = "windows")]
    DownloadProgress { path: PathBuf, received: u64, total: Option<u64> },
}

#[derive(Serialize)]
struct TabInfo {
    id: u64,
    title: String,
    url: String,
    loading: bool,
}
struct Tab {
    info: TabInfo,
    view: WebView,
}

#[derive(Clone, Serialize)]
struct Download {
    tab_id: u64,
    url: String,
    name: String,
    path: String,
    status: String,
    received: Option<u64>,
    total: Option<u64>,
}

#[derive(Serialize)]
struct UiState<'a> {
    tabs: Vec<&'a TabInfo>,
    active: u64,
    theme: &'a Theme,
    bookmarks: &'a [Bookmark],
    downloads: &'a [Download],
    panel: &'a str,
    error: &'a str,
    focus_enabled: bool,
    blocked_sites: &'a [String],
    adblock_enabled: bool,
    platform: &'static str,
}

struct Browser {
    window: Window,
    toolbar: WebView,
    #[cfg(target_os = "windows")]
    context: WebContext,
    proxy: EventLoopProxy<BrowserEvent>,
    tabs: Vec<Tab>,
    active: u64,
    next_id: u64,
    panel: String,
    prefs: Preferences,
    preferences_path: Option<PathBuf>,
    preferences_writable: bool,
    downloads: Vec<Download>,
    error: String,
    used_paths: Rc<RefCell<HashSet<PathBuf>>>,
    focus_policy: Rc<RefCell<(bool, Vec<String>)>>,
    adblock_enabled: Rc<Cell<bool>>,
    #[cfg(target_os = "macos")]
    progress: Rc<RefCell<HashMap<PathBuf, Retained<NSProgress>>>>,
}

fn bounds(width: f64, height: f64, top: f64) -> Rect {
    Rect {
        position: LogicalPosition::new(0.0, top).into(),
        size: LogicalSize::new(width.max(1.0), height.max(1.0)).into(),
    }
}
fn display_url(url: &str) -> String {
    if url == "about:blank" || url == HOME_URL || url == HOME_ORIGIN {
        String::new()
    } else {
        url.to_owned()
    }
}
fn internal_response(
    content: &'static str,
    expected_host: &'static str,
    request: http::Request<Vec<u8>>,
) -> http::Response<Cow<'static, [u8]>> {
    if request.uri().host() == Some(expected_host) && request.uri().path() == "/" {
        http::Response::builder().header("content-type", "text/html; charset=utf-8")
            .header("content-security-policy", "default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; base-uri 'none'; form-action 'none'")
            .header("cache-control", "no-store")
            .body(Cow::Borrowed(content.as_bytes())).expect("valid internal response")
    } else {
        http::Response::builder()
            .status(404)
            .body(Cow::Borrowed(&b"Not found"[..]))
            .expect("valid error response")
    }
}
fn safe_http(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|u| {
        matches!(u.scheme(), "http" | "https")
            && u.host_str().is_some()
            && u.username().is_empty()
            && u.password().is_none()
    })
}

impl Browser {
    fn content_bounds(&self) -> Rect {
        let size = self
            .window
            .inner_size()
            .to_logical::<f64>(self.window.scale_factor());
        bounds(size.width, size.height - CHROME_HEIGHT, CHROME_HEIGHT)
    }
    fn active_tab(&self) -> Option<&Tab> {
        self.tabs.iter().find(|tab| tab.info.id == self.active)
    }
    fn tab_mut(&mut self, id: u64) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|tab| tab.info.id == id)
    }

    fn new_tab(&mut self, url: Option<String>) -> wry::Result<()> {
        let id = self.next_id;
        self.next_id += 1;
        let ipc = self.proxy.clone();
        let load = self.proxy.clone();
        let title = self.proxy.clone();
        let popup = self.proxy.clone();
        let download_start = self.proxy.clone();
        let download_finish = self.proxy.clone();
        #[cfg(target_os = "windows")]
        let download_progress = self.proxy.clone();
        let used_paths = self.used_paths.clone();
        let navigation = self.proxy.clone();
        let focus_policy = self.focus_policy.clone();
        let popup_policy = self.focus_policy.clone();
        #[cfg(target_os = "macos")]
        let progress = self.progress.clone();
        let content_bounds = self.content_bounds();
        #[cfg(target_os = "windows")]
        let builder = WebViewBuilder::new_with_web_context(&mut self.context).with_https_scheme(true);
        #[cfg(not(target_os = "windows"))]
        let builder = WebViewBuilder::new();
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        let builder = builder.with_resource_blocker(adblock::HOSTS.iter().map(|host| (*host).to_owned()).collect(), adblock::rules_json(), self.adblock_enabled.clone());
        let builder = builder
            .with_custom_protocol("current".into(), |_, request| {
                internal_response(HOME, "home", request)
            })
            .with_url(HOME_URL)
            .with_devtools(false)
            .with_permission_handler(|_| PermissionResponse::Deny)
            .with_bounds(content_bounds)
            .with_visible(false)
            .with_initialization_script(SHORTCUTS)
            .with_navigation_handler(move |url| {
                if url == HOME_URL || url == HOME_ORIGIN || url == "about:blank" {
                    return true;
                }
                if !safe_http(&url) {
                    return false;
                }
                let policy = focus_policy.borrow();
                if policy.0 && focus::matches(&url, &policy.1) {
                    let _ = navigation.send_event(BrowserEvent::Blocked(url));
                    false
                } else {
                    true
                }
            })
            .with_ipc_handler(move |request| {
                if request.body().len() > 16_384 {
                    return;
                }
                if let Ok(command) = serde_json::from_str::<Command>(request.body()) {
                    if command.action == "location" && command.value == request.uri().to_string() {
                        let _ = ipc.send_event(BrowserEvent::Location {
                            id,
                            url: command.value,
                        });
                    } else if command.action == "focus"
                        || (*request.uri() == HOME_ORIGIN && command.action == "navigate")
                    {
                        let _ = ipc.send_event(BrowserEvent::Command(command));
                    }
                }
            })
            .with_on_page_load_handler(move |event, url| {
                let _ = load.send_event(BrowserEvent::Load {
                    id,
                    url,
                    loading: matches!(event, PageLoadEvent::Started),
                });
            })
            .with_document_title_changed_handler(move |value| {
                let _ = title.send_event(BrowserEvent::Title { id, title: value });
            })
            .with_new_window_req_handler(move |url, _| {
                let policy = popup_policy.borrow();
                let event = if policy.0 && focus::matches(&url, &policy.1) {
                    BrowserEvent::Blocked(url)
                } else {
                    BrowserEvent::Open(url)
                };
                let _ = popup.send_event(event);
                NewWindowResponse::Deny
            })
            .with_download_started_handler(move |url, path| {
                if !safe_http(&url) {
                    return false;
                }
                if !path.is_absolute() {
                    return false;
                }
                if let Some(download_dir) = dirs::download_dir() {
                    let Some(filename) = path.file_name() else {
                        return false;
                    };
                    let name = filename.to_string_lossy();
                    if name.starts_with('.')
                        || name.contains('/')
                        || name.contains('\\')
                        || name.chars().any(char::is_control)
                    {
                        return false;
                    }
                    *path = download_dir.join(filename);
                } else {
                    return false;
                }
                let original = path.clone();
                let stem = original
                    .file_stem()
                    .and_then(|v| v.to_str())
                    .unwrap_or("download");
                let extension = original
                    .extension()
                    .and_then(|v| v.to_str())
                    .map(|v| format!(".{v}"))
                    .unwrap_or_default();
                let mut number = 1;
                let mut used = used_paths.borrow_mut();
                while path.exists() || used.contains(path) {
                    path.set_file_name(format!("{stem} ({number}){extension}"));
                    number += 1;
                }
                used.insert(path.clone());
                let _ = download_start.send_event(BrowserEvent::DownloadStarted {
                    id,
                    url,
                    path: path.clone(),
                });
                true
            })
            .with_download_completed_handler(move |url, path, success| {
                let _ = download_finish.send_event(BrowserEvent::DownloadFinished {
                    id,
                    url,
                    path,
                    success,
                });
            })
            ;
        #[cfg(target_os = "macos")]
        let builder = builder.with_download_progress_handler(move |path, native| {
            progress.borrow_mut().insert(path, native);
        });
        #[cfg(target_os = "windows")]
        let builder = builder.with_download_progress_windows_handler(move |path, received, total| {
            let _ = download_progress.send_event(BrowserEvent::DownloadProgress { path, received, total });
        });
        let view = builder.build_as_child(&self.window)?;
        self.tabs.push(Tab {
            info: TabInfo {
                id,
                title: "New tab".into(),
                url: String::new(),
                loading: false,
            },
            view,
        });
        self.select_tab(id);
        if let Some(url) = url {
            self.navigate(&url);
        } else {
            self.apply_home_theme(id);
        }
        Ok(())
    }

    fn select_tab(&mut self, id: u64) {
        if !self.tabs.iter().any(|tab| tab.info.id == id) {
            return;
        }
        self.active = id;
        self.panel.clear();
        self.layout();
        if let Some(tab) = self.active_tab() {
            let _ = tab.view.focus();
        }
    }
    fn close_tab(&mut self, id: u64) {
        let Some(index) = self.tabs.iter().position(|tab| tab.info.id == id) else {
            return;
        };
        if self
            .downloads
            .iter()
            .any(|download| download.tab_id == id && download.status == "downloading")
        {
            self.error = "Wait for this tab's downloads to finish before closing it.".into();
            return;
        }
        self.error.clear();
        if self.tabs.len() == 1 {
            // Keep a browser window open when the last tab is closed.
            if let Err(error) = self.new_tab(None) {
                self.error = format!("Could not create a tab: {error}");
                return;
            }
        }
        self.tabs.remove(index);
        if self.active == id {
            let next = index.min(self.tabs.len() - 1);
            self.active = self.tabs[next].info.id;
        }
        self.layout();
        if let Some(tab) = self.active_tab() {
            let _ = tab.view.focus();
        }
    }
    fn layout(&self) {
        let size = self
            .window
            .inner_size()
            .to_logical::<f64>(self.window.scale_factor());
        let chrome_height = if self.panel.is_empty() {
            CHROME_HEIGHT
        } else {
            size.height
        };
        let _ = self
            .toolbar
            .set_bounds(bounds(size.width, chrome_height, 0.0));
        for tab in &self.tabs {
            let visible = tab.info.id == self.active && self.panel.is_empty();
            let _ = tab.view.set_bounds(self.content_bounds());
            let _ = tab.view.set_visible(visible);
        }
    }
    fn publish(&self) {
        let state = UiState {
            tabs: self.tabs.iter().map(|tab| &tab.info).collect(),
            active: self.active,
            theme: &self.prefs.theme,
            bookmarks: &self.prefs.bookmarks,
            downloads: &self.downloads,
            panel: &self.panel,
            error: &self.error,
            focus_enabled: self.prefs.focus_enabled,
            blocked_sites: &self.prefs.blocked_sites,
            adblock_enabled: self.prefs.adblock_enabled,
            platform: if cfg!(target_os = "macos") { "macos" } else { "windows" },
        };
        if let Ok(json) = serde_json::to_string(&state) {
            let _ = self.toolbar.evaluate_script(&format!(
                "window.setBrowserState && window.setBrowserState({json})"
            ));
        }
        if let Some(tab) = self.active_tab() {
            let title = if tab.info.title == "New tab" {
                "Current".to_owned()
            } else {
                format!("{} — Current", tab.info.title)
            };
            self.window.set_title(&title);
        }
    }
    fn apply_home_theme(&self, id: u64) {
        if let Some(tab) = self
            .tabs
            .iter()
            .find(|tab| tab.info.id == id && tab.info.url.is_empty())
        {
            let theme = serde_json::to_string(&self.prefs.theme).expect("theme serializes");
            let _ = tab
                .view
                .evaluate_script(&format!("window.setTheme && window.setTheme({theme})"));
        }
    }
    fn persist(&mut self) {
        if !self.preferences_writable {
            self.error = "Preferences could not be read and were left untouched. Fix the file before saving changes.".into();
            return;
        }
        match &self.preferences_path {
            Some(path) => {
                if let Err(error) = storage::save(path, &self.prefs) {
                    self.error = format!("Could not save preferences: {error}");
                }
            }
            None => {
                self.error = "Could not find a preferences folder; changes won't be saved.".into()
            }
        }
    }
    fn sync_focus_policy(&self) {
        *self.focus_policy.borrow_mut() =
            (self.prefs.focus_enabled, self.prefs.blocked_sites.clone());
    }
    #[cfg(target_os = "macos")]
    fn refresh_progress(&mut self) -> bool {
        let progress = self.progress.borrow();
        let mut changed = false;
        for download in self
            .downloads
            .iter_mut()
            .filter(|d| d.status == "downloading")
        {
            if let Some(native) = progress.get(&PathBuf::from(&download.path)) {
                let received = Some(native.completedUnitCount().max(0) as u64);
                let units = native.totalUnitCount();
                let total = (units > 0 && !native.isIndeterminate()).then_some(units as u64);
                if download.received != received || download.total != total {
                    download.received = received;
                    download.total = total;
                    changed = true;
                }
            }
        }
        changed
    }
    fn navigate(&mut self, input: &str) {
        match address::destination(input) {
            Ok(Some(url)) => {
                if self.prefs.focus_enabled && focus::matches(&url, &self.prefs.blocked_sites) {
                    self.error = format!("Focus mode blocked {url}. Change your list in Settings.");
                    return;
                }
                self.panel.clear();
                self.error.clear();
                self.layout();
                if let Some(tab) = self.active_tab() {
                    if let Err(error) = tab.view.load_url(&url) {
                        self.error = format!("Could not open this page: {error}");
                    }
                }
            }
            Ok(None) => {}
            Err(message) => self.error = message.into(),
        }
    }
    fn handle(&mut self, command: Command) {
        match command.action.as_str() {
            "ready" => {}
            "navigate" => self.navigate(&command.value),
            "back" | "forward" | "reload" => {
                if let Some(tab) = self.active_tab() {
                    let script = match command.action.as_str() {
                        "back" => "history.back()",
                        "forward" => "history.forward()",
                        _ => "location.reload()",
                    };
                    let _ = tab.view.evaluate_script(script);
                }
            }
            "home" => {
                self.panel.clear();
                self.layout();
                if let Some(tab) = self.active_tab() {
                    let _ = tab.view.load_url(HOME_ORIGIN);
                }
            }
            "focus" => {
                self.panel.clear();
                self.layout();
                let _ = self.toolbar.focus();
                let _ = self.toolbar.evaluate_script("window.focusAddress()");
            }
            "window-minimize" => self.window.set_minimized(true),
            "window-maximize" => self.window.set_maximized(!self.window.is_maximized()),
            "window-drag" => { let _ = self.window.drag_window(); },
            "new-tab" => {
                if let Err(error) = self.new_tab(None) {
                    self.error = format!("Could not create a tab: {error}");
                }
            }
            "select-tab" => {
                if let Ok(id) = command.value.parse() {
                    self.select_tab(id);
                }
            }
            "close-tab" => {
                if let Ok(id) = command.value.parse() {
                    self.close_tab(id);
                }
            }
            "close-active" => self.close_tab(self.active),
            "panel" => {
                if matches!(
                    command.value.as_str(),
                    "settings" | "bookmarks" | "downloads"
                ) {
                    if self.panel == command.value {
                        self.panel.clear();
                    } else {
                        self.panel = command.value;
                    }
                    self.layout();
                    let _ = self.toolbar.focus();
                }
            }
            "close-panel" => {
                self.panel.clear();
                self.layout();
                if let Some(tab) = self.active_tab() {
                    let _ = tab.view.focus();
                }
            }
            "theme" => {
                self.prefs.theme = match command.value.as_str() {
                    "light" => Theme::Light,
                    "dark" => Theme::Dark,
                    _ => Theme::System,
                };
                self.persist();
                for tab in &self.tabs {
                    self.apply_home_theme(tab.info.id);
                }
            }
            "focus-toggle" => {
                self.prefs.focus_enabled = !self.prefs.focus_enabled;
                self.sync_focus_policy();
                self.error.clear();
                self.persist();
            }
            "adblock-toggle" => {
                self.prefs.adblock_enabled = !self.prefs.adblock_enabled;
                self.adblock_enabled.set(self.prefs.adblock_enabled);
                for tab in &self.tabs { tab.view.refresh_resource_blocker(); }
                self.error.clear(); self.persist();
            }
            "focus-add" => match focus::normalize_site(&command.value) {
                Ok(site) => {
                    if !self.prefs.blocked_sites.contains(&site) {
                        self.prefs.blocked_sites.push(site);
                        self.sync_focus_policy();
                        self.error.clear();
                        self.persist();
                    } else {
                        self.error = "That domain is already in your list.".into();
                    }
                }
                Err(message) => self.error = message.into(),
            },
            "focus-remove" => {
                if let Ok(index) = command.value.parse::<usize>() {
                    if index < self.prefs.blocked_sites.len() {
                        self.prefs.blocked_sites.remove(index);
                        self.sync_focus_policy();
                        self.error.clear();
                        self.persist();
                    }
                }
            }
            "bookmark-toggle" => {
                if let Some(tab) = self.active_tab() {
                    if safe_http(&tab.info.url) {
                        let url = tab.info.url.clone();
                        let title = tab.info.title.clone();
                        if let Some(index) = self.prefs.bookmarks.iter().position(|b| b.url == url)
                        {
                            self.prefs.bookmarks.remove(index);
                        } else {
                            self.prefs.bookmarks.push(Bookmark { title, url });
                        }
                        self.persist();
                    }
                }
            }
            "open-bookmark" => {
                if let Ok(index) = command.value.parse::<usize>() {
                    if let Some(bookmark) = self.prefs.bookmarks.get(index) {
                        let url = bookmark.url.clone();
                        self.navigate(&url);
                    }
                }
            }
            "remove-bookmark" => {
                if let Ok(index) = command.value.parse::<usize>() {
                    if index < self.prefs.bookmarks.len() {
                        self.prefs.bookmarks.remove(index);
                        self.persist();
                    }
                }
            }
            "show-download" => {
                if let Ok(index) = command.value.parse::<usize>() {
                    if let Some(download) = self
                        .downloads
                        .get(index)
                        .filter(|item| item.status == "complete")
                    {
                        let path = PathBuf::from(&download.path);
                        if !path.is_file() {
                            self.error =
                                "This downloaded file is no longer at its saved location.".into();
                        } else {
                            #[cfg(target_os = "macos")]
                            {
                                let filename = NSString::from_str(&download.path);
                                let url = NSURL::fileURLWithPath(&filename);
                                NSWorkspace::sharedWorkspace().activateFileViewerSelectingURLs(
                                    &NSArray::from_slice(&[&*url]),
                                );
                                self.error.clear();
                            }
                            #[cfg(target_os = "windows")]
                            {
                                use std::os::windows::process::CommandExt;
                                let result = std::process::Command::new("explorer.exe")
                                    .raw_arg(format!("/select,\"{}\"", path.display()))
                                    .spawn();
                                if let Err(error) = result { self.error = format!("Could not show the file in File Explorer: {error}"); }
                                else { self.error.clear(); }
                            }
                        }
                    }
                }
            }
            _ => {}
        }
        self.publish();
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let event_loop = EventLoopBuilder::<BrowserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let window_builder = WindowBuilder::new()
        .with_title("Current")
        .with_inner_size(LogicalSize::new(1100.0, 760.0))
        .with_min_inner_size(LogicalSize::new(360.0, 300.0));
    #[cfg(target_os = "macos")]
    let window_builder = {
        use tao::platform::macos::WindowBuilderExtMacOS;
        window_builder.with_titlebar_transparent(true).with_title_hidden(true).with_fullsize_content_view(true).with_traffic_light_inset(LogicalPosition::new(14.0, 13.0))
    };
    #[cfg(target_os = "windows")]
    let window_builder = {
        use tao::platform::windows::WindowBuilderExtWindows;
        window_builder.with_decorations(false).with_undecorated_shadow(true)
    };
    let window = window_builder.build(&event_loop)?;
    let size = window.inner_size().to_logical::<f64>(window.scale_factor());
    let toolbar_proxy = proxy.clone();
    #[cfg(target_os = "windows")]
    let mut context = WebContext::new(dirs::data_local_dir().map(|p| p.join("Current").join("WebView2")));
    #[cfg(target_os = "windows")]
    let toolbar_builder = WebViewBuilder::new_with_web_context(&mut context).with_https_scheme(true);
    #[cfg(not(target_os = "windows"))]
    let toolbar_builder = WebViewBuilder::new();
    let toolbar = toolbar_builder
        .with_custom_protocol("current".into(), |_, request| {
            internal_response(TOOLBAR, "toolbar", request)
        })
        .with_url(TOOLBAR_URL)
        .with_incognito(cfg!(not(target_os = "windows")))
        .with_devtools(false)
        .with_permission_handler(|_| PermissionResponse::Deny)
        .with_navigation_handler(|url| url == TOOLBAR_URL || url == TOOLBAR_ORIGIN || url == "about:blank")
        .with_bounds(bounds(size.width, CHROME_HEIGHT, 0.0))
        .with_ipc_handler(move |request| {
            if *request.uri() == TOOLBAR_ORIGIN && request.body().len() <= 16_384 {
                if let Ok(command) = serde_json::from_str::<Command>(request.body()) {
                    let _ = toolbar_proxy.send_event(BrowserEvent::Command(command));
                }
            }
        })
        .build_as_child(&window)?;
    let preferences_path = storage::path();
    let (prefs, error, preferences_writable) = match preferences_path.as_deref().map(storage::load)
    {
        Some(Ok(prefs)) => (prefs, String::new(), true),
        Some(Err(error)) => (
            Preferences::default(),
            format!("Could not read preferences: {error}"),
            false,
        ),
        None => (
            Preferences::default(),
            "Could not find a preferences folder.".into(),
            false,
        ),
    };
    let adblock_enabled = prefs.adblock_enabled;
    let mut browser = Browser {
        window,
        toolbar,
        #[cfg(target_os = "windows")]
        context,
        proxy,
        tabs: Vec::new(),
        active: 0,
        next_id: 1,
        panel: String::new(),
        prefs,
        preferences_path,
        preferences_writable,
        downloads: Vec::new(),
        error,
        used_paths: Rc::new(RefCell::new(HashSet::new())),
        focus_policy: Rc::new(RefCell::new((false, Vec::new()))),
        adblock_enabled: Rc::new(Cell::new(adblock_enabled)),
        #[cfg(target_os = "macos")]
        progress: Rc::new(RefCell::new(HashMap::new())),
    };
    browser.sync_focus_policy();
    browser.new_tab(None)?;
    browser.publish();

    event_loop.run(move |event, _, control_flow| {
        let active_downloads = browser
            .downloads
            .iter()
            .any(|download| download.status == "downloading");
        if active_downloads {
            if !matches!(*control_flow, ControlFlow::WaitUntil(_)) {
                *control_flow = ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(400));
            }
        } else {
            *control_flow = ControlFlow::Wait;
        }
        match event {
            Event::NewEvents(tao::event::StartCause::ResumeTimeReached { .. }) => {
                *control_flow = ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(400));
                #[cfg(target_os = "macos")]
                if browser.refresh_progress() {
                    browser.publish();
                }
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => *control_flow = ControlFlow::Exit,
            Event::WindowEvent {
                event: WindowEvent::Resized(_),
                ..
            } => browser.layout(),
            Event::Opened { urls } => {
                for url in urls {
                    let url = url.to_string();
                    if safe_http(&url) {
                        if let Err(error) = browser.new_tab(Some(url)) {
                            browser.error = format!("Could not create a tab: {error}");
                        }
                    }
                }
                browser.publish();
            }
            Event::UserEvent(BrowserEvent::Command(command)) if command.action == "window-close" => *control_flow = ControlFlow::Exit,
            Event::UserEvent(BrowserEvent::Command(command)) => browser.handle(command),
            Event::UserEvent(BrowserEvent::Location { id, url }) if safe_http(&url) => {
                if let Some(tab) = browser.tab_mut(id) {
                    tab.info.url = url;
                }
                browser.publish();
            }
            Event::UserEvent(BrowserEvent::Load { id, url, loading }) => {
                if let Some(tab) = browser.tab_mut(id) {
                    tab.info.url = display_url(&url);
                    tab.info.loading = loading;
                    if tab.info.url.is_empty() {
                        tab.info.title = "New tab".into();
                    }
                }
                if !loading {
                    browser.apply_home_theme(id);
                }
                browser.publish();
            }
            Event::UserEvent(BrowserEvent::Title { id, title }) => {
                if let Some(tab) = browser.tab_mut(id) {
                    tab.info.title = if title.is_empty() || title == "Current" {
                        "New tab".into()
                    } else {
                        title
                    };
                }
                browser.publish();
            }
            Event::UserEvent(BrowserEvent::Open(url)) if safe_http(&url) => {
                if let Err(error) = browser.new_tab(Some(url)) {
                    browser.error = format!("Could not create a tab: {error}");
                }
                browser.publish();
            }
            Event::UserEvent(BrowserEvent::Blocked(url)) => {
                browser.error = format!("Focus mode blocked {url}. Change your list in Settings.");
                browser.publish();
            }
            Event::UserEvent(BrowserEvent::DownloadStarted { id, url, path }) => {
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "Download".into());
                browser.downloads.push(Download {
                    tab_id: id,
                    url,
                    name,
                    path: path.to_string_lossy().into_owned(),
                    status: "downloading".into(),
                    received: None,
                    total: None,
                });
                browser.publish();
            }
            #[cfg(target_os = "windows")]
            Event::UserEvent(BrowserEvent::DownloadProgress { path, received, total }) => {
                if let Some(download) = browser.downloads.iter_mut().find(|download| PathBuf::from(&download.path) == path && download.status == "downloading") {
                    download.received = Some(received);
                    download.total = total;
                    browser.publish();
                }
            }
            Event::UserEvent(BrowserEvent::DownloadFinished {
                id,
                url,
                path,
                success,
            }) => {
                if let Some(download) = browser.downloads.iter_mut().find(|d| {
                    d.tab_id == id
                        && d.url == url
                        && d.status == "downloading"
                        && path
                            .as_ref()
                            .is_none_or(|path| path == &PathBuf::from(&d.path))
                }) {
                    download.status = if success { "complete" } else { "failed" }.into();
                    if success {
                        download.received = download.total.or(download.received);
                    }
                    #[cfg(target_os = "macos")]
                    browser
                        .progress
                        .borrow_mut()
                        .remove(&PathBuf::from(&download.path));
                    browser
                        .used_paths
                        .borrow_mut()
                        .remove(&PathBuf::from(&download.path));
                }
                browser.publish();
            }
            _ => {}
        }
    });
}
