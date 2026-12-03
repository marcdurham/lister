use crate::admin;
use crate::auth;
use crate::backup;
use crate::google::{self, ImportedTaskList};
use crate::markdown;
use crate::model::{Item, Membership};
use crate::state::{Action, AppState};
use crate::store::{self, ItemSync, SyncStatus, ThemeMode};
use crate::sync::{self, ItemSyncOutcome};
use gloo_events::{EventListener, EventListenerOptions};
use gloo_timers::callback::{Interval, Timeout};
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use uuid::Uuid;
use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;
use web_sys::{FileReader, HtmlInputElement, PointerEvent};
use yew::prelude::*;

fn note_icon() -> Html {
    html! {
        <svg class="note-icon" viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">
            <rect x="2" y="1.5" width="12" height="13" rx="1.5" fill="none" stroke="currentColor" stroke-width="1.3"/>
            <line x1="4.5" y1="5" x2="11.5" y2="5" stroke="currentColor" stroke-width="1.1"/>
            <line x1="4.5" y1="7.7" x2="11.5" y2="7.7" stroke="currentColor" stroke-width="1.1"/>
            <line x1="4.5" y1="10.4" x2="9" y2="10.4" stroke="currentColor" stroke-width="1.1"/>
        </svg>
    }
}

/// Icon shown for a task that has children - it's really a sub-list now, not a checkable item.
pub fn list_icon() -> Html {
    html! {
        <svg class="list-icon" viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">
            <circle cx="2.2" cy="3.2" r="1" fill="currentColor"/>
            <circle cx="2.2" cy="8" r="1" fill="currentColor"/>
            <circle cx="2.2" cy="12.8" r="1" fill="currentColor"/>
            <line x1="5" y1="3.2" x2="14" y2="3.2" stroke="currentColor" stroke-width="1.3"/>
            <line x1="5" y1="8" x2="14" y2="8" stroke="currentColor" stroke-width="1.3"/>
            <line x1="5" y1="12.8" x2="14" y2="12.8" stroke="currentColor" stroke-width="1.3"/>
        </svg>
    }
}

fn link_icon() -> Html {
    html! {
        <svg class="link-icon" viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">
            <path d="M6.8 9.2a2.6 2.6 0 0 0 3.7 0l2.3-2.3a2.6 2.6 0 0 0-3.7-3.7l-1 1" stroke="currentColor" stroke-width="1.4" fill="none" stroke-linecap="round"/>
            <path d="M9.2 6.8a2.6 2.6 0 0 0-3.7 0L3.2 9.1a2.6 2.6 0 0 0 3.7 3.7l1-1" stroke="currentColor" stroke-width="1.4" fill="none" stroke-linecap="round"/>
        </svg>
    }
}

/// Opens a link item's URL in a new tab.
fn open_url(url: &str) {
    if let Some(window) = web_sys::window() {
        let _ = window.open_with_url_and_target_and_features(url, "_blank", "noopener");
    }
}

pub(crate) fn trash_icon() -> Html {
    html! {
        <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">
            <path d="M2.5 4.3h11" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" fill="none"/>
            <path d="M6 4.3V2.9a0.9 0.9 0 0 1 0.9-0.9h2.2a0.9 0.9 0 0 1 0.9 0.9v1.4" stroke="currentColor" stroke-width="1.3" fill="none"/>
            <path d="M4.3 4.3l0.6 8.8a1 1 0 0 0 1 0.9h4.2a1 1 0 0 0 1-0.9l0.6-8.8" stroke="currentColor" stroke-width="1.3" fill="none" stroke-linejoin="round"/>
            <line x1="6.5" y1="6.7" x2="6.8" y2="11.5" stroke="currentColor" stroke-width="1"/>
            <line x1="9.5" y1="6.7" x2="9.2" y2="11.5" stroke="currentColor" stroke-width="1"/>
        </svg>
    }
}

/// Small calendar glyph shown on a row/list header when the item has a due, show, or
/// hide date set.
fn calendar_icon() -> Html {
    html! {
        <svg class="calendar-icon" viewBox="0 0 16 16" width="14" height="14" aria-hidden="true">
            <rect x="2" y="3" width="12" height="11" rx="1.3" fill="none" stroke="currentColor" stroke-width="1.2"/>
            <line x1="2" y1="6.3" x2="14" y2="6.3" stroke="currentColor" stroke-width="1.2"/>
            <line x1="5" y1="1.5" x2="5" y2="4.3" stroke="currentColor" stroke-width="1.2" stroke-linecap="round"/>
            <line x1="11" y1="1.5" x2="11" y2="4.3" stroke="currentColor" stroke-width="1.2" stroke-linecap="round"/>
        </svg>
    }
}

fn menu_icon() -> Html {
    html! {
        <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">
            <line x1="2" y1="4" x2="14" y2="4" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>
            <line x1="2" y1="8" x2="14" y2="8" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>
            <line x1="2" y1="12" x2="14" y2="12" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>
        </svg>
    }
}

fn edit_icon() -> Html {
    html! {
        <svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true">
            <circle cx="8" cy="3" r="1.3" fill="currentColor"/>
            <circle cx="8" cy="8" r="1.3" fill="currentColor"/>
            <circle cx="8" cy="13" r="1.3" fill="currentColor"/>
        </svg>
    }
}

/// Right-pointing chevron. Shown over the right part of every other row while a drag is
/// in progress (dropping there nests the dragged item under that row), and, smaller, in
/// place of the row's left-hand icon on the row currently being hovered as that target.
fn chevron_icon(size: u32) -> Html {
    html! {
        <svg viewBox="0 0 16 16" width={size.to_string()} height={size.to_string()} aria-hidden="true">
            <polyline points="5,2 12,8 5,14" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/>
        </svg>
    }
}

fn search_icon() -> Html {
    html! {
        <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">
            <circle cx="6.8" cy="6.8" r="4.3" fill="none" stroke="currentColor" stroke-width="1.4"/>
            <line x1="10" y1="10" x2="14" y2="14" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>
        </svg>
    }
}

fn plus_icon() -> Html {
    html! {
        <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">
            <line x1="8" y1="2" x2="8" y2="14" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/>
            <line x1="2" y1="8" x2="14" y2="8" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/>
        </svg>
    }
}

/// Person glyph used on the combined session button; filled when someone is logged in.
fn person_icon(filled: bool) -> Html {
    if filled {
        html! {
            <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">
                <circle cx="8" cy="5" r="3" fill="currentColor"/>
                <path d="M2 14c0-3.3 2.7-6 6-6s6 2.7 6 6" fill="currentColor"/>
            </svg>
        }
    } else {
        html! {
            <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">
                <circle cx="8" cy="5" r="3" fill="none" stroke="currentColor" stroke-width="1.3"/>
                <path d="M2 14c0-3.3 2.7-6 6-6s6 2.7 6 6" fill="none" stroke="currentColor" stroke-width="1.3"/>
            </svg>
        }
    }
}

/// Floppy-disk glyph shown on the session button when this browser has never logged in,
/// in place of the online/offline person icon - the connection state doesn't mean much
/// for a guest who only has locally cached data.
fn disk_icon() -> Html {
    html! {
        <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">
            <path
                d="M2.5 2h9l2 2v9a0.5 0.5 0 0 1-0.5 0.5h-10.5a0.5 0.5 0 0 1-0.5-0.5v-10.5a0.5 0.5 0 0 1 0.5-0.5z"
                fill="none" stroke="currentColor" stroke-width="1.2"
            />
            <rect x="4.3" y="2" width="5.4" height="3.4" fill="none" stroke="currentColor" stroke-width="1.1"/>
            <rect x="4" y="8.3" width="8" height="5.2" fill="currentColor"/>
        </svg>
    }
}

/// Small clipboard glyph for the compact copy button next to the item editor's Text field.
fn copy_icon() -> Html {
    html! {
        <svg viewBox="0 0 16 16" width="13" height="13" aria-hidden="true">
            <rect x="5.5" y="5.5" width="8" height="9" rx="1" fill="none" stroke="currentColor" stroke-width="1.2"/>
            <path d="M3.5 10.5v-7a1 1 0 0 1 1-1h6" fill="none" stroke="currentColor" stroke-width="1.2"/>
        </svg>
    }
}

fn format_ts(ts: &chrono::DateTime<chrono::Utc>) -> String {
    ts.format("%Y-%m-%d %H:%M").to_string()
}

/// Remote-mode marker: a disk for an item that exists only in this browser, a cloud with
/// a check for one that's identical on the server, and a cloud with an up arrow for one
/// that's on the server but has local changes still to upload.
fn sync_icon(status: SyncStatus) -> Html {
    const CLOUD: &str = "M4.5 12.5h7a2.7 2.7 0 0 0 .4-5.4A3.6 3.6 0 0 0 5 6.2a3.2 3.2 0 0 0-.5 6.3z";
    match status {
        SyncStatus::LocalOnly => html! {
            <svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true">
                <path
                    d="M2.5 2h9l2 2v9a0.5 0.5 0 0 1-0.5 0.5h-10.5a0.5 0.5 0 0 1-0.5-0.5v-10.5a0.5 0.5 0 0 1 0.5-0.5z"
                    fill="none" stroke="currentColor" stroke-width="1.2"
                />
                <rect x="4" y="8.3" width="8" height="5.2" fill="currentColor"/>
            </svg>
        },
        SyncStatus::Synced => html! {
            <svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true">
                <path d={CLOUD} fill="none" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round"/>
                <polyline points="6.3,9.6 7.7,11 10.2,8.3" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round"/>
            </svg>
        },
        SyncStatus::LocalChanges => html! {
            <svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true">
                <path d={CLOUD} fill="none" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round"/>
                <line x1="8.2" y1="12" x2="8.2" y2="8" stroke="currentColor" stroke-width="1.3" stroke-linecap="round"/>
                <polyline points="6.4,9.4 8.2,7.6 10,9.4" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round"/>
            </svg>
        },
    }
}

fn sync_status_class(status: SyncStatus) -> &'static str {
    match status {
        SyncStatus::LocalOnly => "sync-local",
        SyncStatus::LocalChanges => "sync-pending",
        SyncStatus::Synced => "sync-synced",
    }
}

fn sync_status_label(status: SyncStatus) -> &'static str {
    match status {
        SyncStatus::LocalOnly => "Local only (in this browser, not uploaded)",
        SyncStatus::LocalChanges => "On the server, with local changes not yet uploaded",
        SyncStatus::Synced => "On the server and in this browser",
    }
}

/// The remote-mode marker shown on an item row.
fn sync_marker(info: Option<&ItemSync>) -> Html {
    let Some(info) = info else {
        return html! {};
    };
    let status = info.status();
    html! {
        <span
            class={classes!("sync-icon", sync_status_class(status))}
            title={sync_status_label(status)}
        >
            { sync_icon(status) }
        </span>
    }
}

/// A `font-size` declaration for the item editor's page title, scaled down for longer
/// text so it fits in a reasonable number of lines instead of a very long title towering
/// over the rest of the form at full heading size.
fn title_font_size(text: &str) -> String {
    let len = text.chars().count().max(1) as f32;
    let size = (34.0 / len.sqrt()).clamp(18.0, 34.0);
    format!("font-size: {size}px;")
}

/// Formats a `DateTime<Utc>` for a `<input type="datetime-local">` value (local time,
/// no timezone/seconds), and parses one back. Both directions go through the JS `Date`
/// object so the conversion follows the browser's own local timezone.
fn to_datetime_local_value(dt: chrono::DateTime<chrono::Utc>) -> String {
    let js_date = js_sys::Date::new(&wasm_bindgen::JsValue::from_f64(dt.timestamp_millis() as f64));
    let pad = |n: i32| format!("{n:02}");
    format!(
        "{}-{}-{}T{}:{}",
        js_date.get_full_year(),
        pad(js_date.get_month() as i32 + 1),
        pad(js_date.get_date() as i32),
        pad(js_date.get_hours() as i32),
        pad(js_date.get_minutes() as i32),
    )
}

fn from_datetime_local_value(value: &str) -> Option<chrono::DateTime<chrono::Utc>> {
    if value.trim().is_empty() {
        return None;
    }
    let js_date = js_sys::Date::new(&wasm_bindgen::JsValue::from_str(value));
    let millis = js_date.get_time();
    if millis.is_nan() {
        return None;
    }
    chrono::DateTime::<chrono::Utc>::from_timestamp_millis(millis as i64)
}

/// Closes `open` on the next mousedown/touchstart that lands outside `node_ref`'s
/// element - lets any dropdown menu dismiss itself when the user clicks elsewhere,
/// instead of staying open until something explicitly closes it.
#[hook]
fn use_click_outside(node_ref: NodeRef, open: UseStateHandle<bool>) {
    use_effect_with(*open, move |is_open| {
        if !*is_open {
            return Box::new(|| ()) as Box<dyn FnOnce()>;
        }
        let node_ref = node_ref.clone();
        let open = open.clone();
        let listener = gloo_events::EventListener::new(
            &web_sys::window().unwrap(),
            "mousedown",
            move |e: &web_sys::Event| {
                let Some(target) = e.target() else { return };
                let Ok(target_node) = target.dyn_into::<web_sys::Node>() else { return };
                let inside = node_ref
                    .get()
                    .map(|el| el.contains(Some(&target_node)))
                    .unwrap_or(false);
                if !inside {
                    open.set(false);
                }
            },
        );
        Box::new(move || drop(listener)) as Box<dyn FnOnce()>
    });
}

#[derive(Properties, PartialEq)]
pub struct AuthScreenProps {
    pub on_authed: Callback<auth::User>,
    /// Present when the app is already usable offline as a guest, so the screen is a
    /// dismissible panel rather than the only thing on screen.
    pub on_close: Option<Callback<()>>,
}

#[function_component(AuthScreen)]
pub fn auth_screen(props: &AuthScreenProps) -> Html {
    let mode_register = use_state(|| false);
    let email = use_state(String::new);
    let password = use_state(String::new);
    let error = use_state(|| None::<String>);
    let info = use_state(|| None::<String>);
    let busy = use_state(|| false);

    let on_email = {
        let email = email.clone();
        Callback::from(move |e: InputEvent| {
            let input: HtmlInputElement = e.target_unchecked_into();
            email.set(input.value());
        })
    };
    let on_password = {
        let password = password.clone();
        Callback::from(move |e: InputEvent| {
            let input: HtmlInputElement = e.target_unchecked_into();
            password.set(input.value());
        })
    };

    let toggle_mode = {
        let mode_register = mode_register.clone();
        let error = error.clone();
        let info = info.clone();
        Callback::from(move |_: MouseEvent| {
            mode_register.set(!*mode_register);
            error.set(None);
            info.set(None);
        })
    };

    let submit = {
        let email = email.clone();
        let password = password.clone();
        let mode_register = mode_register.clone();
        let error = error.clone();
        let info = info.clone();
        let busy = busy.clone();
        let on_authed = props.on_authed.clone();
        Callback::from(move |e: MouseEvent| {
            e.prevent_default();
            if *busy {
                return;
            }
            let email_v = (*email).clone();
            let password_v = (*password).clone();
            let is_register = *mode_register;
            let error = error.clone();
            let info = info.clone();
            let busy = busy.clone();
            let on_authed = on_authed.clone();
            busy.set(true);
            spawn_local(async move {
                error.set(None);
                info.set(None);
                if is_register {
                    match auth::register(&email_v, &password_v).await {
                        Ok(auth::RegisterOutcome::LoggedIn(user)) => on_authed.emit(user),
                        Ok(auth::RegisterOutcome::Pending) => info.set(Some(
                            "Account created. An administrator needs to approve it before you can sign in.".to_string(),
                        )),
                        Err(msg) => error.set(Some(msg)),
                    }
                } else {
                    match auth::login(&email_v, &password_v).await {
                        Ok(user) => on_authed.emit(user),
                        Err(msg) => error.set(Some(msg)),
                    }
                }
                busy.set(false);
            });
        })
    };

    let close = props.on_close.clone().map(|on_close| {
        Callback::from(move |e: MouseEvent| {
            e.prevent_default();
            on_close.emit(());
        })
    });

    html! {
        <div class="auth-screen">
            <form class="auth-card">
                if let Some(close) = close {
                    <button class="auth-back" type="button" onclick={close}>{ "Back" }</button>
                }
                <h1>{ "Lister" }</h1>
                <h2>{ if *mode_register { "Create account" } else { "Sign in" } }</h2>
                <label class="editor-field">
                    <span>{ "Email" }</span>
                    <input type="email" value={(*email).clone()} oninput={on_email} />
                </label>
                <label class="editor-field">
                    <span>{ "Password" }</span>
                    <input type="password" value={(*password).clone()} oninput={on_password} />
                </label>
                if let Some(msg) = &*error {
                    <p class="auth-error">{ msg }</p>
                }
                if let Some(msg) = &*info {
                    <p class="auth-info">{ msg }</p>
                }
                <button class="auth-submit" type="submit" onclick={submit} disabled={*busy}>
                    { if *busy { "Please wait..." } else if *mode_register { "Create account" } else { "Sign in" } }
                </button>
                <button class="auth-switch" type="button" onclick={toggle_mode}>
                    { if *mode_register { "Already have an account? Sign in" } else { "Need an account? Create one" } }
                </button>
            </form>
        </div>
    }
}

#[derive(Clone, Copy, PartialEq)]
enum ItemKind {
    Note,
    Task,
    List,
    Link,
}

impl ItemKind {
    fn as_str(self) -> &'static str {
        match self {
            ItemKind::Note => "note",
            ItemKind::Task => "task",
            ItemKind::List => "list",
            ItemKind::Link => "link",
        }
    }

    fn from_str(s: &str) -> Self {
        match s {
            "task" => ItemKind::Task,
            "list" => ItemKind::List,
            "link" => ItemKind::Link,
            _ => ItemKind::Note,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum ShowMode {
    Always,
    BeforeDue,
    Fixed,
}

impl ShowMode {
    fn as_str(self) -> &'static str {
        match self {
            ShowMode::Always => "always",
            ShowMode::BeforeDue => "before_due",
            ShowMode::Fixed => "fixed",
        }
    }

    fn from_str(s: &str) -> Self {
        match s {
            "before_due" => ShowMode::BeforeDue,
            "fixed" => ShowMode::Fixed,
            _ => ShowMode::Always,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum HideMode {
    Never,
    AfterCreated,
    Fixed,
}

impl HideMode {
    fn as_str(self) -> &'static str {
        match self {
            HideMode::Never => "never",
            HideMode::AfterCreated => "after_created",
            HideMode::Fixed => "fixed",
        }
    }

    fn from_str(s: &str) -> Self {
        match s {
            "after_created" => HideMode::AfterCreated,
            "fixed" => HideMode::Fixed,
            _ => HideMode::Never,
        }
    }
}

/// `<select>` of the time units usable for a show/hide offset or a recurrence interval.
fn time_unit_select(value: &str, onchange: Callback<Event>) -> Html {
    html! {
        <select class="unit-select" {onchange} value={value.to_string()}>
            { for shared::TIME_UNITS.iter().map(|unit| {
                html! { <option value={*unit} selected={value == *unit}>{ *unit }</option> }
            }) }
        </select>
    }
}

#[derive(Properties, PartialEq)]
pub struct SessionButtonProps {
    pub user: Option<auth::User>,
    pub online: bool,
    /// True once this browser has completed a login/register at least once. While false,
    /// the button shows a neutral "cached in browser" state instead of online/offline,
    /// since network status isn't meaningful for a guest who's never signed in.
    pub has_logged_in: bool,
    pub on_login: Callback<()>,
    pub on_logout: Callback<()>,
    pub on_change_password: Callback<()>,
}

/// Combined login/online control: a single icon button whose ring shows online (green)
/// vs offline (yellow), and whose glyph shows whether anyone is logged in. Clicking it
/// opens a small menu with the status text, the account email, and a login/logout action.
/// Before the first-ever login on this browser, the ring is blue, the glyph is a disk
/// (this device's cached copy, not a live connection), and the status line reads "Cached
/// in browser" - logging in is still offered from the same menu.
#[function_component(SessionButton)]
pub fn session_button(props: &SessionButtonProps) -> Html {
    let open = use_state(|| false);
    let root_ref = use_node_ref();
    use_click_outside(root_ref.clone(), open.clone());
    let never_logged_in = !props.has_logged_in && props.user.is_none();

    let toggle = {
        let open = open.clone();
        Callback::from(move |_: MouseEvent| open.set(!*open))
    };

    let login = {
        let open = open.clone();
        let on_login = props.on_login.clone();
        Callback::from(move |_: MouseEvent| {
            open.set(false);
            on_login.emit(());
        })
    };

    let logout = {
        let open = open.clone();
        let on_logout = props.on_logout.clone();
        Callback::from(move |_: MouseEvent| {
            open.set(false);
            on_logout.emit(());
        })
    };

    let change_password = {
        let open = open.clone();
        let on_change_password = props.on_change_password.clone();
        Callback::from(move |_: MouseEvent| {
            open.set(false);
            on_change_password.emit(());
        })
    };

    let btn_class = classes!(
        "session-btn",
        if never_logged_in {
            "cached"
        } else if props.online {
            "online"
        } else {
            "offline"
        }
    );

    let title = if never_logged_in {
        "Cached in browser"
    } else if props.online {
        "Online"
    } else {
        "Offline"
    };

    html! {
        <div class="session-menu" ref={root_ref}>
            <button
                class={btn_class}
                onclick={toggle}
                {title}
                aria-label="Account and connection status"
            >
                if never_logged_in {
                    { disk_icon() }
                } else {
                    { person_icon(props.user.is_some()) }
                }
            </button>
            if *open {
                <div class="settings-dropdown session-dropdown">
                    <div class="session-status-line">
                        <span class={classes!("status-dot", if never_logged_in { "cached" } else if props.online { "online" } else { "offline" })}></span>
                        { title }
                    </div>
                    if let Some(user) = &props.user {
                        <div class="session-email">{ &user.email }</div>
                        <button class="settings-item" onclick={change_password}>{ "Change password" }</button>
                        <button class="settings-item" onclick={logout}>{ "Log out" }</button>
                    } else {
                        <button class="settings-item" onclick={login}>{ "Log in" }</button>
                    }
                </div>
            }
        </div>
    }
}

#[derive(Properties, PartialEq)]
pub struct ComposerProps {
    pub state: UseReducerHandle<AppState>,
    pub parent: Option<Uuid>,
    /// Live search query for the current list; `None` while the composer is in add mode.
    pub search: UseStateHandle<Option<String>>,
    /// Opens the item editor on (item id, membership id) - used by a long press on Add to
    /// fill in a new item before adding it.
    pub on_edit: Callback<(Uuid, Uuid)>,
}

/// How long the Add button must be held to open the new item in the editor instead.
const LONG_PRESS_MS: u32 = 500;

#[function_component(Composer)]
pub fn composer(props: &ComposerProps) -> Html {
    let draft = use_state(String::new);
    // Notes are the default item type.
    let kind = use_state(|| ItemKind::Note);
    let search = props.search.clone();
    let searching = search.is_some();

    let on_input = {
        let draft = draft.clone();
        Callback::from(move |e: InputEvent| {
            let input: HtmlInputElement = e.target_unchecked_into();
            draft.set(input.value());
        })
    };

    let on_search_input = {
        let search = search.clone();
        Callback::from(move |e: InputEvent| {
            let input: HtmlInputElement = e.target_unchecked_into();
            search.set(Some(input.value()));
        })
    };

    // `in_editor` holds the item back as a draft and opens it in the editor, where it's
    // only added on Save; it's allowed with an empty input, since the editor has a title field.
    let submit = {
        let draft = draft.clone();
        let kind = kind.clone();
        let state = props.state.clone();
        let parent = props.parent;
        let on_edit = props.on_edit.clone();
        move |in_editor: bool| {
            let text = draft.trim().to_string();
            if text.is_empty() && !in_editor {
                return;
            }
            // A link's composer input is its URL; the title starts blank (so the URL is shown).
            let (text, url) = if *kind == ItemKind::Link {
                (String::new(), Some(text))
            } else {
                (text, None)
            };
            let ids = (Uuid::new_v4(), Uuid::new_v4());
            state.dispatch(Action::AddItem {
                text,
                is_note: *kind == ItemKind::Note,
                is_list: *kind == ItemKind::List,
                url,
                parent,
                draft: in_editor.then_some(ids),
            });
            draft.set(String::new());
            if in_editor {
                on_edit.emit(ids);
            }
        }
    };

    // Holding Add opens the new item in the editor; the click that follows the release is
    // then swallowed so it doesn't also add the item.
    let press_timer = use_mut_ref(|| None::<Timeout>);
    let long_pressed = use_mut_ref(|| false);
    let on_add_pointer_down = {
        let submit = submit.clone();
        let press_timer = press_timer.clone();
        let long_pressed = long_pressed.clone();
        Callback::from(move |e: PointerEvent| {
            if e.button() != 0 {
                return;
            }
            *long_pressed.borrow_mut() = false;
            let submit = submit.clone();
            let long_pressed = long_pressed.clone();
            *press_timer.borrow_mut() = Some(Timeout::new(LONG_PRESS_MS, move || {
                *long_pressed.borrow_mut() = true;
                submit(true);
            }));
        })
    };
    let cancel_press = {
        let press_timer = press_timer.clone();
        Callback::from(move |_: PointerEvent| {
            press_timer.borrow_mut().take();
        })
    };
    let onclick = {
        let submit = submit.clone();
        let long_pressed = long_pressed.clone();
        Callback::from(move |_: MouseEvent| {
            if !std::mem::take(&mut *long_pressed.borrow_mut()) {
                submit(false);
            }
        })
    };
    // Keeps a touch long press from opening the browser's context menu.
    let on_add_context_menu = Callback::from(|e: MouseEvent| e.prevent_default());
    let onkeypress = {
        let submit = submit.clone();
        Callback::from(move |e: KeyboardEvent| {
            if e.key() == "Enter" {
                submit(false);
            }
        })
    };
    let on_kind_change = {
        let kind = kind.clone();
        Callback::from(move |e: Event| {
            let select: web_sys::HtmlSelectElement = e.target_unchecked_into();
            kind.set(ItemKind::from_str(&select.value()));
        })
    };

    let enter_search = {
        let search = search.clone();
        Callback::from(move |_: MouseEvent| search.set(Some(String::new())))
    };
    let exit_search = {
        let search = search.clone();
        Callback::from(move |_: MouseEvent| search.set(None))
    };

    if searching {
        let query = (*search).clone().unwrap_or_default();
        html! {
            <div class="composer composer-search">
                <button class="composer-mode-btn" onclick={exit_search} title="Back to add">
                    { plus_icon() }
                </button>
                <input
                    type="text"
                    placeholder="Search this list..."
                    value={query}
                    oninput={on_search_input}
                />
            </div>
        }
    } else {
        html! {
            <div class="composer">
                <button class="composer-mode-btn" onclick={enter_search} title="Search this list">
                    { search_icon() }
                </button>
                <input
                    type="text"
                    placeholder={match *kind {
                        ItemKind::Note => "Add a note...",
                        ItemKind::Task => "Add a task...",
                        ItemKind::List => "Add a list...",
                        ItemKind::Link => "Add a link URL...",
                    }}
                    value={(*draft).clone()}
                    oninput={on_input}
                    {onkeypress}
                />
                <select class="composer-kind" onchange={on_kind_change} value={kind.as_str()}>
                    <option value="note" selected={*kind == ItemKind::Note}>{ "Note" }</option>
                    <option value="task" selected={*kind == ItemKind::Task}>{ "Task" }</option>
                    <option value="list" selected={*kind == ItemKind::List}>{ "List" }</option>
                    <option value="link" selected={*kind == ItemKind::Link}>{ "Link" }</option>
                </select>
                <button
                    class="composer-add"
                    title="Add (hold to edit before adding)"
                    {onclick}
                    onpointerdown={on_add_pointer_down}
                    onpointerup={cancel_press.clone()}
                    onpointerleave={cancel_press.clone()}
                    onpointercancel={cancel_press}
                    oncontextmenu={on_add_context_menu}
                >
                    { "Add" }
                </button>
            </div>
        }
    }
}

#[derive(Properties, PartialEq)]
pub struct ListHeaderProps {
    pub item: Item,
    pub child_count: usize,
    pub on_edit: Callback<()>,
}

/// Shown above the composer bar while viewing a list: the list's own title and notes,
/// each clamped to two lines with a click anywhere on the text expanding it in place,
/// plus an edit button (identical to a row's) that opens the full item editor.
#[function_component(ListHeader)]
pub fn list_header(props: &ListHeaderProps) -> Html {
    let text_expanded = use_state(|| false);
    let notes_expanded = use_state(|| false);

    let toggle_text = {
        let text_expanded = text_expanded.clone();
        Callback::from(move |_: MouseEvent| text_expanded.set(!*text_expanded))
    };
    let toggle_notes = {
        let notes_expanded = notes_expanded.clone();
        Callback::from(move |_: MouseEvent| notes_expanded.set(!*notes_expanded))
    };
    let edit = {
        let on_edit = props.on_edit.clone();
        Callback::from(move |_: MouseEvent| on_edit.emit(()))
    };

    let notes = props
        .item
        .notes
        .as_deref()
        .map(|n| n.trim())
        .filter(|n| !n.is_empty());

    let has_dates = props.item.due_at.is_some()
        || props.item.show_after.is_some()
        || props.item.hide_after.is_some();

    html! {
        <div class="list-header">
            <div class="list-header-row">
                <span
                    class={classes!("list-header-text", (*text_expanded).then_some("expanded"))}
                    onclick={toggle_text}
                >
                    { &props.item.text }
                </span>
                if props.child_count > 0 {
                    <span class="child-count list-header-count">{ props.child_count }</span>
                }
                if has_dates {
                    <span class="dates-icon" title="Has scheduled dates">
                        { calendar_icon() }
                    </span>
                }
                <button class="edit-btn" onclick={edit} title="Edit" aria-label="Edit">
                    { edit_icon() }
                </button>
            </div>
            if let Some(notes) = notes {
                <p
                    class={classes!("list-header-notes", (*notes_expanded).then_some("expanded"))}
                    onclick={toggle_notes}
                >
                    { notes }
                </p>
            }
        </div>
    }
}

#[derive(Properties, PartialEq)]
pub struct BreadcrumbsProps {
    pub state: UseReducerHandle<AppState>,
    pub path: Vec<Uuid>,
    pub on_navigate: Callback<Vec<Uuid>>,
    /// Whether an item is currently being dragged, so a breadcrumb can offer itself as a
    /// drop target - letting the item be nested onto an ancestor list further up than the
    /// one currently being viewed.
    #[prop_or_default]
    pub dragging: bool,
    /// Which item (if any) the drag is currently hovering, shared across breadcrumbs and
    /// rows so the hovered breadcrumb can highlight.
    #[prop_or_default]
    pub hover_nest_item: Option<Uuid>,
    /// Whether the drag is currently hovering the "Lists" breadcrumb, to pull the item out
    /// to the top level.
    #[prop_or_default]
    pub hover_root: bool,
}

#[function_component(Breadcrumbs)]
pub fn breadcrumbs(props: &BreadcrumbsProps) -> Html {
    let home = {
        let on_navigate = props.on_navigate.clone();
        Callback::from(move |_: MouseEvent| on_navigate.emit(vec![]))
    };

    let home_class = classes!(
        props.dragging.then_some("nest-target"),
        props.hover_root.then_some("drag-over")
    );
    let home_drop_root = props.dragging.then_some("true");

    html! {
        <nav class="breadcrumbs">
            <a class={home_class} onclick={home} data-drop-root={home_drop_root}>{ "Lists" }</a>
            { for props.path.iter().enumerate().map(|(idx, id)| {
                let name = if *id == crate::state::ORPHANS_ID {
                    "Orphans".to_string()
                } else {
                    props.state.items.get(id).map(|i| i.text.clone()).unwrap_or_default()
                };
                let path = props.path.clone();
                let on_navigate = props.on_navigate.clone();
                let target: Vec<Uuid> = path[..=idx].to_vec();
                let onclick = Callback::from(move |_: MouseEvent| on_navigate.emit(target.clone()));
                let is_nest_hover = props.hover_nest_item == Some(*id);
                let class = classes!(
                    props.dragging.then_some("nest-target"),
                    is_nest_hover.then_some("drag-over")
                );
                let drop_item = props.dragging.then(|| id.to_string());
                html! {
                    <>
                        <span class="sep">{ "›" }</span>
                        <a {class} {onclick} data-drop-item={drop_item}>{ name }</a>
                    </>
                }
            }) }
            <span class="crumb-count" title="Items in this list, including nested ones">
                { if props.path.last() == Some(&crate::state::ORPHANS_ID) {
                    props.state.orphan_items().len()
                } else {
                    props.state.live_descendant_count(props.path.last().copied())
                } }
            </span>
        </nav>
    }
}

/// What's currently under the pointer while dragging an item: another row (to reorder
/// before), that row's chevron (to nest inside it), the gap after the last row (to move
/// to the end of the list), a breadcrumb (to nest inside that ancestor list), or the
/// "Lists" breadcrumb (to pull it out to the top level).
#[derive(Clone, Copy, PartialEq)]
pub enum DragHoverTarget {
    Reorder(Uuid),
    Nest(Uuid),
    End,
    Root,
}

/// Distance (px) from the top/bottom of the viewport within which an active drag
/// auto-scrolls the page.
const AUTOSCROLL_EDGE: f64 = 70.0;
/// Fastest the page auto-scrolls (px per tick) right at the very edge of the viewport.
const AUTOSCROLL_MAX_SPEED: f64 = 16.0;

/// How fast (and which direction) to auto-scroll for a drag pointer currently at
/// viewport-relative `y`: negative near the top, positive near the bottom, zero
/// everywhere else.
fn autoscroll_speed(y: f64) -> f64 {
    let Some(height) = web_sys::window()
        .and_then(|w| w.inner_height().ok())
        .and_then(|v| v.as_f64())
    else {
        return 0.0;
    };
    if y < AUTOSCROLL_EDGE {
        -((AUTOSCROLL_EDGE - y).max(0.0) / AUTOSCROLL_EDGE) * AUTOSCROLL_MAX_SPEED
    } else if y > height - AUTOSCROLL_EDGE {
        ((y - (height - AUTOSCROLL_EDGE)).max(0.0) / AUTOSCROLL_EDGE) * AUTOSCROLL_MAX_SPEED
    } else {
        0.0
    }
}

/// Minimum on-screen movement (px) before a mouse press turns into a drag.
const MOUSE_DRAG_THRESHOLD: f64 = 6.0;
/// How long a touch/pen must be held still before it arms into a drag.
const TOUCH_HOLD_MS: u32 = 280;
/// Movement (px) during the hold window that means "this is a scroll, not a hold".
const TOUCH_CANCEL_THRESHOLD: f64 = 10.0;

/// How often an active drag's auto-scroll advances the page.
const AUTOSCROLL_TICK_MS: u32 = 16;

#[derive(Clone)]
struct DragTracker {
    pointer_id: i32,
    start_x: f64,
    start_y: f64,
    is_touch: bool,
    /// The hold elapsed and this is now a real drag.
    active: bool,
    /// The touch moved before the hold elapsed, so it's a (native, inertial) scroll
    /// rather than a hold and must never arm into a drag.
    scrolling: bool,
    /// Where the row would land right now - the same slot the list is previewing, and
    /// what the drop commits, so releasing always does what the screen showed.
    last_target: Option<DragHoverTarget>,
}

/// Works out where the dragged row would land if the pointer were released at `(x, y)`.
///
/// Another row's chevron wins outright, since that's an explicit "put it inside this
/// one". Otherwise the slot is measured geometrically: the row goes before the first
/// other row whose midpoint sits below the pointer, or at the end when the pointer is
/// past them all. It has to be measured rather than hit-tested, because the list
/// previews the drop by moving the dragged row into the slot - so from the first preview
/// onwards, whatever is under the pointer is the dragged row itself.
fn hover_target_at(x: f64, y: f64, dragged_membership_id: Uuid) -> Option<DragHoverTarget> {
    let doc = web_sys::window()?.document()?;
    if let Some(el) = doc.element_from_point(x as f32, y as f32) {
        if let Ok(Some(nest)) = el.closest(".nest-target") {
            if nest.has_attribute("data-drop-root") {
                return Some(DragHoverTarget::Root);
            }
            if let Some(item_id) = nest
                .get_attribute("data-drop-item")
                .and_then(|id| Uuid::parse_str(&id).ok())
            {
                return Some(DragHoverTarget::Nest(item_id));
            }
        }
    }

    // Only rows that carry a membership id are droppable (see `interactive_drag`), and
    // they're returned in document order, which is the order they're drawn in.
    let rows = doc.query_selector_all("li[data-membership-id]").ok()?;
    let mut saw_other_row = false;
    for index in 0..rows.length() {
        let Some(row) = rows
            .get(index)
            .and_then(|node| node.dyn_into::<web_sys::Element>().ok())
        else {
            continue;
        };
        let Some(membership_id) = row
            .get_attribute("data-membership-id")
            .and_then(|id| Uuid::parse_str(&id).ok())
        else {
            continue;
        };
        if membership_id == dragged_membership_id {
            continue;
        }
        saw_other_row = true;
        let rect = row.get_bounding_client_rect();
        if y < rect.top() + rect.height() / 2.0 {
            return Some(DragHoverTarget::Reorder(membership_id));
        }
    }
    saw_other_row.then_some(DragHoverTarget::End)
}

/// Reorders `rows` for live drag preview: pulls the dragged row (and, if it's a depth-0
/// parent whose deeper descendants are also being shown, its subtree) out of its current
/// slot and reinserts it just before `before_membership_id`, or at the very end when
/// `None`. Purely a display-order computation - the real move only happens on drop.
pub fn reorder_preview_rows(
    rows: &[(Item, Membership, usize)],
    dragged_membership_id: Uuid,
    before_membership_id: Option<Uuid>,
) -> Vec<(Item, Membership, usize)> {
    if before_membership_id == Some(dragged_membership_id) {
        return rows.to_vec();
    }
    let Some(drag_idx) = rows.iter().position(|(_, m, _)| m.id == dragged_membership_id) else {
        return rows.to_vec();
    };
    let drag_depth = rows[drag_idx].2;
    let mut end = drag_idx + 1;
    while end < rows.len() && rows[end].2 > drag_depth {
        end += 1;
    }
    let mut result = rows.to_vec();
    let block: Vec<_> = result.drain(drag_idx..end).collect();
    let insert_at = match before_membership_id {
        Some(before_id) => result
            .iter()
            .position(|(_, m, _)| m.id == before_id)
            .unwrap_or(result.len()),
        None => result.len(),
    };
    result.splice(insert_at..insert_at, block);
    result
}

#[derive(Properties, PartialEq)]
pub struct ItemRowProps {
    pub state: UseReducerHandle<AppState>,
    pub item: Item,
    pub membership: Membership,
    pub on_open: Callback<Uuid>,
    pub on_edit: Callback<(Uuid, Uuid)>,
    /// Membership id of the item currently being dragged, shared across all rows so each
    /// one can switch its far-right control to a "drop to nest" chevron.
    pub dragging: Option<Uuid>,
    /// Current nest drop target, shared across all rows so the hovered chevron can
    /// highlight - reorder targets don't need this since the list is redrawn with the
    /// dragged row already in its prospective position instead.
    pub hover_nest_item: Option<Uuid>,
    pub on_drag_start: Callback<Uuid>,
    pub on_drag_hover: Callback<Option<DragHoverTarget>>,
    pub on_drag_end: Callback<()>,
    /// Nesting depth relative to the list currently being viewed: 0 for a direct child
    /// (the normal case), or more when the list has "show nested children" on and this
    /// row is a deeper descendant. Deeper rows are indented and, since dropping onto them
    /// for reorder/nest would silently misplace an item relative to its real parent,
    /// aren't drag sources or drop targets.
    #[prop_or(0)]
    pub depth: usize,
    /// Show the local/remote/both marker on the row.
    #[prop_or_default]
    pub remote_mode: bool,
}

#[function_component(ItemRow)]
pub fn item_row(props: &ItemRowProps) -> Html {
    // A plain `use_state` handle snapshots its value per-render, so a `Timeout` closure
    // created in one render (as the touch hold-to-arm timer is) would only ever see the
    // value from that render, never a later update - `use_mut_ref` gives real shared
    // mutable state instead, which every closure (however long-lived) reads live.
    let tracker: Rc<RefCell<Option<DragTracker>>> = use_mut_ref(|| None);
    let hold_timer: Rc<RefCell<Option<Timeout>>> = use_mut_ref(|| None);
    // Runs while an active drag's pointer sits near the top/bottom of the viewport, to
    // keep scrolling the page so the item can be dragged further than one screenful.
    let autoscroll_timer: Rc<RefCell<Option<Interval>>> = use_mut_ref(|| None);
    // Latest viewport position of the dragging pointer, so the auto-scroll tick can keep
    // re-measuring the drop slot while the page moves under a held-still pointer.
    let pointer_pos: Rc<RefCell<(f64, f64)>> = use_mut_ref(|| (0.0, 0.0));
    // Set right before a real (moved) drag ends, so the "click" event the browser still
    // fires right after pointerup doesn't also open/edit the row that was just dropped.
    let suppress_click: Rc<RefCell<bool>> = use_mut_ref(|| false);
    // True for the whole of a press/drag gesture, so the effect further down can track it
    // on the window. It can't be tracked on this row: previewing the drop moves the row
    // within the list, and moving a node in the DOM both drops its pointer capture and
    // takes it out from under the pointer, after which the gesture's own events go to
    // whichever row is now there and this one never sees its pointerup.
    let gesture_armed = use_state_eq(|| false);
    let item_main_ref = use_node_ref();

    let item = &props.item;
    let membership = &props.membership;
    let state = props.state.clone();
    let child_count = state.direct_child_count(item.id);
    let is_list = item.is_list && !item.is_note && !item.is_link;
    let is_dragging_this = props.dragging == Some(membership.id);
    let drag_active = props.dragging.is_some();
    let has_dates = item.due_at.is_some() || item.show_after.is_some() || item.hide_after.is_some();

    // Tapping the row opens the sub-list if this item is (or acts as) a list, navigates to
    // the URL if it's a link, otherwise edits it (so a task has to be opened before it can
    // be marked done - its row checkbox is display-only) - unless the tap is actually the tail end of a drag (the browser still
    // fires a click right after pointerup), in which case it's swallowed instead.
    let open_or_edit = {
        let on_open = props.on_open.clone();
        let on_edit = props.on_edit.clone();
        let suppress_click = suppress_click.clone();
        let id = item.id;
        let membership_id = membership.id;
        let navigate_in = is_list;
        let link_url = item
            .url
            .clone()
            .filter(|u| item.is_link && !u.trim().is_empty());
        Callback::from(move |_: MouseEvent| {
            if *suppress_click.borrow() {
                *suppress_click.borrow_mut() = false;
                return;
            }
            if let Some(url) = &link_url {
                open_url(url);
            } else if navigate_in {
                on_open.emit(id);
            } else {
                on_edit.emit((id, membership_id));
            }
        })
    };

    let edit = {
        let on_edit = props.on_edit.clone();
        let id = item.id;
        let membership_id = membership.id;
        Callback::from(move |e: MouseEvent| {
            e.stop_propagation();
            on_edit.emit((id, membership_id));
        })
    };

    // Drag-to-reorder/nest: press anywhere on the row (other than the checkbox/buttons)
    // and hold. A mouse starts dragging as soon as it moves past a small threshold. A
    // touch/pen needs a brief hold first. The row keeps native vertical scrolling
    // (`.item-main { touch-action: pan-y }`), so a finger that moves before the hold
    // elapses just scrolls the page, with the browser's own momentum; once the hold has
    // armed a drag, the row's touchmove listener below cancels the native scroll.
    let interactive_drag = props.depth == 0;
    let on_pointer_down = {
        let tracker = tracker.clone();
        let hold_timer = hold_timer.clone();
        let suppress_click = suppress_click.clone();
        let gesture_armed = gesture_armed.clone();
        let on_drag_start = props.on_drag_start.clone();
        let membership_id = membership.id;
        Callback::from(move |e: PointerEvent| {
            if !interactive_drag || e.button() != 0 {
                return;
            }
            // A drag that ended over another row never gets a click of its own to spend
            // the suppression on, so clear it here: whatever this new press turns into,
            // it starts with a clean slate.
            *suppress_click.borrow_mut() = false;
            let is_touch = e.pointer_type() == "touch" || e.pointer_type() == "pen";
            let pointer_id = e.pointer_id();
            let start_x = e.client_x() as f64;
            let start_y = e.client_y() as f64;
            *tracker.borrow_mut() = Some(DragTracker {
                pointer_id,
                start_x,
                start_y,
                is_touch,
                active: false,
                scrolling: false,
                last_target: None,
            });
            gesture_armed.set(true);

            if let Some(target) = e.target() {
                if let Ok(el) = target.dyn_into::<web_sys::Element>() {
                    if let Ok(Some(item_main)) = el.closest(".item-main") {
                        let _ = item_main.set_pointer_capture(pointer_id);
                    }
                }
            }

            if is_touch {
                let tracker2 = tracker.clone();
                let on_drag_start2 = on_drag_start.clone();
                let timeout = Timeout::new(TOUCH_HOLD_MS, move || {
                    let mut armed = false;
                    if let Some(t) = tracker2.borrow_mut().as_mut() {
                        if t.pointer_id == pointer_id && !t.active && !t.scrolling {
                            t.active = true;
                            armed = true;
                        }
                    }
                    if armed {
                        on_drag_start2.emit(membership_id);
                    }
                });
                *hold_timer.borrow_mut() = Some(timeout);
            }
        })
    };

    let on_pointer_cancel = {
        let tracker = tracker.clone();
        let hold_timer = hold_timer.clone();
        let autoscroll_timer = autoscroll_timer.clone();
        let suppress_click = suppress_click.clone();
        let gesture_armed = gesture_armed.clone();
        let on_drag_hover = props.on_drag_hover.clone();
        let on_drag_end = props.on_drag_end.clone();
        Callback::from(move |_: PointerEvent| {
            *hold_timer.borrow_mut() = None;
            *autoscroll_timer.borrow_mut() = None;
            gesture_armed.set(false);
            let was_active = tracker.borrow().as_ref().is_some_and(|t| t.active);
            *tracker.borrow_mut() = None;
            if was_active {
                *suppress_click.borrow_mut() = true;
                on_drag_hover.emit(None);
                on_drag_end.emit(());
            }
        })
    };

    let on_pointer_move = {
        let tracker = tracker.clone();
        let hold_timer = hold_timer.clone();
        let autoscroll_timer = autoscroll_timer.clone();
        let pointer_pos = pointer_pos.clone();
        let on_drag_start = props.on_drag_start.clone();
        let on_drag_hover = props.on_drag_hover.clone();
        let on_pointer_cancel = on_pointer_cancel.clone();
        let membership_id = membership.id;
        Callback::from(move |e: PointerEvent| {
            let Some(mut t) = tracker.borrow().clone() else {
                return;
            };
            if t.pointer_id != e.pointer_id() {
                return;
            }
            // The button (or finger) came up somewhere we never saw the pointerup - off
            // the window, say. End the gesture rather than let a later move resume it.
            if (e.buttons() & 1) == 0 {
                on_pointer_cancel.emit(e);
                return;
            }
            let x = e.client_x() as f64;
            let y = e.client_y() as f64;

            if t.active {
                e.prevent_default();
                let target = hover_target_at(x, y, membership_id);
                t.last_target = target;
                *tracker.borrow_mut() = Some(t);
                *pointer_pos.borrow_mut() = (x, y);
                on_drag_hover.emit(target);

                if autoscroll_speed(y) == 0.0 {
                    *autoscroll_timer.borrow_mut() = None;
                } else if autoscroll_timer.borrow().is_none() {
                    let pointer_pos = pointer_pos.clone();
                    let tracker = tracker.clone();
                    let on_drag_hover = on_drag_hover.clone();
                    *autoscroll_timer.borrow_mut() =
                        Some(Interval::new(AUTOSCROLL_TICK_MS, move || {
                            let (x, y) = *pointer_pos.borrow();
                            let speed = autoscroll_speed(y);
                            if speed == 0.0 {
                                return;
                            }
                            if let Some(win) = web_sys::window() {
                                win.scroll_by_with_x_and_y(0.0, speed);
                            }
                            // The rows just slid under a pointer that hasn't moved, so
                            // the slot has to be re-measured for the preview to follow.
                            let target = hover_target_at(x, y, membership_id);
                            if let Some(t) = tracker.borrow_mut().as_mut() {
                                t.last_target = target;
                            }
                            on_drag_hover.emit(target);
                        }));
                }
                return;
            }

            if t.scrolling {
                return;
            }

            let dx = x - t.start_x;
            let dy = y - t.start_y;
            if t.is_touch {
                // Moved before the hold armed: it's a scroll, which the browser handles
                // natively (usually it also sends a pointercancel once it takes over).
                if dx.abs() > TOUCH_CANCEL_THRESHOLD || dy.abs() > TOUCH_CANCEL_THRESHOLD {
                    *hold_timer.borrow_mut() = None;
                    t.scrolling = true;
                    *tracker.borrow_mut() = Some(t);
                }
                return;
            }

            if dx.abs() <= MOUSE_DRAG_THRESHOLD && dy.abs() <= MOUSE_DRAG_THRESHOLD {
                return;
            }
            let target = hover_target_at(x, y, membership_id);
            t.active = true;
            t.last_target = target;
            *tracker.borrow_mut() = Some(t);
            *pointer_pos.borrow_mut() = (x, y);
            on_drag_start.emit(membership_id);
            e.prevent_default();
            on_drag_hover.emit(target);
        })
    };

    let on_pointer_up = {
        let tracker = tracker.clone();
        let hold_timer = hold_timer.clone();
        let autoscroll_timer = autoscroll_timer.clone();
        let suppress_click = suppress_click.clone();
        let gesture_armed = gesture_armed.clone();
        let state = state.clone();
        let on_drag_hover = props.on_drag_hover.clone();
        let on_drag_end = props.on_drag_end.clone();
        let membership_id = membership.id;
        Callback::from(move |e: PointerEvent| {
            let Some(t) = tracker.borrow().clone() else {
                return;
            };
            if t.pointer_id != e.pointer_id() {
                return;
            }
            *hold_timer.borrow_mut() = None;
            *autoscroll_timer.borrow_mut() = None;
            *tracker.borrow_mut() = None;
            gesture_armed.set(false);
            if t.active {
                *suppress_click.borrow_mut() = true;
                // Commit the slot the list has been previewing all along, rather than
                // re-deriving one from the drop point.
                match t.last_target {
                    Some(DragHoverTarget::Reorder(before_id)) => {
                        state.dispatch(Action::MoveBefore {
                            membership_id,
                            before_id,
                        });
                    }
                    Some(DragHoverTarget::Nest(target_item_id)) => {
                        state.dispatch(Action::MoveInto {
                            membership_id,
                            target_item_id,
                        });
                    }
                    Some(DragHoverTarget::End) => {
                        state.dispatch(Action::MoveToEnd { membership_id });
                    }
                    Some(DragHoverTarget::Root) => {
                        state.dispatch(Action::MoveToRoot { membership_id });
                    }
                    None => {}
                }
                on_drag_hover.emit(None);
                on_drag_end.emit(());
            }
        })
    };

    // The gesture is followed on the window, not on this row, for as long as it lasts -
    // see `gesture_armed`. Registering from an effect (rather than from the pointerdown
    // handler) means the listeners are torn down by Yew during a render, instead of a
    // listener having to drop itself from inside its own callback.
    {
        let on_pointer_move = on_pointer_move.clone();
        let on_pointer_up = on_pointer_up.clone();
        let on_pointer_cancel = on_pointer_cancel.clone();
        use_effect_with(*gesture_armed, move |armed| {
            let mut listeners: Vec<EventListener> = Vec::new();
            if *armed {
                if let Some(window) = web_sys::window() {
                    listeners.push(EventListener::new_with_options(
                        &window,
                        "pointermove",
                        EventListenerOptions::enable_prevent_default(),
                        move |e| {
                            if let Some(e) = e.dyn_ref::<PointerEvent>() {
                                on_pointer_move.emit(e.clone());
                            }
                        },
                    ));
                    listeners.push(EventListener::new(&window, "pointerup", move |e| {
                        if let Some(e) = e.dyn_ref::<PointerEvent>() {
                            on_pointer_up.emit(e.clone());
                        }
                    }));
                    listeners.push(EventListener::new(&window, "pointercancel", move |e| {
                        if let Some(e) = e.dyn_ref::<PointerEvent>() {
                            on_pointer_cancel.emit(e.clone());
                        }
                    }));
                }
            }
            move || drop(listeners)
        });
    }

    // Once a touch hold has armed a drag, stop the browser from also scrolling the page
    // under the finger. This has to be a non-passive listener that's already on the row
    // when the touch starts - one added later (or Yew's own, which are passive) can't
    // cancel the scroll. Touch events keep targeting the node the touch started on even
    // after the drag preview moves it within the list.
    {
        let tracker = tracker.clone();
        let item_main_ref = item_main_ref.clone();
        use_effect_with((), move |_| {
            let listener = item_main_ref.cast::<web_sys::Element>().map(|el| {
                EventListener::new_with_options(
                    &el,
                    "touchmove",
                    EventListenerOptions::enable_prevent_default(),
                    move |e| {
                        if tracker.borrow().as_ref().is_some_and(|t| t.active) {
                            e.prevent_default();
                        }
                    },
                )
            });
            move || drop(listener)
        });
    }

    let stop_pointer_down = Callback::from(|e: PointerEvent| e.stop_propagation());

    let notes_preview = item
        .notes
        .as_deref()
        .and_then(|n| n.lines().next())
        .map(|line| line.trim())
        .filter(|line| !line.is_empty());

    let is_nest_hover = props.hover_nest_item == Some(item.id);

    let row_class = classes!(
        "item",
        item.done.then_some("done"),
        (!membership.visible).then_some("hidden-row"),
        is_dragging_this.then_some("dragging"),
        is_nest_hover.then_some("nest-hover"),
        (props.depth > 0).then_some("nested-row")
    );
    let shows_nest_target = drag_active && !is_dragging_this && interactive_drag;
    // A nested row's own true parent differs from the list currently being viewed, so it
    // isn't a valid drag source or drop target (see `interactive_drag` above) - dropping
    // onto one would silently misplace an item relative to its real parent.
    let membership_attr = interactive_drag.then(|| membership.id.to_string());
    let indent_style = (props.depth > 0).then(|| format!("padding-left: {}ch;", props.depth));

    html! {
        <li class={row_class} data-membership-id={membership_attr}>
            <div
                ref={item_main_ref}
                class="item-main"
                style={indent_style}
                onclick={open_or_edit}
                onpointerdown={on_pointer_down}
                onpointerup={on_pointer_up}
                onpointercancel={on_pointer_cancel}
            >
                if is_nest_hover {
                    <span class="nest-hover-icon" aria-hidden="true">{ chevron_icon(16) }</span>
                } else if item.is_note {
                    { note_icon() }
                } else if item.is_link {
                    { link_icon() }
                } else if is_list {
                    { list_icon() }
                } else {
                    // Display-only: taps fall through to the row, which opens the editor.
                    <input
                        type="checkbox"
                        class="row-check"
                        checked={item.done}
                        tabindex="-1"
                        aria-hidden="true"
                    />
                }
                <div class="item-title-group">
                    <span class="item-text">{ item.display_text() }</span>
                    if let Some(preview) = notes_preview {
                        <span class="item-notes-preview">{ preview }</span>
                    }
                </div>
                if child_count > 0 {
                    <span class="child-count">{ child_count }</span>
                }
                if has_dates {
                    <span class="dates-icon" title="Has scheduled dates">
                        { calendar_icon() }
                    </span>
                }
                if props.remote_mode {
                    { sync_marker(state.sync_info.get(&item.id)) }
                }
                <button
                    class={classes!("edit-btn", shows_nest_target.then_some("drag-placeholder"))}
                    onclick={edit}
                    onpointerdown={stop_pointer_down.clone()}
                    title="Edit"
                    aria-label="Edit"
                >
                    { edit_icon() }
                </button>
            </div>
            if shows_nest_target {
                <span
                    class={classes!("nest-target", is_nest_hover.then_some("drag-over"))}
                    title="Drop to move inside"
                    data-drop-item={item.id.to_string()}
                    onpointerdown={stop_pointer_down}
                >
                    { chevron_icon(20) }
                </span>
            }
        </li>
    }
}

#[derive(Properties, PartialEq)]
pub struct ItemEditorProps {
    pub state: UseReducerHandle<AppState>,
    pub item_id: Uuid,
    pub membership_id: Uuid,
    pub on_close: Callback<()>,
    pub on_manage_lists: Callback<Uuid>,
    /// Show the item's server status and the "Remote" menu.
    #[prop_or_default]
    pub remote_mode: bool,
    /// Fired after a sync replaced this item with the server's newer copy, so the editor
    /// can be rebuilt from it instead of showing the stale text.
    #[prop_or_default]
    pub on_pulled: Callback<String>,
    /// Message to show on first render - set after a pull, since the editor is rebuilt
    /// and would otherwise lose the message that explains why its contents changed.
    #[prop_or_default]
    pub initial_message: Option<String>,
}

#[function_component(ItemEditor)]
pub fn item_editor(props: &ItemEditorProps) -> Html {
    let Some(item) = props.state.items.get(&props.item_id).cloned() else {
        return html! {};
    };
    let state = props.state.clone();
    let membership = state.memberships.get(&props.membership_id).cloned();

    let text = use_state(|| item.text.clone());
    let url = use_state(|| item.url.clone().unwrap_or_default());
    let notes = use_state(|| item.notes.clone().unwrap_or_default());
    // Once true, the notes field stays large for the rest of this editing session.
    let large_notes = use_state(|| item.is_note || item.notes.is_some());
    let confirm_remove = use_state(|| false);
    let remove_children = use_state(|| true);
    // Collapsed by default - the due date/show/hide/repeat section is the least commonly
    // touched part of the form and takes up a lot of room when expanded.
    let show_dates = use_state(|| false);

    let due_input = use_state(|| item.due_at.map(to_datetime_local_value).unwrap_or_default());

    let show_mode = use_state(|| {
        if item.show_before_due_amount.is_some() && item.show_before_due_unit.is_some() {
            ShowMode::BeforeDue
        } else if item.show_after.is_some() {
            ShowMode::Fixed
        } else {
            ShowMode::Always
        }
    });
    let show_amount = use_state(|| item.show_before_due_amount.unwrap_or(1).to_string());
    let show_unit = use_state(|| {
        item.show_before_due_unit
            .clone()
            .unwrap_or_else(|| "days".to_string())
    });
    let show_fixed_input = use_state(|| {
        (*show_mode == ShowMode::Fixed)
            .then(|| item.show_after)
            .flatten()
            .map(to_datetime_local_value)
            .unwrap_or_default()
    });

    let hide_mode = use_state(|| {
        if item.hide_after_created_amount.is_some() && item.hide_after_created_unit.is_some() {
            HideMode::AfterCreated
        } else if item.hide_after.is_some() {
            HideMode::Fixed
        } else {
            HideMode::Never
        }
    });
    let hide_amount = use_state(|| item.hide_after_created_amount.unwrap_or(1).to_string());
    let hide_unit = use_state(|| {
        item.hide_after_created_unit
            .clone()
            .unwrap_or_else(|| "days".to_string())
    });
    let hide_fixed_input = use_state(|| {
        (*hide_mode == HideMode::Fixed)
            .then(|| item.hide_after)
            .flatten()
            .map(to_datetime_local_value)
            .unwrap_or_default()
    });

    let recur_enabled = use_state(|| item.recur_amount.is_some() && item.recur_unit.is_some());
    let recur_amount = use_state(|| item.recur_amount.unwrap_or(1).to_string());
    let recur_unit = use_state(|| item.recur_unit.clone().unwrap_or_else(|| "days".to_string()));

    let on_text_input = {
        let text = text.clone();
        Callback::from(move |e: InputEvent| {
            let input: HtmlInputElement = e.target_unchecked_into();
            text.set(input.value());
        })
    };

    let on_url_input = {
        let url = url.clone();
        Callback::from(move |e: InputEvent| {
            let input: HtmlInputElement = e.target_unchecked_into();
            url.set(input.value());
        })
    };

    let open_link = {
        let url = url.clone();
        Callback::from(move |_: MouseEvent| {
            let target = url.trim();
            if !target.is_empty() {
                open_url(target);
            }
        })
    };

    let on_notes_input = {
        let notes = notes.clone();
        let large_notes = large_notes.clone();
        Callback::from(move |e: InputEvent| {
            let input: web_sys::HtmlTextAreaElement = e.target_unchecked_into();
            let value = input.value();
            if !value.trim().is_empty() {
                large_notes.set(true);
            }
            notes.set(value);
        })
    };

    let on_due_input = {
        let due_input = due_input.clone();
        Callback::from(move |e: InputEvent| {
            let input: HtmlInputElement = e.target_unchecked_into();
            due_input.set(input.value());
        })
    };
    let on_show_mode_change = {
        let show_mode = show_mode.clone();
        Callback::from(move |e: Event| {
            let select: web_sys::HtmlSelectElement = e.target_unchecked_into();
            show_mode.set(ShowMode::from_str(&select.value()));
        })
    };
    let on_show_amount_input = {
        let show_amount = show_amount.clone();
        Callback::from(move |e: InputEvent| {
            let input: HtmlInputElement = e.target_unchecked_into();
            show_amount.set(input.value());
        })
    };
    let on_show_unit_change = {
        let show_unit = show_unit.clone();
        Callback::from(move |e: Event| {
            let select: web_sys::HtmlSelectElement = e.target_unchecked_into();
            show_unit.set(select.value());
        })
    };
    let on_show_fixed_input = {
        let show_fixed_input = show_fixed_input.clone();
        Callback::from(move |e: InputEvent| {
            let input: HtmlInputElement = e.target_unchecked_into();
            show_fixed_input.set(input.value());
        })
    };
    let on_hide_mode_change = {
        let hide_mode = hide_mode.clone();
        Callback::from(move |e: Event| {
            let select: web_sys::HtmlSelectElement = e.target_unchecked_into();
            hide_mode.set(HideMode::from_str(&select.value()));
        })
    };
    let on_hide_amount_input = {
        let hide_amount = hide_amount.clone();
        Callback::from(move |e: InputEvent| {
            let input: HtmlInputElement = e.target_unchecked_into();
            hide_amount.set(input.value());
        })
    };
    let on_hide_unit_change = {
        let hide_unit = hide_unit.clone();
        Callback::from(move |e: Event| {
            let select: web_sys::HtmlSelectElement = e.target_unchecked_into();
            hide_unit.set(select.value());
        })
    };
    let on_hide_fixed_input = {
        let hide_fixed_input = hide_fixed_input.clone();
        Callback::from(move |e: InputEvent| {
            let input: HtmlInputElement = e.target_unchecked_into();
            hide_fixed_input.set(input.value());
        })
    };
    let on_recur_enabled_click = {
        let recur_enabled = recur_enabled.clone();
        Callback::from(move |_: MouseEvent| recur_enabled.set(!*recur_enabled))
    };
    let on_recur_amount_input = {
        let recur_amount = recur_amount.clone();
        Callback::from(move |e: InputEvent| {
            let input: HtmlInputElement = e.target_unchecked_into();
            recur_amount.set(input.value());
        })
    };
    let on_recur_unit_change = {
        let recur_unit = recur_unit.clone();
        Callback::from(move |e: Event| {
            let select: web_sys::HtmlSelectElement = e.target_unchecked_into();
            recur_unit.set(select.value());
        })
    };

    let toggle_nested_children = {
        let state = state.clone();
        let id = item.id;
        let current = item.show_nested_children;
        Callback::from(move |_: MouseEvent| {
            state.dispatch(Action::SetShowNestedChildren {
                item_id: id,
                value: !current,
            })
        })
    };

    let remote_open = use_state(|| false);
    let remote_busy = use_state(|| false);
    let remote_message = use_state(|| props.initial_message.clone().map(|m| (true, m)));
    let remote_ref = use_node_ref();
    use_click_outside(remote_ref.clone(), remote_open.clone());

    let remote_action = |pull: bool| {
        let remote_open = remote_open.clone();
        let remote_busy = remote_busy.clone();
        let remote_message = remote_message.clone();
        let state = state.clone();
        let on_pulled = props.on_pulled.clone();
        let id = item.id;
        Callback::from(move |_: MouseEvent| {
            remote_open.set(false);
            if *remote_busy {
                return;
            }
            remote_busy.set(true);
            remote_message.set(None);
            let remote_busy = remote_busy.clone();
            let remote_message = remote_message.clone();
            let state = state.clone();
            let on_pulled = on_pulled.clone();
            spawn_local(async move {
                let result = sync::sync_item(id, pull).await;
                let pulled = result == Ok(ItemSyncOutcome::Pulled);
                let message = match result {
                    Ok(ItemSyncOutcome::Uploaded) => (true, "Uploaded to the server.".to_string()),
                    Ok(ItemSyncOutcome::AlreadyInSync) => {
                        (true, "Already in sync with the server.".to_string())
                    }
                    Ok(ItemSyncOutcome::Pulled) => (
                        true,
                        "The server had a newer version; it replaced this one.".to_string(),
                    ),
                    Ok(ItemSyncOutcome::ServerNewer) => (
                        false,
                        "The server has a newer version, so nothing was uploaded. Use \u{201c}Sync with server\u{201d} to pull it."
                            .to_string(),
                    ),
                    Err(msg) => (false, msg),
                };
                state.dispatch(Action::Reload);
                remote_busy.set(false);
                if pulled {
                    on_pulled.emit(message.1.clone());
                }
                remote_message.set(Some(message));
            });
        })
    };
    let push_to_server = remote_action(false);
    let sync_with_server = remote_action(true);
    let toggle_remote_menu = {
        let remote_open = remote_open.clone();
        Callback::from(move |_: MouseEvent| remote_open.set(!*remote_open))
    };
    let item_sync = state.sync_info.get(&item.id).copied();

    let close = {
        let on_close = props.on_close.clone();
        Callback::from(move |_: MouseEvent| on_close.emit(()))
    };

    let copy_text = {
        let text = text.clone();
        Callback::from(move |_: MouseEvent| {
            if let Some(window) = web_sys::window() {
                let _ = window.navigator().clipboard().write_text(&text);
            }
        })
    };

    let save = {
        let state = state.clone();
        let id = item.id;
        let text = text.clone();
        let url = url.clone();
        let is_link = item.is_link;
        let notes = notes.clone();
        let due_input = due_input.clone();
        let show_mode = show_mode.clone();
        let show_amount = show_amount.clone();
        let show_unit = show_unit.clone();
        let show_fixed_input = show_fixed_input.clone();
        let hide_mode = hide_mode.clone();
        let hide_amount = hide_amount.clone();
        let hide_unit = hide_unit.clone();
        let hide_fixed_input = hide_fixed_input.clone();
        let recur_enabled = recur_enabled.clone();
        let recur_amount = recur_amount.clone();
        let recur_unit = recur_unit.clone();
        let on_close = props.on_close.clone();
        Callback::from(move |_: MouseEvent| {
            let trimmed = text.trim().to_string();
            // A new item held back as a draft is only added now; with nothing typed into it,
            // closing (which discards the draft) is all there is to do.
            if store::is_draft(id) {
                if trimmed.is_empty() && !(is_link && !url.trim().is_empty()) {
                    on_close.emit(());
                    return;
                }
                state.dispatch(Action::CommitDraft);
            }
            // A link's text may be blank - its row then shows the URL instead.
            if !trimmed.is_empty() || is_link {
                state.dispatch(Action::UpdateText {
                    item_id: id,
                    text: trimmed,
                });
            }
            if is_link {
                state.dispatch(Action::UpdateUrl {
                    item_id: id,
                    url: (*url).clone(),
                });
            }
            state.dispatch(Action::UpdateNotes {
                item_id: id,
                notes: (*notes).clone(),
            });

            let due_at = from_datetime_local_value(&due_input);
            let mut update = crate::state::ScheduleUpdate {
                due_at,
                ..Default::default()
            };
            match *show_mode {
                ShowMode::Always => {}
                ShowMode::BeforeDue => {
                    if let Ok(amount) = show_amount.parse::<i64>() {
                        update.show_before_due_amount = Some(amount);
                        update.show_before_due_unit = Some((*show_unit).clone());
                    }
                }
                ShowMode::Fixed => {
                    update.show_at_fixed = from_datetime_local_value(&show_fixed_input);
                }
            }
            match *hide_mode {
                HideMode::Never => {}
                HideMode::AfterCreated => {
                    if let Ok(amount) = hide_amount.parse::<i64>() {
                        update.hide_after_created_amount = Some(amount);
                        update.hide_after_created_unit = Some((*hide_unit).clone());
                    }
                }
                HideMode::Fixed => {
                    update.hide_at_fixed = from_datetime_local_value(&hide_fixed_input);
                }
            }
            if *recur_enabled {
                if let Ok(amount) = recur_amount.parse::<i64>() {
                    update.recur_amount = Some(amount);
                    update.recur_unit = Some((*recur_unit).clone());
                }
            }
            state.dispatch(Action::UpdateSchedule {
                item_id: id,
                update,
            });

            on_close.emit(());
        })
    };

    // Saves any pending edits, then marks the task done (or not done) and closes. Runs
    // after the schedule update so a just-set recurrence is honored.
    let toggle_done = {
        let save = save.clone();
        let state = state.clone();
        let id = item.id;
        Callback::from(move |e: MouseEvent| {
            save.emit(e);
            state.dispatch(Action::ToggleDone(id));
        })
    };

    let convert_to = |is_note: bool, is_list: bool, is_link: bool| {
        let state = state.clone();
        let id = item.id;
        Callback::from(move |_: MouseEvent| {
            state.dispatch(Action::SetItemKind {
                item_id: id,
                is_note,
                is_list,
                is_link,
            })
        })
    };

    let kind_label = if item.is_note {
        "note"
    } else if item.is_link {
        "link"
    } else if item.is_list {
        "list"
    } else {
        "task"
    };

    let membership_visible = membership.as_ref().map(|m| m.visible).unwrap_or(true);

    let toggle_visible = membership.as_ref().map(|m| {
        let state = state.clone();
        let membership_id = m.id;
        Callback::from(move |_: MouseEvent| state.dispatch(Action::ToggleVisible(membership_id)))
    });

    let toggle_dates = {
        let show_dates = show_dates.clone();
        Callback::from(move |_: MouseEvent| show_dates.set(!*show_dates))
    };

    let manage_lists = {
        let on_manage_lists = props.on_manage_lists.clone();
        let id = item.id;
        Callback::from(move |_: MouseEvent| on_manage_lists.emit(id))
    };

    let open_confirm_remove = {
        let confirm_remove = confirm_remove.clone();
        Callback::from(move |_: MouseEvent| confirm_remove.set(true))
    };

    let cancel_remove = {
        let confirm_remove = confirm_remove.clone();
        Callback::from(move |_: MouseEvent| confirm_remove.set(false))
    };

    let toggle_remove_children = {
        let remove_children = remove_children.clone();
        Callback::from(move |_: MouseEvent| remove_children.set(!*remove_children))
    };

    let confirm_remove_click = {
        let state = state.clone();
        let id = item.id;
        let remove_children = remove_children.clone();
        let confirm_remove = confirm_remove.clone();
        let on_close = props.on_close.clone();
        Callback::from(move |_: MouseEvent| {
            state.dispatch(Action::RemoveItem {
                item_id: id,
                remove_children: *remove_children,
            });
            confirm_remove.set(false);
            on_close.emit(());
        })
    };

    let removable_children = state.only_child_descendant_ids(item.id).len();
    // Not added yet: there's nothing to remove or push, and Cancel already discards it.
    let is_draft = store::is_draft(item.id);

    html! {
        <div class="editor-overlay item-editor-page">
            <div class={classes!("editor", "item-editor", (*large_notes).then_some("editor-large"))}>
                <h2 class="editor-title" style={title_font_size(&text)}>
                    { if item.is_link && text.trim().is_empty() { (*url).clone() } else { (*text).clone() } }
                </h2>
                <label class="editor-field">
                    <span class="editor-field-label">
                        { "Text" }
                        <button
                            type="button"
                            class="copy-btn"
                            onclick={copy_text}
                            title="Copy text"
                            aria-label="Copy text"
                        >
                            { copy_icon() }
                        </button>
                    </span>
                    <input
                        type="text"
                        value={(*text).clone()}
                        oninput={on_text_input}
                        placeholder={item.is_link.then_some("Optional - the URL is shown when blank")}
                    />
                </label>
                if item.is_link {
                    <label class="editor-field">
                        <span class="editor-field-label">
                            { "URL" }
                            <button type="button" class="copy-btn" onclick={open_link} title="Open link" aria-label="Open link">
                                { link_icon() }
                            </button>
                        </span>
                        <input type="url" value={(*url).clone()} oninput={on_url_input} placeholder="https://..." />
                    </label>
                }
                <label class="editor-field editor-notes-field">
                    <span>{ "Notes" }</span>
                    <textarea
                        class={classes!("notes", (*large_notes).then_some("notes-large"))}
                        placeholder="Details..."
                        oninput={on_notes_input}
                        value={(*notes).clone()}
                    />
                </label>
                <div class="editor-type">
                    <span>{ format!("Currently a {kind_label}") }</span>
                    <div class="editor-type-actions">
                        if kind_label != "note" {
                            <button onclick={convert_to(true, false, false)}>{ "Convert to note" }</button>
                        }
                        if kind_label != "list" {
                            <button onclick={convert_to(false, true, false)}>{ "Convert to list" }</button>
                        }
                        if kind_label != "task" {
                            <button onclick={convert_to(false, false, false)}>{ "Convert to task" }</button>
                        }
                        if kind_label != "link" {
                            <button onclick={convert_to(false, false, true)}>{ "Convert to link" }</button>
                        }
                    </div>
                </div>
                if *show_dates {
                <div class="editor-schedule">
                    <label class="editor-field">
                        <span>{ "Due date" }</span>
                        <input type="datetime-local" value={(*due_input).clone()} oninput={on_due_input} />
                    </label>
                    <div class="editor-schedule-row">
                        <span>{ "Show" }</span>
                        <select class="mode-select" onchange={on_show_mode_change} value={show_mode.as_str()}>
                            <option value="always" selected={*show_mode == ShowMode::Always}>{ "Always" }</option>
                            <option value="before_due" selected={*show_mode == ShowMode::BeforeDue}>{ "Before due date" }</option>
                            <option value="fixed" selected={*show_mode == ShowMode::Fixed}>{ "At date/time" }</option>
                        </select>
                        if *show_mode == ShowMode::BeforeDue {
                            <input
                                type="number"
                                min="0"
                                class="amount-input"
                                value={(*show_amount).clone()}
                                oninput={on_show_amount_input}
                            />
                            { time_unit_select(&show_unit, on_show_unit_change) }
                            <span class="editor-schedule-hint">{ "before due" }</span>
                        } else if *show_mode == ShowMode::Fixed {
                            <input
                                type="datetime-local"
                                value={(*show_fixed_input).clone()}
                                oninput={on_show_fixed_input}
                            />
                        }
                    </div>
                    <div class="editor-schedule-row">
                        <span>{ "Hide" }</span>
                        <select class="mode-select" onchange={on_hide_mode_change} value={hide_mode.as_str()}>
                            <option value="never" selected={*hide_mode == HideMode::Never}>{ "Never" }</option>
                            <option value="after_created" selected={*hide_mode == HideMode::AfterCreated}>{ "After created" }</option>
                            <option value="fixed" selected={*hide_mode == HideMode::Fixed}>{ "At date/time" }</option>
                        </select>
                        if *hide_mode == HideMode::AfterCreated {
                            <input
                                type="number"
                                min="0"
                                class="amount-input"
                                value={(*hide_amount).clone()}
                                oninput={on_hide_amount_input}
                            />
                            { time_unit_select(&hide_unit, on_hide_unit_change) }
                        } else if *hide_mode == HideMode::Fixed {
                            <input
                                type="datetime-local"
                                value={(*hide_fixed_input).clone()}
                                oninput={on_hide_fixed_input}
                            />
                        }
                    </div>
                    <div class="editor-schedule-row">
                        <label class="editor-schedule-recur-toggle">
                            <input type="checkbox" checked={*recur_enabled} onclick={on_recur_enabled_click} />
                            { " Repeats every" }
                        </label>
                        if *recur_enabled {
                            <input
                                type="number"
                                min="1"
                                class="amount-input"
                                value={(*recur_amount).clone()}
                                oninput={on_recur_amount_input}
                            />
                            { time_unit_select(&recur_unit, on_recur_unit_change) }
                        }
                    </div>
                    if item.is_list {
                        <label class="editor-schedule-recur-toggle">
                            <input
                                type="checkbox"
                                checked={item.show_nested_children}
                                onclick={toggle_nested_children}
                            />
                            { " Show multiple levels of children in this list" }
                        </label>
                    }
                </div>
                }
                <div class="editor-secondary-actions">
                    <button type="button" onclick={toggle_dates}>{ "Dates" }</button>
                    if let Some(toggle_visible) = toggle_visible {
                        <button onclick={toggle_visible}>
                            { if membership_visible { "Hide" } else { "Show" } }
                        </button>
                    }
                    <button onclick={manage_lists}>{ "Lists" }</button>
                    if props.remote_mode && !is_draft {
                        <div class="remote-menu" ref={remote_ref}>
                            <button type="button" onclick={toggle_remote_menu} disabled={*remote_busy}>
                                { if *remote_busy { "Working..." } else { "Remote" } }
                            </button>
                            if *remote_open {
                                <div class="settings-dropdown remote-dropdown">
                                    <button class="settings-item" onclick={push_to_server}>
                                        { "Push to server" }
                                    </button>
                                    <button class="settings-item" onclick={sync_with_server}>
                                        { "Sync with server" }
                                    </button>
                                </div>
                            }
                        </div>
                    }
                    if !is_draft {
                        <button class="remove" onclick={open_confirm_remove}>{ "Remove" }</button>
                    }
                </div>
                if *confirm_remove {
                    <div class="confirm-remove">
                        <p>
                            { "Remove \u{201c}" }{ item.display_text() }{ "\u{201d}?" }
                            if removable_children > 0 {
                                { format!(" It has {removable_children} item(s) that only live here.") }
                            }
                        </p>
                        if removable_children > 0 {
                            <label class="confirm-children">
                                <input type="checkbox" checked={*remove_children} onclick={toggle_remove_children} />
                                { format!(" Also remove {removable_children} child item(s)") }
                            </label>
                        }
                        <div class="confirm-actions">
                            <button class="remove" onclick={confirm_remove_click}>{ "Remove" }</button>
                            <button onclick={cancel_remove}>{ "Cancel" }</button>
                        </div>
                    </div>
                }
                <div class="editor-meta">
                    <div>{ "Created: " }{ format_ts(&item.created_at) }</div>
                    <div>{ "Updated: " }{ format_ts(&item.updated_at) }</div>
                    if props.remote_mode {
                        <div class="remote-status">
                            { "Uploaded: " }
                            { match item_sync {
                                None => "Not uploaded".to_string(),
                                Some(info) => match (info.status(), info.pushed_at) {
                                    (SyncStatus::LocalOnly, _) => "Not uploaded".to_string(),
                                    (_, Some(at)) => format_ts(&at),
                                    (_, None) => "Yes (time not recorded)".to_string(),
                                },
                            } }
                        </div>
                        if let Some(info) = item_sync {
                            <div class={classes!("remote-status", sync_status_class(info.status()))}>
                                <span class="sync-icon">{ sync_icon(info.status()) }</span>
                                { " " }{ sync_status_label(info.status()) }
                            </div>
                        }
                        if let Some((ok, msg)) = &*remote_message {
                            <div class={classes!("remote-message", (!*ok).then_some("remote-error"))}>
                                { msg }
                            </div>
                        }
                    }
                </div>
                <div class="editor-actions">
                    if kind_label == "task" {
                        <button class="done-btn" onclick={toggle_done}>
                            { if item.done { "Not done" } else { "Done" } }
                        </button>
                    }
                    <button onclick={save}>{ if is_draft { "Add" } else { "Save" } }</button>
                    <button onclick={close}>{ "Cancel" }</button>
                </div>
            </div>
        </div>
    }
}

#[derive(Properties, PartialEq)]
pub struct ListManagerProps {
    pub state: UseReducerHandle<AppState>,
    pub item_id: Uuid,
    pub on_close: Callback<()>,
}

/// Full-screen manager for which lists an item belongs to. Lets the item have several
/// parents at once (or none) by browsing the same hierarchy as the main view, or by
/// searching, and checking/unchecking candidate parents before saving.
#[function_component(ListManager)]
pub fn list_manager(props: &ListManagerProps) -> Html {
    let state = props.state.clone();
    let item_id = props.item_id;
    let Some(item) = state.items.get(&item_id).cloned() else {
        return html! {};
    };

    let path = use_state(Vec::<Uuid>::new);
    let query = use_state(String::new);
    // The lists the item was in when the manager opened. Rows are ordered by this rather
    // than by `pending`, so they don't jump around as boxes are checked and unchecked.
    let original = use_memo(item_id, |_| {
        state
            .memberships
            .values()
            .filter(|m| m.item_id == item_id && m.deleted_at.is_none())
            .map(|m| m.parent_id)
            .collect::<HashSet<Option<Uuid>>>()
    });
    let pending = use_state(|| (*original).clone());
    let in_orphans = use_state(|| false);

    // Never allow the item to become its own ancestor.
    let mut excluded = state.descendant_ids(item_id);
    excluded.insert(item_id);

    let on_query_input = {
        let query = query.clone();
        Callback::from(move |e: InputEvent| {
            let input: HtmlInputElement = e.target_unchecked_into();
            query.set(input.value());
        })
    };

    let on_navigate = {
        let path = path.clone();
        let in_orphans = in_orphans.clone();
        Callback::from(move |new_path: Vec<Uuid>| {
            in_orphans.set(false);
            path.set(new_path);
        })
    };

    let cancel = {
        let on_close = props.on_close.clone();
        Callback::from(move |_: MouseEvent| on_close.emit(()))
    };

    let save = {
        let state = state.clone();
        let pending = pending.clone();
        let on_close = props.on_close.clone();
        Callback::from(move |_: MouseEvent| {
            let original: HashSet<Option<Uuid>> = state
                .memberships
                .values()
                .filter(|m| m.item_id == item_id && m.deleted_at.is_none())
                .map(|m| m.parent_id)
                .collect();
            for parent in pending.iter() {
                if !original.contains(parent) {
                    state.dispatch(Action::AddToList {
                        item_id,
                        parent: *parent,
                    });
                }
            }
            for parent in original.iter() {
                if !pending.contains(parent) {
                    let existing = state.memberships.values().find(|m| {
                        m.item_id == item_id
                            && m.parent_id == *parent
                            && m.deleted_at.is_none()
                    });
                    if let Some(m) = existing {
                        state.dispatch(Action::RemoveMembership(m.id));
                    }
                }
            }
            on_close.emit(());
        })
    };

    let query_lower = query.trim().to_lowercase();
    let current_parent = path.last().copied();
    let depths = state.min_depths();
    let depth_of = |id: Uuid| depths.get(&id).copied().unwrap_or(usize::MAX);
    let was_selected = |id: Uuid| original.contains(&Some(id));

    // Lists the item is (or was, when the manager opened) in, highest level first, shown
    // above everything else. Unchecked ones stay put so an accidental uncheck is easy to undo.
    let mut selected: Vec<Option<Item>> = original
        .iter()
        .chain(pending.iter())
        .collect::<HashSet<_>>()
        .into_iter()
        .filter_map(|parent| match parent {
            None => Some(None),
            Some(pid) => state
                .items
                .get(pid)
                .filter(|i| i.deleted_at.is_none() && !excluded.contains(&i.id))
                .map(|i| Some(i.clone())),
        })
        .collect();
    selected.sort_by_key(|row| match row {
        None => (0, 0, String::new()),
        Some(i) => (1, depth_of(i.id), i.display_text().to_lowercase()),
    });

    let toggle_pending = |parent: Option<Uuid>| {
        let pending = pending.clone();
        Callback::from(move |e: MouseEvent| {
            e.stop_propagation();
            let mut next = (*pending).clone();
            if !next.remove(&parent) {
                next.insert(parent);
            }
            pending.set(next);
        })
    };

    let mut rows: Vec<Item> = if query_lower.is_empty() && *in_orphans {
        state
            .orphan_items()
            .into_iter()
            .filter(|i| !excluded.contains(&i.id))
            .collect()
    } else if query_lower.is_empty() {
        state
            .children(current_parent, true)
            .into_iter()
            .map(|(row_item, _)| row_item)
            .filter(|i| !excluded.contains(&i.id))
            .collect()
    } else {
        let mut matches: Vec<Item> = state
            .items
            .values()
            .filter(|i| i.deleted_at.is_none())
            .filter(|i| !excluded.contains(&i.id))
            .filter(|i| i.display_text().to_lowercase().contains(&query_lower))
            .cloned()
            .collect();
        matches.sort_by_key(|i| i.display_text().to_lowercase());
        matches
    };
    // Lists the item is already in come first, then higher-level lists before deeper ones;
    // the sort is stable, so ties keep their list position (or, when searching, A-Z order).
    rows.sort_by_key(|i| (!was_selected(i.id), depth_of(i.id)));
    if !query_lower.is_empty() {
        rows.truncate(50);
    }

    html! {
        <div class="trash-view list-manager">
            <div class="trash-header">
                <h2>{ "Manage lists" }</h2>
                <button onclick={cancel.clone()}>{ "Back" }</button>
            </div>
            <div class="list-manager-current">
                if item.is_note { { note_icon() } } else if item.is_link { { link_icon() } } else if item.is_list {
                    { list_icon() }
                } else {
                    <input type="checkbox" checked={item.done} disabled=true />
                }
                <span class="item-text">{ item.display_text() }</span>
            </div>
            <input
                type="text"
                class="list-manager-search"
                placeholder="Search for a list..."
                value={(*query).clone()}
                oninput={on_query_input}
            />
            if !selected.is_empty() {
                <h3 class="list-manager-heading">{ "In these lists" }</h3>
                <ul class="items list-manager-list list-manager-selected">
                    { for selected.iter().map(|row| {
                        let parent = row.as_ref().map(|i| i.id);
                        let label = row
                            .as_ref()
                            .map(|i| i.display_text().to_string())
                            .unwrap_or_else(|| "Top level (root list)".to_string());
                        html! {
                            <li class="item" key={parent.map(|p| p.to_string()).unwrap_or_default()}>
                                <div class="item-main" onclick={toggle_pending(parent)}>
                                    <input
                                        type="checkbox"
                                        checked={pending.contains(&parent)}
                                        onclick={toggle_pending(parent)}
                                    />
                                    { list_icon() }
                                    <span class="item-text">{ label }</span>
                                </div>
                            </li>
                        }
                    }) }
                </ul>
            }
            if query_lower.is_empty() {
                <Breadcrumbs state={state.clone()} path={(*path).clone()} on_navigate={on_navigate.clone()} />
                if *in_orphans {
                    <nav class="breadcrumbs">
                        <a onclick={{
                            let on_navigate = on_navigate.clone();
                            Callback::from(move |_: MouseEvent| on_navigate.emit(vec![]))
                        }}>{ "Lists" }</a>
                        <span class="sep">{ "›" }</span>
                        <a>{ "Orphans" }</a>
                    </nav>
                }
            }
            if query_lower.is_empty() && current_parent.is_none() && !*in_orphans {
                <ul class="items list-manager-list">
                    <li class="item">
                        <div class="item-main">
                            <input
                                type="checkbox"
                                checked={pending.contains(&None)}
                                onclick={toggle_pending(None)}
                            />
                            { list_icon() }
                            <span class="item-text">{ "Top level (root list)" }</span>
                        </div>
                    </li>
                </ul>
            }
            <ul class="items list-manager-list">
                { for rows.iter().map(|row_item| {
                    let row_id = row_item.id;
                    let checked = pending.contains(&Some(row_id));
                    let child_count = state.direct_child_count(row_id);
                    let has_children = child_count > 0;

                    let toggle = toggle_pending(Some(row_id));

                    let open = {
                        let path = path.clone();
                        let query = query.clone();
                        let in_orphans = in_orphans.clone();
                        Callback::from(move |_: MouseEvent| {
                            if !has_children {
                                return;
                            }
                            let mut next = (*path).clone();
                            next.push(row_id);
                            path.set(next);
                            in_orphans.set(false);
                            query.set(String::new());
                        })
                    };

                    html! {
                        <li class={classes!("item", (!has_children).then_some("subtle"))} key={row_id.to_string()}>
                            <div class="item-main" onclick={open}>
                                <input type="checkbox" checked={checked} onclick={toggle} />
                                if row_item.is_note {
                                    { note_icon() }
                                } else if row_item.is_link {
                                    { link_icon() }
                                } else if row_item.is_list {
                                    { list_icon() }
                                }
                                <span class="item-text">{ row_item.display_text() }</span>
                                if child_count > 0 {
                                    <span class="child-count">{ child_count }</span>
                                }
                            </div>
                        </li>
                    }
                }) }
            </ul>
            if query_lower.is_empty() && current_parent.is_none() && !*in_orphans {
                <ul class="items list-manager-list">
                    <li class="item">
                        <div class="item-main" onclick={{
                            let in_orphans = in_orphans.clone();
                            Callback::from(move |_: MouseEvent| in_orphans.set(true))
                        }}>
                            { list_icon() }
                            <span class="item-text">{ "Orphans" }</span>
                            <span class="child-count">{ state.orphan_items().len() }</span>
                        </div>
                    </li>
                </ul>
            }
            if rows.is_empty() && (!query_lower.is_empty() || current_parent.is_some() || *in_orphans) {
                <p class="empty">
                    { if query_lower.is_empty() { "Nothing here." } else { "No matches." } }
                </p>
            }
            <div class="editor-actions list-manager-actions">
                <button onclick={save}>{ "Save" }</button>
                <button onclick={cancel}>{ "Cancel" }</button>
            </div>
        </div>
    }
}

#[derive(Properties, PartialEq)]
pub struct TrashViewProps {
    pub state: UseReducerHandle<AppState>,
    pub on_close: Callback<()>,
}

#[function_component(TrashView)]
pub fn trash_view(props: &TrashViewProps) -> Html {
    let items = props.state.trashed_items();
    let state = props.state.clone();
    let close = {
        let on_close = props.on_close.clone();
        Callback::from(move |_: MouseEvent| on_close.emit(()))
    };

    html! {
        <div class="trash-view">
            <div class="trash-header">
                <h2>{ "Trash" }</h2>
                <button onclick={close}>{ "Back" }</button>
            </div>
            if items.is_empty() {
                <p class="empty">{ "Trash is empty." }</p>
            }
            <ul class="items">
                { for items.iter().map(|item| {
                    let state = state.clone();
                    let id = item.id;
                    let restore = Callback::from(move |_: MouseEvent| state.dispatch(Action::RestoreItem(id)));
                    html! {
                        <li class="item trash-item" key={item.id.to_string()}>
                            <div class="item-main">
                                if item.is_note { { note_icon() } } else {
                                    <input type="checkbox" checked={item.done} disabled=true />
                                }
                                <span class="item-text">{ item.display_text() }</span>
                            </div>
                            <div class="item-actions">
                                <button onclick={restore}>{ "Restore" }</button>
                            </div>
                        </li>
                    }
                }) }
            </ul>
        </div>
    }
}

#[derive(Properties, PartialEq)]
pub struct ChangePasswordPageProps {
    pub on_close: Callback<()>,
}

/// Lets the logged-in user change their own password (current password required).
#[function_component(ChangePasswordPage)]
pub fn change_password_page(props: &ChangePasswordPageProps) -> Html {
    let current = use_state(String::new);
    let new_pw = use_state(String::new);
    let confirm = use_state(String::new);
    let error = use_state(|| None::<String>);
    let info = use_state(|| None::<String>);
    let busy = use_state(|| false);

    let bind = |h: &UseStateHandle<String>| {
        let h = h.clone();
        Callback::from(move |e: InputEvent| {
            let input: HtmlInputElement = e.target_unchecked_into();
            h.set(input.value());
        })
    };

    let submit = {
        let current = current.clone();
        let new_pw = new_pw.clone();
        let confirm = confirm.clone();
        let error = error.clone();
        let info = info.clone();
        let busy = busy.clone();
        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            if *busy {
                return;
            }
            error.set(None);
            info.set(None);
            if *new_pw != *confirm {
                error.set(Some("The new passwords don't match.".to_string()));
                return;
            }
            let (cur, new) = ((*current).clone(), (*new_pw).clone());
            let current = current.clone();
            let new_pw = new_pw.clone();
            let confirm = confirm.clone();
            let error = error.clone();
            let info = info.clone();
            let busy = busy.clone();
            busy.set(true);
            spawn_local(async move {
                match auth::change_password(&cur, &new).await {
                    Ok(()) => {
                        current.set(String::new());
                        new_pw.set(String::new());
                        confirm.set(String::new());
                        info.set(Some(
                            "Password changed. Your other devices have been logged out.".to_string(),
                        ));
                    }
                    Err(msg) => error.set(Some(msg)),
                }
                busy.set(false);
            });
        })
    };

    let close = {
        let on_close = props.on_close.clone();
        Callback::from(move |_: MouseEvent| on_close.emit(()))
    };

    html! {
        <div class="auth-screen">
            <form class="auth-card" onsubmit={submit}>
                <button class="auth-back" type="button" onclick={close}>{ "Back" }</button>
                <h2>{ "Change password" }</h2>
                <label class="editor-field">
                    <span>{ "Current password" }</span>
                    <input type="password" autocomplete="current-password"
                        value={(*current).clone()} oninput={bind(&current)} />
                </label>
                <label class="editor-field">
                    <span>{ "New password" }</span>
                    <input type="password" autocomplete="new-password"
                        value={(*new_pw).clone()} oninput={bind(&new_pw)} />
                </label>
                <label class="editor-field">
                    <span>{ "Confirm new password" }</span>
                    <input type="password" autocomplete="new-password"
                        value={(*confirm).clone()} oninput={bind(&confirm)} />
                </label>
                if let Some(msg) = &*error {
                    <p class="auth-error">{ msg }</p>
                }
                if let Some(msg) = &*info {
                    <p class="auth-info">{ msg }</p>
                }
                <button class="auth-submit" type="submit" disabled={*busy}>
                    { if *busy { "Please wait..." } else { "Change password" } }
                </button>
            </form>
        </div>
    }
}

async fn refresh_admin_users(
    users: UseStateHandle<Option<Vec<admin::AdminUser>>>,
    error: UseStateHandle<Option<String>>,
) {
    match admin::list_users().await {
        Ok(list) => users.set(Some(list)),
        Err(msg) => error.set(Some(msg)),
    }
}

#[derive(Properties, PartialEq)]
pub struct AdminPageProps {
    pub current_user_id: String,
    pub on_close: Callback<()>,
}

#[function_component(AdminPage)]
pub fn admin_page(props: &AdminPageProps) -> Html {
    let users = use_state(|| None::<Vec<admin::AdminUser>>);
    let error = use_state(|| None::<String>);
    let status = use_state(|| None::<String>);
    // The user whose "Set password" form is open, and what's typed into it.
    let pw_target = use_state(|| None::<Uuid>);
    let pw_value = use_state(String::new);

    {
        let users = users.clone();
        let error = error.clone();
        use_effect_with((), move |_| {
            spawn_local(refresh_admin_users(users, error));
            || ()
        });
    }

    let close = {
        let on_close = props.on_close.clone();
        Callback::from(move |_: MouseEvent| on_close.emit(()))
    };

    let current_user_id = props.current_user_id.clone();

    html! {
        <div class="trash-view admin-page">
            <div class="trash-header">
                <h2>{ "Admin" }</h2>
                <button onclick={close}>{ "Back" }</button>
            </div>
            if let Some(msg) = &*error {
                <p class="auth-error">{ msg }</p>
            }
            if let Some(msg) = &*status {
                <p class="auth-info">{ msg }</p>
            }
            {
                match &*users {
                    None => html! { <p class="empty">{ "Loading..." }</p> },
                    Some(list) if list.is_empty() => html! { <p class="empty">{ "No accounts yet." }</p> },
                    Some(list) => html! {
                        <ul class="admin-user-list">
                            { for list.iter().map(|u| {
                                let is_self = u.id.to_string() == current_user_id;

                                let approve = {
                                    let id = u.id;
                                    let email = u.email.clone();
                                    let users = users.clone();
                                    let error = error.clone();
                                    let status = status.clone();
                                    Callback::from(move |_: MouseEvent| {
                                        let users = users.clone();
                                        let error = error.clone();
                                        let status = status.clone();
                                        let email = email.clone();
                                        spawn_local(async move {
                                            error.set(None);
                                            if let Err(msg) = admin::set_status(id, "approved").await {
                                                error.set(Some(msg));
                                            } else {
                                                status.set(Some(format!("Approved {email}.")));
                                                refresh_admin_users(users, error).await;
                                            }
                                        });
                                    })
                                };

                                let disable = {
                                    let id = u.id;
                                    let email = u.email.clone();
                                    let users = users.clone();
                                    let error = error.clone();
                                    let status = status.clone();
                                    Callback::from(move |_: MouseEvent| {
                                        let users = users.clone();
                                        let error = error.clone();
                                        let status = status.clone();
                                        let email = email.clone();
                                        spawn_local(async move {
                                            error.set(None);
                                            if let Err(msg) = admin::set_status(id, "disabled").await {
                                                error.set(Some(msg));
                                            } else {
                                                status.set(Some(format!("Disabled {email}.")));
                                                refresh_admin_users(users, error).await;
                                            }
                                        });
                                    })
                                };

                                let enable = {
                                    let id = u.id;
                                    let email = u.email.clone();
                                    let users = users.clone();
                                    let error = error.clone();
                                    let status = status.clone();
                                    Callback::from(move |_: MouseEvent| {
                                        let users = users.clone();
                                        let error = error.clone();
                                        let status = status.clone();
                                        let email = email.clone();
                                        spawn_local(async move {
                                            error.set(None);
                                            if let Err(msg) = admin::set_status(id, "approved").await {
                                                error.set(Some(msg));
                                            } else {
                                                status.set(Some(format!("Re-enabled {email}.")));
                                                refresh_admin_users(users, error).await;
                                            }
                                        });
                                    })
                                };

                                let toggle_admin = {
                                    let id = u.id;
                                    let email = u.email.clone();
                                    let make_admin = !u.is_admin;
                                    let users = users.clone();
                                    let error = error.clone();
                                    let status = status.clone();
                                    Callback::from(move |_: MouseEvent| {
                                        let users = users.clone();
                                        let error = error.clone();
                                        let status = status.clone();
                                        let email = email.clone();
                                        spawn_local(async move {
                                            error.set(None);
                                            if let Err(msg) = admin::set_admin(id, make_admin).await {
                                                error.set(Some(msg));
                                            } else {
                                                status.set(Some(if make_admin {
                                                    format!("{email} is now an admin.")
                                                } else {
                                                    format!("{email} is no longer an admin.")
                                                }));
                                                refresh_admin_users(users, error).await;
                                            }
                                        });
                                    })
                                };

                                let delete = {
                                    let id = u.id;
                                    let email = u.email.clone();
                                    let users = users.clone();
                                    let error = error.clone();
                                    let status = status.clone();
                                    Callback::from(move |_: MouseEvent| {
                                        let confirmed = web_sys::window()
                                            .and_then(|w| {
                                                w.confirm_with_message(&format!(
                                                    "Delete the account \"{email}\" and all of its data? This cannot be undone."
                                                ))
                                                .ok()
                                            })
                                            .unwrap_or(false);
                                        if !confirmed {
                                            return;
                                        }
                                        let users = users.clone();
                                        let error = error.clone();
                                        let status = status.clone();
                                        let email = email.clone();
                                        spawn_local(async move {
                                            error.set(None);
                                            if let Err(msg) = admin::delete_user(id).await {
                                                error.set(Some(msg));
                                            } else {
                                                status.set(Some(format!("Deleted {email}.")));
                                                refresh_admin_users(users, error).await;
                                            }
                                        });
                                    })
                                };

                                let open_pw = {
                                    let id = u.id;
                                    let pw_target = pw_target.clone();
                                    let pw_value = pw_value.clone();
                                    Callback::from(move |_: MouseEvent| {
                                        pw_value.set(String::new());
                                        pw_target.set(if *pw_target == Some(id) { None } else { Some(id) });
                                    })
                                };
                                let pw_open = *pw_target == Some(u.id);
                                let on_pw_input = {
                                    let pw_value = pw_value.clone();
                                    Callback::from(move |e: InputEvent| {
                                        let input: HtmlInputElement = e.target_unchecked_into();
                                        pw_value.set(input.value());
                                    })
                                };
                                let cancel_pw = {
                                    let pw_target = pw_target.clone();
                                    Callback::from(move |_: MouseEvent| pw_target.set(None))
                                };
                                let save_pw = {
                                    let id = u.id;
                                    let email = u.email.clone();
                                    let pw_target = pw_target.clone();
                                    let pw_value = pw_value.clone();
                                    let error = error.clone();
                                    let status = status.clone();
                                    Callback::from(move |e: SubmitEvent| {
                                        e.prevent_default();
                                        let password = (*pw_value).clone();
                                        let email = email.clone();
                                        let pw_target = pw_target.clone();
                                        let pw_value = pw_value.clone();
                                        let error = error.clone();
                                        let status = status.clone();
                                        spawn_local(async move {
                                            error.set(None);
                                            status.set(None);
                                            match admin::set_password(id, &password).await {
                                                Ok(()) => {
                                                    pw_target.set(None);
                                                    pw_value.set(String::new());
                                                    status.set(Some(format!(
                                                        "Password set for {email}. They've been logged out of other sessions."
                                                    )));
                                                }
                                                Err(msg) => error.set(Some(msg)),
                                            }
                                        });
                                    })
                                };

                                html! {
                                    <li class="admin-user-row" key={u.id.to_string()}>
                                        <div class="admin-user-info">
                                            <span class="admin-user-email">{ &u.email }</span>
                                            <span class={classes!("admin-user-status", format!("status-{}", u.status))}>
                                                { &u.status }
                                            </span>
                                            if u.is_admin {
                                                <span class="admin-user-badge">{ "admin" }</span>
                                            }
                                            if is_self {
                                                <span class="admin-user-you">{ "(you)" }</span>
                                            }
                                        </div>
                                        <div class="admin-user-actions">
                                            if u.status == "pending" {
                                                <button onclick={approve}>{ "Approve" }</button>
                                            }
                                            if u.status == "approved" && !is_self {
                                                <button onclick={disable}>{ "Disable" }</button>
                                            }
                                            if u.status == "disabled" {
                                                <button onclick={enable}>{ "Enable" }</button>
                                            }
                                            if !is_self {
                                                <button onclick={toggle_admin}>
                                                    { if u.is_admin { "Remove admin" } else { "Make admin" } }
                                                </button>
                                            }
                                            <button onclick={open_pw}>{ "Set password" }</button>
                                            if !is_self {
                                                <button class="remove" onclick={delete}>{ "Delete" }</button>
                                            }
                                        </div>
                                        if pw_open {
                                            <form class="admin-password-form" onsubmit={save_pw}>
                                                <input
                                                    type="password"
                                                    autocomplete="new-password"
                                                    placeholder="New password (8+ characters)"
                                                    aria-label={format!("New password for {}", u.email)}
                                                    value={(*pw_value).clone()}
                                                    oninput={on_pw_input}
                                                />
                                                <button type="submit">{ "Save" }</button>
                                                <button type="button" onclick={cancel_pw}>{ "Cancel" }</button>
                                            </form>
                                        }
                                    </li>
                                }
                            }) }
                        </ul>
                    },
                }
            }
            <ApiTokens />
        </div>
    }
}

async fn refresh_api_tokens(
    tokens: UseStateHandle<Option<Vec<admin::ApiToken>>>,
    error: UseStateHandle<Option<String>>,
) {
    match admin::list_tokens().await {
        Ok(list) => tokens.set(Some(list)),
        Err(msg) => error.set(Some(msg)),
    }
}

/// The admin's own read-only API tokens (for apps like the home-monitor dashboard to read a
/// list via `GET /api/lists?path=...`): create one, copy it once, revoke old ones.
#[function_component(ApiTokens)]
fn api_tokens() -> Html {
    let tokens = use_state(|| None::<Vec<admin::ApiToken>>);
    let error = use_state(|| None::<String>);
    let created = use_state(|| None::<admin::NewApiToken>);
    let name_ref = use_node_ref();

    {
        let tokens = tokens.clone();
        let error = error.clone();
        use_effect_with((), move |_| {
            spawn_local(refresh_api_tokens(tokens, error));
            || ()
        });
    }

    let create = {
        let tokens = tokens.clone();
        let error = error.clone();
        let created = created.clone();
        let name_ref = name_ref.clone();
        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            let input = name_ref.cast::<HtmlInputElement>();
            let name = input.as_ref().map(|i| i.value()).unwrap_or_default();
            let tokens = tokens.clone();
            let error = error.clone();
            let created = created.clone();
            spawn_local(async move {
                error.set(None);
                match admin::create_token(name.trim()).await {
                    Ok(t) => {
                        if let Some(i) = input {
                            i.set_value("");
                        }
                        created.set(Some(t));
                        refresh_api_tokens(tokens, error).await;
                    }
                    Err(msg) => error.set(Some(msg)),
                }
            });
        })
    };

    let copy = {
        let created = created.clone();
        Callback::from(move |_: MouseEvent| {
            if let (Some(t), Some(w)) = (&*created, web_sys::window()) {
                let _ = w.navigator().clipboard().write_text(&t.token);
            }
        })
    };
    let dismiss = {
        let created = created.clone();
        Callback::from(move |_: MouseEvent| created.set(None))
    };

    html! {
        <div class="api-tokens">
            <h3>{ "API tokens" }</h3>
            <p class="api-tokens-help">
                { "Read-only tokens for other apps (like the home-monitor dashboard) to read your lists with " }
                <code>{ "GET /api/lists?path=List/Sublist" }</code>
                { " and the header " }<code>{ "Authorization: Bearer <token>" }</code>{ ". They can't change anything." }
            </p>
            if let Some(msg) = &*error {
                <p class="auth-error">{ msg }</p>
            }
            if let Some(t) = &*created {
                <div class="api-token-new">
                    <div>{ format!("New token \"{}\" - copy it now, it won't be shown again:", t.name) }</div>
                    <code class="api-token-value">{ &t.token }</code>
                    <div class="admin-user-actions">
                        <button onclick={copy}>{ "Copy" }</button>
                        <button onclick={dismiss}>{ "Done" }</button>
                    </div>
                </div>
            }
            <form class="api-token-form" onsubmit={create}>
                <input ref={name_ref} type="text" placeholder="Token name, e.g. home-monitor" maxlength="60" />
                <button type="submit">{ "Create token" }</button>
            </form>
            {
                match &*tokens {
                    None => html! { <p class="empty">{ "Loading..." }</p> },
                    Some(list) if list.is_empty() => html! { <p class="empty">{ "No tokens yet." }</p> },
                    Some(list) => html! {
                        <ul class="admin-user-list">
                            { for list.iter().map(|t| {
                                let revoke = {
                                    let id = t.id;
                                    let name = t.name.clone();
                                    let tokens = tokens.clone();
                                    let error = error.clone();
                                    Callback::from(move |_: MouseEvent| {
                                        let confirmed = web_sys::window()
                                            .and_then(|w| w.confirm_with_message(&format!(
                                                "Revoke the token \"{name}\"? Apps using it will stop working."
                                            )).ok())
                                            .unwrap_or(false);
                                        if !confirmed {
                                            return;
                                        }
                                        let tokens = tokens.clone();
                                        let error = error.clone();
                                        spawn_local(async move {
                                            error.set(None);
                                            if let Err(msg) = admin::revoke_token(id).await {
                                                error.set(Some(msg));
                                            } else {
                                                refresh_api_tokens(tokens, error).await;
                                            }
                                        });
                                    })
                                };
                                let used = t.last_used_at.map_or("never used".to_string(), |d| {
                                    format!("last used {}", d.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M"))
                                });
                                html! {
                                    <li class="admin-user-row" key={t.id.to_string()}>
                                        <div class="admin-user-info">
                                            <span class="admin-user-email">{ &t.name }</span>
                                            <span class="admin-user-you">
                                                { format!("created {} · {used}", t.created_at.with_timezone(&chrono::Local).format("%Y-%m-%d")) }
                                            </span>
                                        </div>
                                        <div class="admin-user-actions">
                                            <button class="remove" onclick={revoke}>{ "Revoke" }</button>
                                        </div>
                                    </li>
                                }
                            }) }
                        </ul>
                    },
                }
            }
        </div>
    }
}

#[derive(Properties, PartialEq)]
pub struct SettingsMenuProps {
    pub state: UseReducerHandle<AppState>,
    pub is_admin: bool,
    /// Google Tasks import is tied to a server-side account, so it's hidden for a
    /// logged-out guest; file export/import work fully offline and stay available.
    pub is_logged_in: bool,
    /// The list currently being viewed - a markdown import lands here as a new item,
    /// as a top-level list when this is `None`.
    pub current_parent: Option<Uuid>,
    pub on_open_admin: Callback<()>,
    pub remote_mode: bool,
    pub on_toggle_remote: Callback<()>,
}

#[function_component(SettingsMenu)]
pub fn settings_menu(props: &SettingsMenuProps) -> Html {
    let open = use_state(|| false);
    let root_ref = use_node_ref();
    use_click_outside(root_ref.clone(), open.clone());
    let file_input_ref = use_node_ref();
    let markdown_input_ref = use_node_ref();

    let toggle = {
        let open = open.clone();
        Callback::from(move |_: MouseEvent| open.set(!*open))
    };

    let theme = use_state(store::load_theme);
    let theme_options = ThemeMode::ALL.iter().map(|&mode| {
        let on_select = {
            let theme = theme.clone();
            let open = open.clone();
            Callback::from(move |_: MouseEvent| {
                store::save_theme(mode);
                theme.set(mode);
                open.set(false);
            })
        };
        let selected = *theme == mode;
        html! {
            <button
                key={mode.as_str()}
                class="settings-item theme-option"
                onclick={on_select}
                aria-pressed={selected.to_string()}
            >
                <span class="theme-check" aria-hidden="true">{ if selected { "✓" } else { "" } }</span>
                { mode.label() }
            </button>
        }
    });

    let open_admin = {
        let open = open.clone();
        let on_open_admin = props.on_open_admin.clone();
        Callback::from(move |_: MouseEvent| {
            open.set(false);
            on_open_admin.emit(());
        })
    };

    let toggle_remote = {
        let open = open.clone();
        let on_toggle_remote = props.on_toggle_remote.clone();
        Callback::from(move |_: MouseEvent| {
            open.set(false);
            on_toggle_remote.emit(());
        })
    };

    let import_google = {
        let open = open.clone();
        Callback::from(move |_: MouseEvent| {
            open.set(false);
            google::start_connect();
        })
    };

    let export_json = {
        let open = open.clone();
        let state = props.state.clone();
        Callback::from(move |_: MouseEvent| {
            open.set(false);
            let items: Vec<Item> = state.items.values().cloned().collect();
            let memberships: Vec<Membership> = state.memberships.values().cloned().collect();
            let json = backup::export_json(items, memberships);
            let filename = format!("lister-export-{}.json", chrono::Utc::now().format("%Y-%m-%d"));
            backup::download_json(&filename, &json);
        })
    };

    let choose_import_file = {
        let open = open.clone();
        let file_input_ref = file_input_ref.clone();
        Callback::from(move |_: MouseEvent| {
            open.set(false);
            if let Some(input) = file_input_ref.cast::<HtmlInputElement>() {
                input.click();
            }
        })
    };

    let choose_import_markdown = {
        let open = open.clone();
        let markdown_input_ref = markdown_input_ref.clone();
        Callback::from(move |_: MouseEvent| {
            open.set(false);
            if let Some(input) = markdown_input_ref.cast::<HtmlInputElement>() {
                input.click();
            }
        })
    };

    let on_markdown_file_change = {
        let state = props.state.clone();
        let current_parent = props.current_parent;
        Callback::from(move |e: Event| {
            let input: HtmlInputElement = e.target_unchecked_into();
            let Some(file) = input.files().and_then(|list| list.get(0)) else {
                return;
            };
            input.set_value("");

            // The file's name (minus the .md/.markdown extension) becomes the imported
            // list's title.
            let raw_name = file.name();
            let list_name = raw_name
                .strip_suffix(".md")
                .or_else(|| raw_name.strip_suffix(".markdown"))
                .unwrap_or(&raw_name)
                .to_string();

            let state = state.clone();
            let Ok(reader) = FileReader::new() else {
                return;
            };
            let reader_for_load = reader.clone();
            let onload = Closure::once(move |_: Event| {
                let Ok(result) = reader_for_load.result() else {
                    return;
                };
                let Some(text) = result.as_string() else {
                    return;
                };
                let mut import = markdown::parse_markdown(&text);
                if import.items.is_empty() {
                    if let Some(window) = web_sys::window() {
                        let _ = window.alert_with_message(
                            "No headings or list items were found in that markdown file.",
                        );
                    }
                    return;
                }
                // Wrap the whole import in a single new list item, named after the
                // file, so it lands as one item in the current list.
                let mut wrapper = Item::new(list_name, false);
                wrapper.is_list = true;
                let wrapper_id = wrapper.id;
                for m in import.memberships.iter_mut() {
                    if m.parent_id.is_none() {
                        m.parent_id = Some(wrapper_id);
                    }
                }
                import.items.push(wrapper);
                import.memberships.push(Membership::new(wrapper_id, None, 0.0));

                state.dispatch(Action::ImportMarkdown {
                    items: import.items,
                    memberships: import.memberships,
                    parent: current_parent,
                });
            });
            reader.set_onload(Some(onload.as_ref().unchecked_ref()));
            onload.forget();
            let _ = reader.read_as_text(&file);
        })
    };

    // A parsed JSON file waiting for the user to pick merge or overwrite. The `Option`
    // inside lets whichever button wins take the data out without cloning it.
    let pending_import = use_state(|| None::<Rc<RefCell<Option<backup::ExportData>>>>);

    let on_file_change = {
        let pending_import = pending_import.clone();
        Callback::from(move |e: Event| {
            let input: HtmlInputElement = e.target_unchecked_into();
            let Some(file) = input.files().and_then(|list| list.get(0)) else {
                return;
            };
            input.set_value("");

            let pending_import = pending_import.clone();
            let Ok(reader) = FileReader::new() else {
                return;
            };
            let reader_for_load = reader.clone();
            let onload = Closure::once(move |_: Event| {
                let Ok(result) = reader_for_load.result() else {
                    return;
                };
                let Some(text) = result.as_string() else {
                    return;
                };
                match backup::parse_import(&text) {
                    Ok(data) => pending_import.set(Some(Rc::new(RefCell::new(Some(data))))),
                    Err(_) => {
                        if let Some(window) = web_sys::window() {
                            let _ = window
                                .alert_with_message("That file doesn't look like a valid Lister export.");
                        }
                    }
                }
            });
            reader.set_onload(Some(onload.as_ref().unchecked_ref()));
            onload.forget();
            let _ = reader.read_as_text(&file);
        })
    };

    html! {
        <div class="settings-menu" ref={root_ref}>
            <button class="settings-btn" onclick={toggle} title="Menu" aria-label="Menu">
                { menu_icon() }
            </button>
            if *open {
                <div class="settings-dropdown">
                    <button
                        class="settings-item theme-option"
                        onclick={toggle_remote}
                        aria-pressed={props.remote_mode.to_string()}
                    >
                        <span class="theme-check" aria-hidden="true">{ if props.remote_mode { "✓" } else { "" } }</span>
                        { "Remote mode" }
                    </button>
                    if props.is_logged_in {
                        <button class="settings-item" onclick={import_google}>
                            { "Import from Google Tasks" }
                        </button>
                    }
                    <button class="settings-item" onclick={export_json}>
                        { "Export tasks (JSON)" }
                    </button>
                    <button class="settings-item" onclick={choose_import_file}>
                        { "Import tasks (JSON)" }
                    </button>
                    <button class="settings-item" onclick={choose_import_markdown}>
                        { "Import markdown (.md)" }
                    </button>
                    if props.is_admin {
                        <button class="settings-item" onclick={open_admin}>
                            { "Admin" }
                        </button>
                    }
                    <div class="settings-section" role="group" aria-label="Theme">
                        <div class="settings-section-label">{ "Theme" }</div>
                        { for theme_options }
                    </div>
                </div>
            }
            <input
                type="file"
                accept="application/json"
                ref={file_input_ref}
                onchange={on_file_change}
                style="display: none;"
            />
            if let Some(pending) = (*pending_import).clone() {
                <JsonImportDialog
                    state={props.state.clone()}
                    {pending}
                    on_close={{
                        let pending_import = pending_import.clone();
                        Callback::from(move |_| pending_import.set(None))
                    }}
                />
            }
            <input
                type="file"
                accept=".md,text/markdown"
                ref={markdown_input_ref}
                onchange={on_markdown_file_change}
                style="display: none;"
            />
        </div>
    }
}

#[derive(Properties)]
pub struct JsonImportDialogProps {
    pub state: UseReducerHandle<AppState>,
    pub pending: Rc<RefCell<Option<backup::ExportData>>>,
    pub on_close: Callback<()>,
}

impl PartialEq for JsonImportDialogProps {
    fn eq(&self, other: &Self) -> bool {
        self.state == other.state
            && Rc::ptr_eq(&self.pending, &other.pending)
            && self.on_close == other.on_close
    }
}

/// Asks whether a JSON import should be merged in (adding only rows whose ids aren't
/// already here) or replace everything, with a second "are you sure" step before
/// overwriting.
#[function_component(JsonImportDialog)]
pub fn json_import_dialog(props: &JsonImportDialogProps) -> Html {
    let confirming_overwrite = use_state(|| false);

    let (total, new_count) = props
        .pending
        .borrow()
        .as_ref()
        .map(|data| {
            let new_count = data
                .items
                .iter()
                .filter(|i| !props.state.items.contains_key(&i.id))
                .count();
            (data.items.len(), new_count)
        })
        .unwrap_or((0, 0));
    let current = props
        .state
        .items
        .values()
        .filter(|i| i.deleted_at.is_none())
        .count();

    let merge = {
        let state = props.state.clone();
        let pending = props.pending.clone();
        let on_close = props.on_close.clone();
        Callback::from(move |_: MouseEvent| {
            if let Some(data) = pending.borrow_mut().take() {
                let (items, memberships) =
                    backup::new_rows(data, &state.items, &state.memberships);
                if !items.is_empty() || !memberships.is_empty() {
                    state.dispatch(Action::MergeJson { items, memberships });
                }
            }
            on_close.emit(());
        })
    };
    let ask_overwrite = {
        let confirming_overwrite = confirming_overwrite.clone();
        Callback::from(move |_: MouseEvent| confirming_overwrite.set(true))
    };
    let back = {
        let confirming_overwrite = confirming_overwrite.clone();
        Callback::from(move |_: MouseEvent| confirming_overwrite.set(false))
    };
    let overwrite = {
        let state = props.state.clone();
        let pending = props.pending.clone();
        let on_close = props.on_close.clone();
        Callback::from(move |_: MouseEvent| {
            if let Some(data) = pending.borrow_mut().take() {
                state.dispatch(Action::ImportJson {
                    items: data.items,
                    memberships: data.memberships,
                });
            }
            on_close.emit(());
        })
    };
    let cancel = {
        let on_close = props.on_close.clone();
        Callback::from(move |_: MouseEvent| on_close.emit(()))
    };

    let plural = |n: usize| if n == 1 { "item" } else { "items" };

    html! {
        <div class="editor-overlay">
            <div class="editor json-import-dialog">
                if *confirming_overwrite {
                    <h2>{ "Overwrite everything?" }</h2>
                    <p>
                        { format!(
                            "This replaces your {current} current {} with the {total} {} in this file, on every device. Anything not in the file goes to the trash.",
                            plural(current),
                            plural(total),
                        ) }
                    </p>
                    <div class="editor-actions">
                        <button class="danger" onclick={overwrite}>{ "Yes, overwrite everything" }</button>
                        <button onclick={back}>{ "Back" }</button>
                    </div>
                } else {
                    <h2>{ "Import tasks" }</h2>
                    <p>
                        { format!("This file has {total} {}. ", plural(total)) }
                        if new_count == 0 && total == 1 {
                            { "You already have it." }
                        } else if new_count == 0 {
                            { "You already have all of them." }
                        } else if new_count == total {
                            { "None of them are here yet." }
                        } else {
                            { format!(
                                "{new_count} of them {} new; the rest are already here.",
                                if new_count == 1 { "is" } else { "are" },
                            ) }
                        }
                    </p>
                    <p>
                        <strong>{ "Merge" }</strong>
                        { " adds the new items and keeps everything you already have. " }
                        <strong>{ "Overwrite" }</strong>
                        { " replaces everything you have now with the file's contents, moving anything not in the file to the trash." }
                    </p>
                    <div class="editor-actions">
                        <button onclick={merge}>{ "Merge" }</button>
                        <button class="danger" onclick={ask_overwrite}>{ "Overwrite everything…" }</button>
                        <button onclick={cancel}>{ "Cancel" }</button>
                    </div>
                }
            </div>
        </div>
    }
}

#[derive(Properties, PartialEq)]
pub struct RemoteBarProps {
    pub state: UseReducerHandle<AppState>,
    pub logged_in: bool,
}

/// Shown under the header in remote mode: how many items exist only in this browser or
/// have local changes, when the last full sync finished, and a button to run one now.
#[function_component(RemoteBar)]
pub fn remote_bar(props: &RemoteBarProps) -> Html {
    let busy = use_state(|| false);
    let error = use_state(|| None::<String>);

    let live = |i: &&Uuid| props.state.items.get(*i).is_some_and(|it| it.deleted_at.is_none());
    let count = |wanted: SyncStatus| {
        props
            .state
            .sync_info
            .iter()
            .filter(|(id, _)| live(id))
            .filter(|(_, info)| info.status() == wanted)
            .count()
    };
    let local_only = count(SyncStatus::LocalOnly);
    let changed = count(SyncStatus::LocalChanges);

    let can_sync = props.logged_in && props.state.online && !*busy;
    let on_sync = {
        let busy = busy.clone();
        let error = error.clone();
        let state = props.state.clone();
        Callback::from(move |_: MouseEvent| {
            if *busy {
                return;
            }
            busy.set(true);
            error.set(None);
            let busy = busy.clone();
            let error = error.clone();
            let state = state.clone();
            spawn_local(async move {
                if let Err(message) = sync::sync_once().await {
                    error.set(Some(format!("Sync failed - {message}")));
                }
                state.dispatch(Action::Reload);
                busy.set(false);
            });
        })
    };

    let hint = if !props.logged_in {
        Some("Sign in to sync with the server.")
    } else if !props.state.online {
        Some("Offline.")
    } else {
        None
    };

    html! {
        <div class="remote-bar">
            <div class="remote-bar-summary">
                <span class="remote-bar-title">{ "Remote mode" }</span>
                <span>
                    { if local_only == 0 && changed == 0 {
                        "Everything is on the server.".to_string()
                    } else {
                        format!("{local_only} local only, {changed} with local changes.")
                    } }
                </span>
                <span class="remote-bar-last">
                    { match store::last_sync() {
                        Some(at) => format!("Last sync: {}", format_ts(&at)),
                        None => "Not synced yet.".to_string(),
                    } }
                </span>
                if let Some(hint) = hint {
                    <span class="remote-bar-last">{ hint }</span>
                }
                if let Some(msg) = &*error {
                    <span class="remote-error">{ msg }</span>
                }
            </div>
            <button class="remote-sync-btn" onclick={on_sync} disabled={!can_sync}>
                { if *busy { "Syncing..." } else { "Sync" } }
            </button>
        </div>
    }
}

#[derive(Properties, PartialEq)]
pub struct GoogleImportDialogProps {
    pub state: UseReducerHandle<AppState>,
    pub lists: Vec<ImportedTaskList>,
    pub on_close: Callback<()>,
}

#[function_component(GoogleImportDialog)]
pub fn google_import_dialog(props: &GoogleImportDialogProps) -> Html {
    let selected = use_state(|| (0..props.lists.len()).collect::<HashSet<usize>>());

    let close = {
        let on_close = props.on_close.clone();
        Callback::from(move |_: MouseEvent| on_close.emit(()))
    };

    let import = {
        let state = props.state.clone();
        let lists = props.lists.clone();
        let selected = selected.clone();
        let on_close = props.on_close.clone();
        Callback::from(move |_: MouseEvent| {
            let chosen: Vec<ImportedTaskList> = lists
                .iter()
                .enumerate()
                .filter(|(idx, _)| selected.contains(idx))
                .map(|(_, l)| l.clone())
                .collect();
            if !chosen.is_empty() {
                state.dispatch(Action::ImportGoogleTasks(chosen));
            }
            on_close.emit(());
        })
    };

    let select_all = {
        let selected = selected.clone();
        let count = props.lists.len();
        Callback::from(move |_: MouseEvent| selected.set((0..count).collect()))
    };
    let deselect_all = {
        let selected = selected.clone();
        Callback::from(move |_: MouseEvent| selected.set(HashSet::new()))
    };
    let invert_selection = {
        let selected = selected.clone();
        let count = props.lists.len();
        Callback::from(move |_: MouseEvent| {
            let inverted = (0..count).filter(|i| !selected.contains(i)).collect();
            selected.set(inverted);
        })
    };

    html! {
        <div class="editor-overlay">
            <div class="editor">
                <h2>{ "Import from Google Tasks" }</h2>
                if props.lists.is_empty() {
                    <p>{ "No Google task lists were found for this account." }</p>
                } else {
                    <div class="google-import-select-actions">
                        <button type="button" onclick={select_all}>{ "Select all" }</button>
                        <button type="button" onclick={deselect_all}>{ "Deselect all" }</button>
                        <button type="button" onclick={invert_selection}>{ "Invert" }</button>
                    </div>
                    <ul class="google-import-lists">
                        { for props.lists.iter().enumerate().map(|(idx, list)| {
                            let is_checked = selected.contains(&idx);
                            let selected = selected.clone();
                            let onclick = Callback::from(move |_: MouseEvent| {
                                let mut next = (*selected).clone();
                                if next.contains(&idx) {
                                    next.remove(&idx);
                                } else {
                                    next.insert(idx);
                                }
                                selected.set(next);
                            });
                            html! {
                                <li>
                                    <label>
                                        <input type="checkbox" checked={is_checked} {onclick} />
                                        { format!(" {} ({} tasks)", list.title, list.tasks.len()) }
                                    </label>
                                </li>
                            }
                        }) }
                    </ul>
                }
                <div class="editor-actions">
                    if !props.lists.is_empty() {
                        <button onclick={import}>{ "Import selected" }</button>
                    }
                    <button onclick={close}>{ "Cancel" }</button>
                </div>
            </div>
        </div>
    }
}
