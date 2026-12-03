mod admin;
mod auth;
mod backup;
mod components;
mod google;
mod markdown;
mod model;
mod state;
mod store;
mod sync;

use components::{
    AdminPage, AuthScreen, ChangePasswordPage, Breadcrumbs, Composer, DragHoverTarget, GoogleImportDialog, ItemEditor,
    ItemRow, ListHeader, ListManager, RemoteBar, SessionButton, SettingsMenu, TrashView,
};
use gloo_events::EventListener;
use gloo_timers::future::TimeoutFuture;
use state::{Action, AppState};
use uuid::Uuid;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;

const SYNC_INTERVAL_MS: u32 = 30_000;
/// How often to force a re-render purely so due-based show/hide windows (see
/// `shared::Item::is_time_visible`) get re-evaluated against the current time - without
/// this, an item would only appear/disappear on the next real edit, sync, or page
/// refresh, and offline that could be a very long wait.
const VISIBILITY_TICK_MS: u32 = 30_000;

/// What a single entry in the browser's session history encodes: the list path, and -
/// since the item editor is pushed as its own history entry rather than shown as a modal
/// - which item (if any) is open for editing on top of it. This is what makes the
/// browser's own back button close the editor and land back on the same list, rather than
/// leaving the list navigation and the editor out of sync with each other.
#[derive(Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
struct Route {
    path: Vec<Uuid>,
    editing: Option<(Uuid, Uuid)>,
}

/// The `(list, item)` ids in the page's `#list=<id>` / `#item=<list>,<item>` hash, if any.
fn parse_deep_link() -> Option<(Uuid, Option<Uuid>)> {
    let hash = web_sys::window()?.location().hash().ok()?;
    let hash = hash.trim_start_matches('#');
    if let Some(l) = hash.strip_prefix("list=") {
        return Some((l.parse().ok()?, None));
    }
    let (l, i) = hash.strip_prefix("item=")?.split_once(',')?;
    Some((l.parse().ok()?, Some(i.parse().ok()?)))
}

/// Encode a route into the value stored in `history.state`.
fn route_to_js(route: &Route) -> JsValue {
    JsValue::from_str(&serde_json::to_string(route).unwrap_or_default())
}

/// Decode a route back out of `history.state` (or the default, empty route if absent/invalid).
fn js_to_route(value: JsValue) -> Route {
    value
        .as_string()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

#[derive(Clone, PartialEq)]
enum SessionState {
    Loading,
    LoggedOut,
    LoggedIn(auth::User),
}

#[function_component(App)]
fn app() -> Html {
    let state = use_reducer(AppState::load);
    let path = use_state(Vec::<Uuid>::new);
    let show_hidden = use_state(|| false);
    let editing = use_state(|| None::<(Uuid, Uuid)>);
    let show_trash = use_state(|| false);
    let show_admin = use_state(|| false);
    let show_change_password = use_state(|| false);
    let managing_lists = use_state(|| None::<Uuid>);
    let show_login = use_state(|| false);
    let session = use_state(|| SessionState::Loading);
    let has_logged_in = use_state(store::has_logged_in);
    let google_import = use_state(|| None::<Vec<google::ImportedTaskList>>);
    let dragging = use_state(|| None::<Uuid>);
    let hover_membership = use_state(|| None::<Uuid>);
    let hover_nest_item = use_state(|| None::<Uuid>);
    let hover_end = use_state(|| false);
    let hover_root = use_state(|| false);
    let search = use_state(|| None::<String>);
    let remote_mode = use_state(store::load_remote_mode);
    // Bumped when a per-item sync replaces the item being edited, to rebuild the editor.
    let editor_generation = use_state(|| 0u32);
    let pull_message = use_state(|| None::<String>);

    // Resolve the current session once on mount.
    {
        let session = session.clone();
        let has_logged_in = has_logged_in.clone();
        use_effect_with((), move |_| {
            spawn_local(async move {
                match auth::me().await {
                    Some(user) => {
                        if store::owner().is_none() {
                            store::set_owner(&user.id);
                        }
                        store::mark_logged_in();
                        has_logged_in.set(true);
                        session.set(SessionState::LoggedIn(user));
                    }
                    None => session.set(SessionState::LoggedOut),
                }
            });
            || ()
        });
    }

    // Pick up an in-progress Google Tasks import once we're back from the OAuth redirect.
    {
        let google_import = google_import.clone();
        use_effect_with((), move |_| {
            if google::returned_from_google() {
                google::clear_return_marker();
                spawn_local(async move {
                    let lists = google::fetch_imported_tasks().await;
                    google_import.set(Some(lists));
                });
            }
            || ()
        });
    }

    let on_authed = {
        let session = session.clone();
        let state = state.clone();
        let show_login = show_login.clone();
        let has_logged_in = has_logged_in.clone();
        Callback::from(move |user: auth::User| {
            // Only wipe the cache when it belongs to a different account. Logging back in
            // to the same account (e.g. after the session expired) keeps unsynced items,
            // and the sync below uploads them. Rows with no known owner (a guest's, or
            // cached before owners were recorded) are adopted by this account.
            if store::owner().is_some_and(|owner| owner != user.id) {
                store::clear_all();
            }
            store::set_owner(&user.id);
            store::mark_logged_in();
            has_logged_in.set(true);
            state.dispatch(Action::Reload);
            session.set(SessionState::LoggedIn(user));
            show_login.set(false);
            let state = state.clone();
            spawn_local(async move {
                let _ = sync::sync_once().await;
                state.dispatch(Action::Reload);
            });
        })
    };

    let open_login = {
        let show_login = show_login.clone();
        Callback::from(move |_: ()| show_login.set(true))
    };
    let close_login = {
        let show_login = show_login.clone();
        Callback::from(move |_: ()| show_login.set(false))
    };

    let logout = {
        let session = session.clone();
        let state = state.clone();
        Callback::from(move |_: ()| {
            let session = session.clone();
            let state = state.clone();
            spawn_local(async move {
                auth::logout().await;
                store::clear_all();
                state.dispatch(Action::Reload);
                session.set(SessionState::LoggedOut);
            });
        })
    };

    // A 401 from any sync means the server session is gone (expired or revoked): show
    // the app as logged out so "Log in" is offered, without touching the local data.
    {
        let session = session.clone();
        use_effect_with((), move |_| {
            sync::set_on_unauthorized(move || session.set(SessionState::LoggedOut));
            || ()
        });
    }

    // Online/offline listeners + periodic sync loop.
    {
        let state = state.clone();
        use_effect_with((), move |_| {
            let online_listener = {
                let state = state.clone();
                EventListener::new(&web_sys::window().unwrap(), "online", move |_| {
                    state.dispatch(Action::SetOnline(true));
                })
            };
            let offline_listener = {
                let state = state.clone();
                EventListener::new(&web_sys::window().unwrap(), "offline", move |_| {
                    state.dispatch(Action::SetOnline(false));
                })
            };

            spawn_local(sync_loop(state.clone()));
            spawn_local(visibility_tick_loop(state.clone()));

            move || {
                drop(online_listener);
                drop(offline_listener);
            }
        });
    }

    // Push a browser history entry for every in-app navigation, so the browser's own
    // back button walks back up the hierarchy one level at a time. Also closes the item
    // editor (if open), since it belongs to whichever list it was opened from.
    let navigate = {
        let path = path.clone();
        let search = search.clone();
        let editing = editing.clone();
        Callback::from(move |new_path: Vec<Uuid>| {
            let route = Route {
                path: new_path.clone(),
                editing: None,
            };
            if let Some(window) = web_sys::window() {
                if let Ok(history) = window.history() {
                    let _ = history.push_state_with_url(&route_to_js(&route), "", None);
                }
            }
            path.set(new_path);
            search.set(None);
            editing.set(None);
        })
    };

    // Sync `path` and `editing` from the browser's session history on back/forward
    // navigation - this is what makes the browser's back button close the item editor
    // (pushed as its own entry - see `open_editor` below) instead of leaving it open over
    // whatever list navigating back landed on.
    {
        let path = path.clone();
        let editing = editing.clone();
        use_effect_with((), move |_| {
            if let Some(window) = web_sys::window() {
                if let Ok(history) = window.history() {
                    let _ = history.replace_state_with_url(&route_to_js(&Route::default()), "", None);
                }
            }
            let listener = EventListener::new(&web_sys::window().unwrap(), "popstate", move |e| {
                if let Ok(event) = e.clone().dyn_into::<web_sys::PopStateEvent>() {
                    let route = js_to_route(event.state());
                    path.set(route.path);
                    editing.set(route.editing);
                }
            });
            move || drop(listener)
        });
    }

    // Deep links from other apps: `#list=<list id>` opens that list, `#item=<list id>,<item id>`
    // opens the item's editor on top of its list. Applied once the list is in the local store
    // (it may only arrive with the first sync), then the hash is dropped.
    let pending_link = use_state(parse_deep_link);
    {
        let pending_link = pending_link.clone();
        let path = path.clone();
        let editing = editing.clone();
        let state = state.clone();
        use_effect_with((state.items.len(), state.memberships.len(), pending_link.is_some()), move |_| {
            if let Some((list_id, item_id)) = *pending_link {
                if let Some(list_path) = state.path_to(list_id) {
                    let edit = item_id.and_then(|i| state.membership_in(i, list_id).map(|m| (i, m)));
                    if let Some(window) = web_sys::window() {
                        if let Ok(history) = window.history() {
                            let list_route = Route { path: list_path.clone(), editing: None };
                            let _ = history.replace_state_with_url(&route_to_js(&list_route), "", Some(&window.location().pathname().unwrap_or_default()));
                            if let Some(ids) = edit {
                                let route = Route { path: list_path.clone(), editing: Some(ids) };
                                let _ = history.push_state_with_url(&route_to_js(&route), "", None);
                            }
                        }
                    }
                    path.set(list_path);
                    editing.set(edit);
                    pending_link.set(None);
                }
            }
            || ()
        });
    }

    let on_navigate = navigate.clone();

    let on_open = {
        let path = path.clone();
        let navigate = navigate.clone();
        Callback::from(move |id: Uuid| {
            let mut next = (*path).clone();
            next.push(id);
            navigate.emit(next);
        })
    };

    let on_go_up = {
        let path = path.clone();
        let navigate = navigate.clone();
        Callback::from(move |_: MouseEvent| {
            let mut next = (*path).clone();
            next.pop();
            navigate.emit(next);
        })
    };

    let toggle_hidden = {
        let show_hidden = show_hidden.clone();
        Callback::from(move |_: MouseEvent| show_hidden.set(!*show_hidden))
    };

    let on_drag_start = {
        let dragging = dragging.clone();
        Callback::from(move |id: Uuid| dragging.set(Some(id)))
    };
    let on_drag_hover = {
        let hover_membership = hover_membership.clone();
        let hover_nest_item = hover_nest_item.clone();
        let hover_end = hover_end.clone();
        let hover_root = hover_root.clone();
        Callback::from(move |target: Option<DragHoverTarget>| match target {
            Some(DragHoverTarget::Reorder(id)) => {
                hover_membership.set(Some(id));
                hover_nest_item.set(None);
                hover_end.set(false);
                hover_root.set(false);
            }
            Some(DragHoverTarget::Nest(id)) => {
                hover_membership.set(None);
                hover_nest_item.set(Some(id));
                hover_end.set(false);
                hover_root.set(false);
            }
            Some(DragHoverTarget::End) => {
                hover_membership.set(None);
                hover_nest_item.set(None);
                hover_end.set(true);
                hover_root.set(false);
            }
            Some(DragHoverTarget::Root) => {
                hover_membership.set(None);
                hover_nest_item.set(None);
                hover_end.set(false);
                hover_root.set(true);
            }
            None => {
                hover_membership.set(None);
                hover_nest_item.set(None);
                hover_end.set(false);
                hover_root.set(false);
            }
        })
    };
    let on_drag_end = {
        let dragging = dragging.clone();
        let hover_membership = hover_membership.clone();
        let hover_nest_item = hover_nest_item.clone();
        let hover_end = hover_end.clone();
        let hover_root = hover_root.clone();
        Callback::from(move |_: ()| {
            dragging.set(None);
            hover_membership.set(None);
            hover_nest_item.set(None);
            hover_end.set(false);
            hover_root.set(false);
        })
    };

    let copy_list = {
        let state = state.clone();
        let path = path.clone();
        Callback::from(move |_: MouseEvent| {
            let markdown = state.copy_as_markdown(path.last().copied());
            if let Some(window) = web_sys::window() {
                let clipboard = window.navigator().clipboard();
                let _ = clipboard.write_text(&markdown);
            }
        })
    };

    // Opening the item editor pushes its own history entry (same list path, `editing`
    // set) rather than just flipping local state, so it behaves like navigating to a page
    // - the browser's back button (or the editor's own Cancel/Save, which triggers the
    // same `history.back()`) returns to this exact list rather than to wherever `editing`
    // happened to point before.
    let on_edit = {
        let path = path.clone();
        let editing = editing.clone();
        let pull_message = pull_message.clone();
        Callback::from(move |ids: (Uuid, Uuid)| {
            pull_message.set(None);
            let route = Route {
                path: (*path).clone(),
                editing: Some(ids),
            };
            if let Some(window) = web_sys::window() {
                if let Ok(history) = window.history() {
                    let _ = history.push_state_with_url(&route_to_js(&route), "", None);
                }
            }
            editing.set(Some(ids));
        })
    };
    // A new item held back for the editor (long press on Add) is only kept if the editor's
    // Save added it; leaving the editor any other way (Cancel, the back button) drops it.
    {
        let state = state.clone();
        use_effect_with(editing.map(|(item_id, _)| item_id), move |item_id| {
            if store::has_draft() && !item_id.is_some_and(store::is_draft) {
                state.dispatch(Action::DiscardDraft);
            }
        });
    }

    // Pops the history entry `on_edit` pushed; the popstate listener above is what
    // actually clears `editing` once that happens.
    let close_editor = Callback::from(move |_: ()| {
        if let Some(window) = web_sys::window() {
            let _ = window.history().and_then(|h| h.back());
        }
    });

    let on_manage_lists = {
        let managing_lists = managing_lists.clone();
        Callback::from(move |item_id: Uuid| {
            if let Some(window) = web_sys::window() {
                let _ = window.history().and_then(|h| h.back());
            }
            managing_lists.set(Some(item_id));
        })
    };
    let close_list_manager = {
        let managing_lists = managing_lists.clone();
        Callback::from(move |_: ()| managing_lists.set(None))
    };

    let toggle_trash = {
        let show_trash = show_trash.clone();
        Callback::from(move |_: MouseEvent| show_trash.set(!*show_trash))
    };
    let close_trash = {
        let show_trash = show_trash.clone();
        Callback::from(move |_: ()| show_trash.set(false))
    };

    let open_admin = {
        let show_admin = show_admin.clone();
        Callback::from(move |_: ()| show_admin.set(true))
    };
    let close_admin = {
        let show_admin = show_admin.clone();
        Callback::from(move |_: ()| show_admin.set(false))
    };

    let open_change_password = {
        let show_change_password = show_change_password.clone();
        Callback::from(move |_: ()| show_change_password.set(true))
    };
    let close_change_password = {
        let show_change_password = show_change_password.clone();
        Callback::from(move |_: ()| show_change_password.set(false))
    };

    let close_google_import = {
        let google_import = google_import.clone();
        Callback::from(move |_: ()| google_import.set(None))
    };

    let toggle_remote = {
        let remote_mode = remote_mode.clone();
        Callback::from(move |_: ()| {
            store::save_remote_mode(!*remote_mode);
            remote_mode.set(!*remote_mode);
        })
    };
    let on_pulled = {
        let editor_generation = editor_generation.clone();
        let pull_message = pull_message.clone();
        Callback::from(move |message: String| {
            pull_message.set(Some(message));
            editor_generation.set(*editor_generation + 1);
        })
    };

    let trash_count = state.trashed_items().len();
    let unsynced_count = if state.online { 0 } else { store::unsynced_count() };

    let current_parent = path.last().copied();
    let nested_mode = current_parent
        .and_then(|id| state.items.get(&id))
        .map(|i| i.show_nested_children)
        .unwrap_or(false);
    let query_lower = (*search)
        .as_deref()
        .map(|q| q.trim().to_lowercase())
        .filter(|q| !q.is_empty());
    // Searching from the root list has nothing meaningful to scope to, so it searches
    // every list instead of just the top-level ones.
    let searching_globally = current_parent.is_none() && query_lower.is_some();
    let in_orphans = current_parent == Some(state::ORPHANS_ID);
    let view_rows = |include_hidden: bool| -> Vec<(shared::Item, shared::Membership, usize)> {
        let mut rows = if in_orphans {
            state.orphan_rows()
        } else if searching_globally {
            state.search_all(query_lower.as_deref().unwrap(), include_hidden)
        } else if nested_mode {
            state.children_recursive(current_parent, include_hidden)
        } else {
            state
                .children(current_parent, include_hidden)
                .into_iter()
                .map(|(item, membership)| (item, membership, 0))
                .collect()
        };
        if !searching_globally {
            if let Some(query) = &query_lower {
                rows.retain(|(item, _, _)| item.display_text().to_lowercase().contains(query));
            }
        }
        rows
    };
    let rows = view_rows(*show_hidden);
    // How many rows in the current view the "Show hidden items" toggle hides.
    let hidden_count = if *show_hidden {
        rows.len() - view_rows(false).len()
    } else {
        view_rows(true).len() - rows.len()
    };

    // While a drag is in progress, redraw the list with the dragged row already sitting
    // at the position it would land in on drop, instead of separately highlighting
    // whatever it's hovering over.
    let display_rows = match *dragging {
        Some(dragging_id) if *hover_end => {
            components::reorder_preview_rows(&rows, dragging_id, None)
        }
        Some(dragging_id) if hover_membership.is_some() => {
            components::reorder_preview_rows(&rows, dragging_id, *hover_membership)
        }
        _ => rows.clone(),
    };

    if *session == SessionState::Loading {
        return html! { <div class="app auth-screen"><p>{ "Loading..." }</p></div> };
    }
    let user = match &*session {
        SessionState::LoggedIn(user) => Some(user.clone()),
        _ => None,
    };

    // The whole list is built as one child-per-key vector rather than as a mix of `if`
    // blocks and a `for` inside the markup. Yew only *moves* a keyed child when it sees
    // the enclosing list as fully keyed; a single unkeyed sibling (or an `if` that
    // rendered nothing) drops it back to diffing by position, which destroys and rebuilds
    // every row whose index changed - and that would tear down the dragged row mid-drag,
    // taking its pointer-gesture state with it.
    let mut list_children: Vec<Html> = Vec::with_capacity(display_rows.len() + 2);
    if current_parent.is_some() {
        list_children.push(html! {
            <li class="item up-item" key="up" onclick={on_go_up.clone()}>
                <div class="item-main">
                    <span class="item-text">{ ".." }</span>
                </div>
            </li>
        });
    }
    for (item, membership, depth) in display_rows.iter() {
        list_children.push(html! {
            <ItemRow
                key={membership.id.to_string()}
                state={state.clone()}
                item={item.clone()}
                membership={membership.clone()}
                on_open={on_open.clone()}
                on_edit={on_edit.clone()}
                dragging={*dragging}
                hover_nest_item={*hover_nest_item}
                on_drag_start={on_drag_start.clone()}
                on_drag_hover={on_drag_hover.clone()}
                on_drag_end={on_drag_end.clone()}
                depth={*depth}
                remote_mode={*remote_mode}
            />
        });
    }
    if current_parent.is_none() && query_lower.is_none() {
        let open_orphans = {
            let on_navigate = on_navigate.clone();
            Callback::from(move |_: MouseEvent| on_navigate.emit(vec![state::ORPHANS_ID]))
        };
        list_children.push(html! {
            <li class="item" key="orphans" onclick={open_orphans}>
                <div class="item-main">
                    { components::list_icon() }
                    <span class="item-text">{ "Orphans" }</span>
                    <span class="child-count">{ state.orphan_items().len() }</span>
                </div>
            </li>
        });
    }
    if dragging.is_some() {
        list_children.push(html! {
            <li key="drop-gap" class={classes!("drop-gap", (*hover_end).then_some("drag-over"))}></li>
        });
    }

    html! {
        <div class="app">
            <header>
                <div class="header-actions">
                    <button class="trash-btn" onclick={toggle_trash} title="Trash" aria-label="Trash">
                        { components::trash_icon() }
                        if trash_count > 0 {
                            <span class="child-count">{ trash_count }</span>
                        }
                    </button>
                    if !state.online && unsynced_count > 0 {
                        <span class="unsynced-count" title="Unsynced changes">{ unsynced_count }</span>
                    }
                    <SettingsMenu
                        state={state.clone()}
                        is_admin={user.as_ref().is_some_and(|u| u.is_admin)}
                        is_logged_in={user.is_some()}
                        current_parent={current_parent}
                        on_open_admin={open_admin}
                        remote_mode={*remote_mode}
                        on_toggle_remote={toggle_remote}
                    />
                    <SessionButton
                        user={user.clone()}
                        online={state.online}
                        has_logged_in={*has_logged_in}
                        on_login={open_login.clone()}
                        on_logout={logout.clone()}
                        on_change_password={open_change_password}
                    />
                </div>
            </header>
            if *remote_mode {
                <RemoteBar state={state.clone()} logged_in={user.is_some()} />
            }
            if let Some(lists) = (*google_import).clone() {
                <GoogleImportDialog state={state.clone()} lists={lists} on_close={close_google_import} />
            }
            if *show_login {
                <AuthScreen on_authed={on_authed} on_close={Some(close_login)} />
            } else if *show_change_password && user.is_some() {
                <ChangePasswordPage on_close={close_change_password} />
            } else if let Some(item_id) = *managing_lists {
                <ListManager state={state.clone()} item_id={item_id} on_close={close_list_manager} />
            } else if *show_admin && user.is_some() {
                <AdminPage current_user_id={user.as_ref().unwrap().id.clone()} on_close={close_admin} />
            } else if *show_trash {
                <TrashView state={state.clone()} on_close={close_trash} />
            } else {
                <Breadcrumbs
                    state={state.clone()}
                    path={(*path).clone()}
                    on_navigate={on_navigate.clone()}
                    dragging={dragging.is_some()}
                    hover_nest_item={*hover_nest_item}
                    hover_root={*hover_root}
                />
                if let Some(parent_item) = current_parent.and_then(|id| state.items.get(&id).cloned()) {
                    <ListHeader
                        item={parent_item.clone()}
                        child_count={state.direct_child_count(parent_item.id)}
                        on_edit={{
                            let on_edit = on_edit.clone();
                            let state = state.clone();
                            let item_id = parent_item.id;
                            Callback::from(move |_: ()| {
                                if let Some(membership_id) = state.any_membership_id(item_id) {
                                    on_edit.emit((item_id, membership_id));
                                }
                            })
                        }}
                    />
                }
                if !in_orphans {
                    <div class="composer-bar">
                        <Composer
                            state={state.clone()}
                            parent={current_parent}
                            search={search.clone()}
                            on_edit={on_edit.clone()}
                        />
                    </div>
                }
                <div class="list-toolbar">
                    <label class="show-hidden">
                        <input type="checkbox" checked={*show_hidden} onclick={toggle_hidden} />
                        { " Show hidden items" }
                        <span class="hidden-count">{ format!(" ({hidden_count})") }</span>
                    </label>
                    <button class="copy-list-btn" onclick={copy_list}>{ "Copy list" }</button>
                </div>
                <ul class="items">{ for list_children }</ul>
                if rows.is_empty() && current_parent.is_none() && query_lower.is_none() {
                    <p class="empty">{ "Nothing here yet - add an item above." }</p>
                } else if rows.is_empty() && in_orphans {
                    <p class="empty">{ "No orphans." }</p>
                } else if rows.is_empty() {
                    <p class="empty">{ "Nothing here yet - add an item above." }</p>
                }
            }
            if let Some((item_id, membership_id)) = *editing {
                <ItemEditor
                    key={*editor_generation}
                    remote_mode={*remote_mode}
                    on_pulled={on_pulled}
                    initial_message={(*pull_message).clone()}
                    state={state.clone()}
                    item_id={item_id}
                    membership_id={membership_id}
                    on_close={close_editor}
                    on_manage_lists={on_manage_lists}
                />
            }
        </div>
    }
}

/// Runs regardless of online/offline status (unlike `sync_loop`, which only does
/// anything while online) so scheduled show/hide changes still take effect on their own
/// for a guest who's never logged in.
async fn visibility_tick_loop(state: UseReducerHandle<AppState>) {
    loop {
        TimeoutFuture::new(VISIBILITY_TICK_MS).await;
        state.dispatch(Action::Tick);
    }
}

async fn sync_loop(state: UseReducerHandle<AppState>) {
    loop {
        if sync::is_online() {
            state.dispatch(Action::SetSyncing(true));
            let _ = sync::sync_once().await;
            state.dispatch(Action::SetSyncing(false));
            state.dispatch(Action::Reload);
        }
        TimeoutFuture::new(SYNC_INTERVAL_MS).await;
    }
}

fn main() {
    yew::Renderer::<App>::new().render();
}
